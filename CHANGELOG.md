# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

## 1.1.1 — 2026-12-17

### Added

- Cross-transport session lifecycle test matrix (`ADR-0002`) exercising session
  creation, clean rebind, recovery (exact, gap, duplicate suppression),
  liveness timeout, and resubscription with snapshot redelivery across
  WebSocket, HTTP streaming, and HTTP long polling.

## 1.1.0 — 2026-12-17

### Added

- `MAX_CHANNEL_CAPACITY` and `ConfigError::ChannelCapacityTooLarge`.
- `MessageResult::Uncertain` for numbered messages in flight when a session is
  replaced or when a transport write/response fails after bytes may have
  reached the server (TLCP 2.5.0, `docs/spec/03-requests.md` §§12–13 and
  `docs/spec/04-notifications.md` §4).
- `TransportError::SendUncertain` and `SessionEvent::RequestOutcomeUncertain`
  to distinguish control requests that failed before submission from requests
  whose outcome is unknown after writing (`docs/spec/01-foundations.md` §6.1;
  `docs/spec/03-requests.md` §§12–13).

### Changed

- Raised MSRV (`rust-version`) from Rust 1.88 to Rust 1.99, updated `tokio` to
  `1.54`, and updated optional `json-patch` to `6.0`.
- `ClientConfigBuilder::build` now rejects `update_capacity` and
  `session_event_capacity` values above `MAX_CHANNEL_CAPACITY` (`65_536`) with
  `ConfigError::ChannelCapacityTooLarge`.
- `ServerAddress::try_new` now validates bracketed IPv6 literals with
  `std::net::Ipv6Addr` (rejecting malformed literals, zone identifiers such as
  `fe80::1%25eth0`, and trailing garbage after `]`).

### Fixed

- Synchronized `docs/README.md` with current WebSocket, HTTP streaming, and
  HTTP long-polling transport support and made `RELEASING.md` self-contained
  without references to private working documents.
- Redacted `SessionId` in `Debug` and `Display` output, logged session
  `generation` instead of raw session identifiers, and logged only presence
  (`control_link_set`) for control links in both HTTP and WebSocket diagnostics
  (`docs/spec/02-session-lifecycle.md` §3.1).
- Reserved session command queue capacity in `Client::subscribe` before
  registering router routes so cancelled subscriptions never leak orphaned
  routes (`docs/spec/03-requests.md` §6).
- Emitted a terminal `SubscriptionEvent::Unsubscribed` event when
  unsubscribing an unissued subscription or replacing a session while an
  unsubscribe is in flight (even if a delayed `SUBOK` arrived), and avoided
  re-adding subscriptions whose `Updates` stream was dropped if `delete` failed
  before sending (`docs/spec/03-requests.md` §7;
  `docs/spec/04-notifications.md` §3.4).
- Optimized `ItemUpdate::is_field_changed` from linear scan to O(1) on full
  snapshots and O(log k) binary search on partial updates with zero extra
  memory (`docs/spec/04-notifications.md` §2.3).
- Updated `examples/ig_stream.rs` to use account-scoped `PRICE:<account>:<epic>`
  subscriptions on the `Pricing` adapter, removed retired `MARKET`/`L1` paths,
  and sanitized account/login output.
- Drained ready commands and stop signals between zero-delay clean rebinds so
  buffered HTTP long-polling responses (`CONOK` + `LOOP,0`) cannot starve
  queued subscriptions or shutdown (`docs/spec/02-session-lifecycle.md` §7.1,
  §4.2).
- Removed the inner 30-second timeout from reading the HTTP stream response
  head so long-polling requests honor the full negotiated `LS_idle_millis`
  establishment budget while keeping a finite connect/write timeout and prompt
  stop (`docs/spec/02-session-lifecycle.md` §7.2).
- Tracked the active stream's host separately from the configured address in
  both HTTP and WebSocket transports so a wildcard `*` control link on a
  rebound stream preserves cluster affinity
  (`docs/spec/02-session-lifecycle.md` §3.1, p. 27).
- Validated HTTP control response completion per framing mode (`Content-Length`,
  chunked, close-delimited) and rejected empty control bodies, reporting
  post-write failures as uncertain delivery without replaying messages
  (`docs/spec/01-foundations.md` §6.1; `docs/spec/03-requests.md` §§12–13).
