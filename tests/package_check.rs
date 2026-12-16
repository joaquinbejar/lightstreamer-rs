//! Regression tests for `make package-check`.
//!
//! Ensures the packaging gate fails when `cargo package --list` fails, returns
//! an empty listing, or includes forbidden internal tooling paths, while
//! succeeding on a clean package listing.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

/// Runs `make package-check` with a stub `cargo` script prepended to `PATH`.
fn run_package_check_with_stub(script_body: &str) -> Output {
    let id = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "lightstreamer-rs-package-check-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    assert!(fs::create_dir_all(&temp_dir).is_ok());

    let stub_path = temp_dir.join("cargo");
    let script = format!("#!/bin/sh\n{script_body}\n");
    assert!(fs::write(&stub_path, script).is_ok());
    let mut perms = match fs::metadata(&stub_path) {
        Ok(meta) => meta.permissions(),
        Err(err) => panic!("failed to stat stub cargo: {err}"),
    };
    perms.set_mode(0o755);
    assert!(fs::set_permissions(&stub_path, perms).is_ok());

    let existing_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{}:{existing_path}", temp_dir.display());
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    let output = match Command::new("make")
        .arg("package-check")
        .current_dir(&manifest_dir)
        .env("PATH", new_path)
        .output()
    {
        Ok(out) => out,
        Err(err) => panic!("failed to invoke make package-check: {err}"),
    };

    let _ = fs::remove_dir_all(&temp_dir);
    output
}

#[test]
fn test_package_check_fails_when_cargo_listing_exits_nonzero() {
    let output = run_package_check_with_stub("printf 'Cargo.toml\\nsrc/lib.rs\\n'; exit 17");
    assert!(
        !output.status.success(),
        "expected package-check to fail when cargo exits 17; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_package_check_fails_on_empty_listing() {
    let output = run_package_check_with_stub("exit 0");
    assert!(
        !output.status.success(),
        "expected package-check to fail on empty listing; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_package_check_fails_on_forbidden_internal_paths() {
    let output =
        run_package_check_with_stub("printf 'Cargo.toml\\nsrc/lib.rs\\n.claude/settings.json\\n'");
    assert!(
        !output.status.success(),
        "expected package-check to fail on forbidden path; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_package_check_succeeds_on_clean_listing() {
    let output = run_package_check_with_stub("printf 'Cargo.toml\\nLICENSE\\nsrc/lib.rs\\n'");
    assert!(
        output.status.success(),
        "expected package-check to succeed on clean listing; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
