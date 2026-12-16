//! Streams live prices from an **IG** trading account.
//!
//! IG runs Lightstreamer, but reaching it takes one step first: you log in to
//! IG's REST API, and it answers with two tokens and the address of *your*
//! Lightstreamer endpoint. Those tokens become the TLCP credentials.
//!
//! ```text
//! POST /session  ──▶  CST + X-SECURITY-TOKEN headers
//!                     lightstreamerEndpoint + currentAccountId in the body
//!                              │
//!                              ▼
//!            LS_user     = the account id
//!            LS_password = CST-<cst>|XST-<security-token>
//! ```
//!
//! The `CST-…|XST-…` spelling is IG's, not TLCP's: to this crate it is simply
//! a password. Everything after the handshake is ordinary TLCP.
//!
//! # Running it
//!
//! Use a **demo** account. Set your credentials in the environment — never in
//! source — and run:
//!
//! ```text
//! export IG_API_KEY=…          # from My Account ▸ API keys on IG's dashboard
//! export IG_IDENTIFIER=…       # your IG username
//! export IG_PASSWORD=…
//! export IG_ENV=demo           # or `live`; defaults to demo
//! export IG_EPICS=CS.D.GBPUSD.CFD.IP,IX.D.FTSE.CFD.IP      # optional
//! export IG_SHOW_ACCOUNT_VALUES=1                          # optional; print raw ACCOUNT field values
//!
//! cargo run --example ig_stream
//! ```
//!
//! If something else already logged in, hand the tokens over directly and the
//! REST step is skipped:
//!
//! ```text
//! export IG_CST=…  IG_XST=…  IG_ACCOUNT_ID=…
//! export IG_LS_ENDPOINT=https://demo-apd.marketdatasystems.com   # optional
//! ```
//!
//! # Item and field names
//!
//! These belong to IG, not to TLCP, and IG may change them: check the
//! Streaming API Reference at <https://labs.ig.com/streaming-api-reference.html>
//! if a subscription is refused. Note that IG retired the legacy `MARKET` and
//! `L1` item groups (end-of-life May 2026); account-scoped `PRICE` items on the
//! `Pricing` data adapter replace them. The shapes used here are:
//!
//! | Item | Adapter | Mode | What it carries | Used here |
//! |---|---|---|---|---|
//! | `PRICE:<accountId>:<epic>` | `Pricing` | MERGE | live top-of-book bid/ask and timestamp | yes |
//! | `ACCOUNT:<accountId>` | default | MERGE | running P&L, margin and available funds | yes |
//! | `TRADE:<accountId>` | default | DISTINCT | deal confirmations and position updates | no — add it the same way, in `SubscriptionMode::Distinct` |
//! | `CHART:<epic>:<scale>` | default | MERGE | OHLC candles as they form | no |
//!
//! A refused subscription arrives as `Rejected`. Two error ranges are worth
//! telling apart [`docs/spec/05-error-codes.md` §2]:
//!
//! - **Positive TLCP codes** such as **`21`** ("Wrong item name" / bad item
//!   group) or **`23`** (bad field schema) come from the Lightstreamer kernel
//!   when an item group or field name is unknown or retired.
//! - **Negative codes** such as **`-1`** are **below the protocol's own
//!   range**, meaning IG's Metadata Adapter supplied them (for example,
//!   **"Insufficient permissions"** or **"Invalid account type"**).
//!   `ServerError::is_adapter_defined` reports that distinction directly.
//!
//! Subscribing to several epics at once is all-or-nothing: one unreachable
//! epic refuses the whole subscription, so isolate before concluding anything.

use std::env;
use std::process::ExitCode;

use futures_util::StreamExt;
use lightstreamer_rs::{
    Client, ClientConfig, Credentials, FieldSchema, ItemGroup, ServerAddress, Subscription,
    SubscriptionEvent, SubscriptionMode,
};
use serde::Deserialize;

/// IG's demo gateway.
const DEMO_GATEWAY: &str = "https://demo-api.ig.com/gateway/deal";

/// IG's live gateway. Real money; this example never places an order, but be
/// deliberate about pointing anything at it.
const LIVE_GATEWAY: &str = "https://api.ig.com/gateway/deal";

/// IG's demo streaming host, used when `IG_LS_ENDPOINT` is not given.
const DEMO_STREAM_HOST: &str = "https://demo-apd.marketdatasystems.com";

/// IG's live streaming host.
const LIVE_STREAM_HOST: &str = "https://apd.marketdatasystems.com";

/// Instruments to watch when `IG_EPICS` is not set.
///
/// Verified against a demo account: not every epic is reachable from every
/// account, so these are two that were.
const DEFAULT_EPICS: &str = "CS.D.GBPUSD.CFD.IP,IX.D.FTSE.CFD.IP";