- Bounded WebSocket writes and close handshakes with timeouts, retired the
  socket on interrupted/timed-out writes, and raced session control/heartbeat
  sends and close against the stop lane (`docs/spec/02-session-lifecycle.md`
  §§8.1, 8.4).
- Invalidated the affected item's field baseline after an undecodable `U`
  update so subsequent delta updates cannot present stale values as current; a
  complete replacement update or resubscribe restores the item while
  independent items continue flowing (`docs/spec/04-notifications.md` §§2.2–2.3).
- Tracked in-flight message processing outcomes independently of request
  acceptance by `(generation, LS_sequence, LS_msg_prog)`, delivering exactly
  one report across session replacement without automatic replay
  (`docs/spec/03-requests.md` §§12–13; `docs/spec/04-notifications.md` §4).
- Validated `SUBOK`/`SUBCMD` mode compatibility, non-zero dimensions,
  distinct `SUBCMD` key/command field indices, and an aggregate cell allocation
  budget before allocating item state, and committed registry activation only
  when validation succeeds (`docs/spec/04-notifications.md` §§3.1–3.2).
- Replaced deprecated `AtomicU64::fetch_update` calls in client and subscription
  key allocation with an MSRV-compatible `compare_exchange_weak` loop, keeping
  checked exhaustion behavior and clean strict Clippy builds on Rust 1.100+.
- Hardened `make package-check` (and `make release-check`) to propagate exit
  failures from `cargo package --list` and reject empty package listings.

## 1.0.1 — 2026-09-18

### Changed

- Dependencies updated to latest stable versions.

## 1.0.0 — 2026-07-22

The first stable release, and the first under MIT.

### Licence

**This release is licensed under MIT.** Versions up to and including 0.3.3 were
**GPL-3.0-only** and remain published under that licence; they are not yanked,
relabeled, or re-published. They are legitimate history.

Version 1.0.0 shares **no code** with them. It is a from-scratch
implementation written from the official TLCP 2.5.0 specification, distilled
into `docs/spec/` with a page citation behind every statement, and each
implementation file cites the chapter it derives from. The prior GPL
implementation was not consulted in any form; the reasoning and the discipline
are recorded in `docs/adr/0001-mit-relicensing-clean-room.md`.

### Breaking

**Upgrading from 0.3.x is not a drop-in replacement.** The public API was
designed fresh from the specification's vocabulary and idiomatic Rust rather
than ported, so expect to rewrite an integration rather than adjust imports.
The most visible differences:

- **Delivery is a `Stream`, not listener traits.** Subscribing yields an
  update stream; the client yields a session-event stream
  (`docs/adr/0003-typed-event-stream-as-delivery-surface.md`).
- **Null and empty field values are distinct** and stay distinct all the way to
  the caller, through `FieldValue`.
- **Reconnection reports its consequences.** The caller can tell a recovered
  session from a replaced one from a definitively lost one
  (`docs/adr/0005-recovery-is-visible-in-the-event-stream.md`).
- **Delivery is bounded and lossless while the client is running.** Every
  stream has a fixed capacity and blocks rather than discarding, so a slow
  consumer stalls the client instead of losing data silently. The single
  exemption is an ordered stop — `Client::disconnect`, or dropping the
  `Client` — which is signalled out of band and races every blocking delivery,
  so that a stream nobody is reading can never make the client unstoppable.
  Anything undelivered at that moment is discarded with the streams it belonged
  to (`docs/adr/0003-typed-event-stream-as-delivery-surface.md`, *Amendment:
  the stop lane*).

### Added

- The pure TLCP protocol layer: percent codec, request encoding for every
  request in the specification, a typed parser for every notification, and
  real-time update decoding including unchanged-field runs and both diff
  formats — TLCP-diff in pure Rust, and RFC 6902 JSON Patch behind the
  off-by-default `json-patch` feature.
- The WebSocket transport, behind a `Transport` port shaped so the session
  layer needs no socket to test
  (`docs/adr/0007-transport-port-shape.md`).
- All three transports behind one port (`docs/adr/0002-all-three-transports-in-1-0-0.md`):
  WebSocket, HTTP streaming, and HTTP long polling, each verified against a
  live server. The HTTP transports speak a narrow slice of HTTP/1.1 by hand
  over a TLS stream and add no HTTP client to the dependency graph.
- The session state machine: the specification's normative transitions,
  request-id sequencing across reconnects, keepalive and reverse-heartbeat
  liveness, bounded jittered backoff, and resubscribe-on-recovery.
- Per-subscription state with the snapshot-versus-real-time classification and
  COMMAND-mode key/command semantics.
- The public client: validated builder configuration, typed event streams,
  message sending, and an error taxonomy that preserves the server's codes as
  structured fields — including which of the protocol's two overlapping code
  catalogs a code belongs to.
- The off-by-default `test-util` feature: a `test_util` module that builds the
  event payloads a crate depending on this one receives, with no session
  behind them, so its own parsing, reconnection and message-handling logic is
  unit-testable. `ItemUpdateBuilder`, `ConnectedBuilder`,
  `MessageOutcomeBuilder`, `ResubscribedBuilder`, and the `recovery`,
  `subscription_id` and `command_fields` functions. It exists because those
  payloads are otherwise unconstructible from outside — `ItemUpdate` is
  assembled from private state and the others are `#[non_exhaustive]` — and
  keeping them that way costs a consumer nothing once a test-only feature
  supplies the builders. It pulls in no dependency and adds nothing to the
  default public surface; enable it under `[dev-dependencies]`.

### Internal

None of the following changes the public API. They are recorded because the
crate ships its own design documents, and a reader comparing them with the
source should find the two agreeing.

- **The module boundaries are enforced rather than documented.**
  `tests/architecture.rs` reads `src/` and fails when a layer names a module
  its layer may not — the graph being `client → session → {protocol, transport
  port}` with `error` and `config` as leaves. It closes the four layering
  findings of the v1 review, each of which had compiled cleanly:
  - the `^T` and `^P` diff decoders, and the registry the `LS_supported_diffs`
    advertisement is derived from, moved from `subscription` into
    `protocol::diff`. Both halves of the ADR-0004 invariant now live on the
    pure side, and the protocol layer once again depends on nothing else in the
    crate — which is what makes every wire behaviour testable from spec
    fixtures and the clean-room citation trail checkable;
  - the transport is chosen and built by a session-layer composition root over
    the closed `AnyTransport` enum ADR-0007 §3 called for, so the public façade
    no longer names a concrete adapter, and the session owns each
    subscription's item state and hands the façade a typed subscription event
    instead of a parsed notification;
  - `TransportError` is defined in `src/error.rs` beside the rest of the public
    taxonomy instead of in the private transport port. A type inside the semver
    promise belongs to the module that makes the promise; leaving it in the
    port contradicted ADR-0007's own statement that adding a transport is not a
    semver event. The type, its variants and its path from the crate root are
    unchanged;
  - the public configuration is a leaf again: it no longer names the protocol
    or session layers, and `SessionOptions::from_client_config` is the single
    point at which the caller's vocabulary becomes the state machine's.
- A subscription's item state is now rebuilt whenever a **new** session
  replaces the old one, rather than carried across. The server restarts its
  flow on a new session, so every field baseline held for the old one is stale;
  applying an unchanged token or a diff across that boundary would have
  produced a plausible but wrong value.

### Requirements

- **MSRV is Rust 1.88**, declared as `rust-version` in `Cargo.toml` and
  exercised by a CI job that reads it from there. Let-chains in the transport
  and subscription layers are what set it.
- Rust 2024 edition.

### Known gaps

- HTTP long polling uses crate-default cycle timings; there is no public
  surface yet for `LS_polling_millis` / `LS_idle_millis`, so a caller cannot
  tune the poll cadence. The transport works; the ergonomic knobs are a
  follow-up.
- Mobile Push Notifications (MPN) are out of scope (`docs/spec/06-mpn.md`).
- Points where the specification does not determine behaviour are handled
  defensively and marked `SPEC-AMBIGUITY` in the source, pending empirical
  resolution against a real server
  (`docs/adr/0006-empirical-resolution-of-spec-ambiguities.md`).

---

## Versions 0.3.3 and earlier

Published under **GPL-3.0-only**, and they stay that way: they are not yanked,
relabeled, or re-published. Their source is preserved on the repository's
`legacy-gpl` branch and under the `v0.*` tags, which is how the GPL obligation
to keep offering it is honoured.

That source is offered to satisfy the licence, and for no other purpose. It is
**not** an admissible reference for work on `1.0.0` and must not be read,
copied from, or described by anyone contributing to this tree — the MIT
relicensing rests on the claim that no code here derives from it
(`docs/adr/0001-mit-relicensing-clean-room.md`).