/// Data adapter that publishes account-scoped `PRICE:` items on IG.
const PRICING_ADAPTER: &str = "Pricing";

/// The price fields asked for on a `PRICE:<account>:<epic>` item.
const PRICE_FIELDS: [&str; 4] = ["BIDPRICE1", "ASKPRICE1", "TIMESTAMP", "DLG_FLAG"];

/// The account fields asked for on an `ACCOUNT:` item.
const ACCOUNT_FIELDS: [&str; 4] = ["PNL", "AVAILABLE_CASH", "MARGIN", "EQUITY"];

/// Machine-readable error envelope returned by IG's REST API on failure.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IgErrorBody {
    error_code: Option<String>,
}

/// What `POST /session` (Version 2) returns in its body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IgSessionBody {
    /// The address of the Lightstreamer server assigned to this account.
    lightstreamer_endpoint: String,
    /// The account the session is bound to; this is the TLCP user.
    current_account_id: String,
}

/// Everything needed to open a TLCP session against IG.
///
/// `Debug` is written by hand rather than derived. Three of these four fields
/// authenticate or identify — two bearer tokens and an account number — and a
/// derived `Debug` would put all three in the first log line, panic message or
/// `dbg!` that touched this value. The same rule this crate applies to
/// `Credentials` applies to whatever you build them from.
struct IgSession {
    /// The Lightstreamer server assigned to this account.
    lightstreamer_endpoint: String,
    /// The account id, which IG expects as the TLCP user.
    current_account_id: String,
    /// IG's client security token, from the `CST` response header.
    cst: String,
    /// IG's account security token, from the `X-SECURITY-TOKEN` header.
    security_token: String,
}

impl std::fmt::Debug for IgSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IgSession")
            .field("lightstreamer_endpoint", &self.lightstreamer_endpoint)
            .field("current_account_id", &"<redacted>")
            .field("cst", &"<redacted>")
            .field("security_token", &"<redacted>")
            .finish()
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let session = match tokens_from_environment() {
        // Somebody else already logged in — a separate service, or a shell
        // that ran the REST call. Skip straight to streaming.
        Some(session) => session,
        None => log_in().await?,
    };

    connect_and_stream(session).await
}

/// Uses tokens supplied directly, when the REST login happened elsewhere.
///
/// Requires `IG_CST`, `IG_XST` and `IG_ACCOUNT_ID`; `IG_LS_ENDPOINT` defaults
/// to IG's demo streaming host, or its live one when `IG_ENV=live`.
fn tokens_from_environment() -> Option<IgSession> {
    let cst = env::var("IG_CST").ok()?;
    let security_token = env::var("IG_XST").ok()?;
    let current_account_id = env::var("IG_ACCOUNT_ID").ok()?;

    let lightstreamer_endpoint = env::var("IG_LS_ENDPOINT").unwrap_or_else(|_| {
        match env::var("IG_ENV").as_deref() {
            Ok("live") => LIVE_STREAM_HOST,
            _ => DEMO_STREAM_HOST,
        }
        .to_owned()
    });

    Some(IgSession {
        lightstreamer_endpoint,
        current_account_id,
        cst,
        security_token,
    })
}

/// Logs in to IG's REST API and collects the tokens it answers with.
async fn log_in() -> Result<IgSession, Box<dyn std::error::Error>> {
    let api_key = required("IG_API_KEY")?;
    let identifier = required("IG_IDENTIFIER")?;
    let password = required("IG_PASSWORD")?;
    let gateway = match env::var("IG_ENV").as_deref() {
        Ok("live") => LIVE_GATEWAY,
        _ => DEMO_GATEWAY,
    };

    // --- Step 1: log in to IG's REST API ---------------------------------
    println!("logging in to {gateway} …");
    let http = reqwest::Client::new();
    let response = http
        .post(format!("{gateway}/session"))
        .header("X-IG-API-KEY", &api_key)
        // Version 2 is the one that returns `lightstreamerEndpoint`.
        .header("Version", "2")
        .json(&serde_json::json!({
            "identifier": identifier,
            "password": password,
        }))
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format_login_error(status.as_u16(), &body).into());
    }

    // The tokens live in the headers, the endpoint in the body.
    let cst = header(&response, "CST")?;
    let security_token = header(&response, "X-SECURITY-TOKEN")?;
    let body: IgSessionBody = response.json().await?;

    Ok(IgSession {
        lightstreamer_endpoint: body.lightstreamer_endpoint,
        current_account_id: body.current_account_id,
        cst,
        security_token,
    })
}

/// Opens the TLCP session and prints everything that arrives.
async fn connect_and_stream(session: IgSession) -> Result<(), Box<dyn std::error::Error>> {
    // The account id is not printed: it is the TLCP user name here, and this
    // example's output is the kind of thing that ends up pasted into an issue.
    // The endpoint is not a secret and is the one thing worth confirming.
    println!("streaming endpoint: {}", session.lightstreamer_endpoint);

    // --- Step 2: connect to Lightstreamer with those tokens ---------------
    // IG's spelling, not TLCP's. To this crate it is just a password, and it
    // is never logged or echoed in an error.
    let ls_password = format!("CST-{}|XST-{}", session.cst, session.security_token);

    let config = ClientConfig::builder(ServerAddress::try_new(&session.lightstreamer_endpoint)?)
        .with_credentials(Credentials::new(&session.current_account_id, ls_password))
        .build()?;

    // This example follows the prices only. Opting out of the session events
    // is an explicit `drop`: binding them to `_session_events` would keep the
    // stream alive and unread, and an unread stream stalls the client once it
    // fills.
    let (client, session_events) = Client::connect(config).await?;
    drop(session_events);
    println!("connected to Lightstreamer\n");

    // --- Step 3: subscribe ------------------------------------------------
    let raw_epics = env::var("IG_EPICS").unwrap_or_else(|_| DEFAULT_EPICS.to_owned());
    let epics = parse_epics(&raw_epics);
    let price_items = build_price_items(&session.current_account_id, &epics);
    let show_account_values = env::var("IG_SHOW_ACCOUNT_VALUES").as_deref() == Ok("1");

    println!(
        "watching {} instrument(s): {}",
        epics.len(),
        epics.join(", ")
    );

    let prices = client
        .subscribe(
            Subscription::new(
                SubscriptionMode::Merge,
                ItemGroup::from_items(price_items)?,
                FieldSchema::from_fields(PRICE_FIELDS)?,
            )
            .with_data_adapter(PRICING_ADAPTER)
            // IG delivers a snapshot of the current price on subscription.
            .with_snapshot(lightstreamer_rs::Snapshot::On),
        )
        .await?;

    let account = client
        .subscribe(Subscription::new(
            SubscriptionMode::Merge,
            ItemGroup::from_items([format!("ACCOUNT:{}", session.current_account_id)])?,
            FieldSchema::from_fields(ACCOUNT_FIELDS)?,
        ))
        .await?;

    // Merge both streams so one loop can print whatever arrives first.
    let mut events = futures_util::stream::select(
        prices.map(|event| ("price", event)),
        account.map(|event| ("account", event)),
    );

    while let Some((source, event)) = events.next().await {
        match event {
            SubscriptionEvent::Activated {
                item_count,
                field_count,
                ..
            } => println!("[{source}] subscribed: {item_count} items × {field_count} fields"),

            SubscriptionEvent::Update(update) => {
                let line = if source == "price" {
                    format_price_update(&epics, &update)
                } else {
                    format_account_update(&update, show_account_values)
                };
                println!("{line}");
            }

            SubscriptionEvent::Rejected(error) => {
                // Code 21 identifies a bad item group; negative codes come
                // from IG's Metadata Adapter.
                eprintln!("[{source}] IG refused the subscription: {error}");
            }

            SubscriptionEvent::Unsubscribed => println!("[{source}] unsubscribed"),

            other => println!("[{source}] {other:?}"),
        }
    }

    client.disconnect().await?;
    Ok(())
}

/// Splits a comma-separated `IG_EPICS` list into trimmed, non-empty EPICs.
fn parse_epics(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|epic| !epic.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Builds account-scoped `PRICE:<account>:<epic>` item identifiers for IG's
/// `Pricing` data adapter.
fn build_price_items(account_id: &str, epics: &[String]) -> Vec<String> {
    epics
        .iter()
        .map(|epic| format!("PRICE:{account_id}:{epic}"))
        .collect()
}

/// Formats a `PRICE` update using the EPIC (or 1-based item index), never
/// `update.item_name()` which embeds the account identifier.
fn format_price_update(epics: &[String], update: &lightstreamer_rs::ItemUpdate) -> String {
    let label = update
        .item_index()
        .checked_sub(1)
        .and_then(|idx| epics.get(idx))
        .map_or_else(
            || format!("#{}", update.item_index()),
            |epic| epic.to_owned(),
        );
    let values: Vec<String> = update
        .changed_fields()
        .map(|field| format!("{}={}", field.name(), field.value().text_or("(null)")))
        .collect();
    format!("[price] {label:<28} {}", values.join("  "))
}

/// Formats an `ACCOUNT` update without printing balances unless explicitly
/// opted in, and never printing the raw `ACCOUNT:<accountId>` item name.
fn format_account_update(
    update: &lightstreamer_rs::ItemUpdate,
    show_account_values: bool,
) -> String {
    if show_account_values {
        let values: Vec<String> = update
            .changed_fields()
            .map(|field| format!("{}={}", field.name(), field.value().text_or("(null)")))
            .collect();
        format!("[account] {}", values.join("  "))
    } else {
        format!(
            "[account] update received ({} changed field(s))",
            update.changed_count()
        )
    }
}

/// Formats a failed IG REST login response using only the HTTP status and
/// parsed `errorCode`, never echoing the raw response body.
fn format_login_error(status: u16, body: &str) -> String {
    match serde_json::from_str::<IgErrorBody>(body)
        .ok()
        .and_then(|parsed| parsed.error_code)
    {
        Some(code) => format!("IG refused the login (HTTP {status}, errorCode={code})"),
        None => format!("IG refused the login (HTTP {status})"),
    }
}

/// Reads a required environment variable, with a message that says how to get it.
fn required(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| {
        format!("{name} is not set — see the header of this example for what it needs")
    })
}

/// Pulls a header IG returns, failing with a useful message if it is missing.
fn header(response: &reqwest::Response, name: &str) -> Result<String, String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .ok_or_else(|| format!("IG's login response carried no {name} header"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_price_items_scopes_epics_by_account() {
        let epics = parse_epics("CS.D.GBPUSD.CFD.IP, IX.D.FTSE.CFD.IP");
        let items = build_price_items("ACCT_MARKER_999", &epics);
        assert_eq!(
            items,
            vec![
                "PRICE:ACCT_MARKER_999:CS.D.GBPUSD.CFD.IP",
                "PRICE:ACCT_MARKER_999:IX.D.FTSE.CFD.IP",
            ]
        );
    }

    #[test]
    fn test_format_login_error_never_echoes_raw_body() {
        let secret_body =
            r#"{"errorCode":"error.security.invalid-details","detail":"RAW_BODY_MARKER_XYZ"}"#;
        let formatted = format_login_error(401, secret_body);
        assert_eq!(
            formatted,
            "IG refused the login (HTTP 401, errorCode=error.security.invalid-details)"
        );
        assert!(!formatted.contains("RAW_BODY_MARKER_XYZ"));

        let unparsed = format_login_error(500, "UNEXPECTED_HTML_BODY_MARKER");
        assert_eq!(unparsed, "IG refused the login (HTTP 500)");
        assert!(!unparsed.contains("UNEXPECTED_HTML_BODY_MARKER"));
    }

    #[test]
    fn test_ig_session_debug_redacts_account_and_tokens() {
        let session = IgSession {
            lightstreamer_endpoint: "https://demo-apd.marketdatasystems.com".to_owned(),
            current_account_id: "ACCT_SECRET_123".to_owned(),
            cst: "CST_SECRET_456".to_owned(),
            security_token: "XST_SECRET_789".to_owned(),
        };
        let rendered = format!("{session:?}");
        assert!(!rendered.contains("ACCT_SECRET_123"));
        assert!(!rendered.contains("CST_SECRET_456"));
        assert!(!rendered.contains("XST_SECRET_789"));
    }

    #[cfg(feature = "test-util")]
    #[test]
    fn test_format_updates_never_expose_account_id_or_default_balances() {
        use lightstreamer_rs::FieldValue;
        use lightstreamer_rs::test_util::ItemUpdateBuilder;

        let epics = parse_epics("CS.D.GBPUSD.CFD.IP");
        let price_update = ItemUpdateBuilder::new(
            "PRICE:ACCT_SECRET_123:CS.D.GBPUSD.CFD.IP",
            ["BIDPRICE1", "ASKPRICE1"],
        )
        .changed("BIDPRICE1", FieldValue::Text("1.2650"))
        .changed("ASKPRICE1", FieldValue::Null)
        .build();
        let line = format_price_update(&epics, &price_update);
        assert!(line.contains("CS.D.GBPUSD.CFD.IP"));
        assert!(line.contains("BIDPRICE1=1.2650"));
        assert!(line.contains("ASKPRICE1=(null)"));
        assert!(!line.contains("ACCT_SECRET_123"));

        let account_update = ItemUpdateBuilder::new("ACCOUNT:ACCT_SECRET_123", ["PNL"])
            .changed("PNL", FieldValue::Text("BALANCE_MARKER_42"))
            .build();
        let default_line = format_account_update(&account_update, false);
        assert!(!default_line.contains("ACCT_SECRET_123"));
        assert!(!default_line.contains("BALANCE_MARKER_42"));
        assert!(default_line.contains("1 changed field(s)"));
    }
}
