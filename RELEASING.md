# Releasing

This is the self-contained checklist for cutting a release of
`lightstreamer-rs`. Every `1.x` release ships under the MIT licence
(`docs/adr/0001-mit-relicensing-clean-room.md`), and getting the release
mechanics wrong would undermine the clean-room claim the rewrite rests on.
Read `docs/adr/0001-mit-relicensing-clean-room.md` first if you have not: no
code in this tree may derive from the `legacy-gpl` branch or any `v0.*` tag,
and every wire-format behavior must trace back to the official TLCP 2.5.0
specification distilled under `docs/spec/`.

## 1. Every push already gates on this

`make pre-push` runs everything `.github/workflows/ci.yml` runs: formatting,
Clippy, the full feature-matrix test suite, a release build, rustdoc with
warnings denied, `cargo deny check licenses advisories`, an MSRV build/test
against the `rust-version` declared in `Cargo.toml`, the packaged-file-list
check, and the English-only comment check. If `make pre-push` is not green,
nothing below matters yet — fix that first.

## 2. Automated release-time gate

```
make release-check
```

Checks, from the current `Cargo.toml`/`LICENSE`/`CHANGELOG.md`/package list:

- the version is `1.x` with no pre-release suffix (`-alpha`, `-beta`, `-rc`);
- `Cargo.toml` declares `license = "MIT"`;
- `LICENSE` exists, contains MIT text, and is present in
  `cargo package --list`;
- `CHANGELOG.md` states the relicensing (mentions both MIT and GPL);
- `cargo deny check licenses advisories` and `make package-check` (no
  `.claude/`, `.agents/`, `.codex/`, or `rules/` in the package) both pass.

This target is deliberately **not** part of `pre-push` or CI: asserting "no
pre-release suffix" would fail on every ordinary alpha-stage push. Run it only
when you are actually about to tag.

## 3. Manual gates — not automatable, do not skip

None of these are things a script can decide on its own; each requires explicit
human review from a clean checkout before tagging and publishing.

- [ ] **Clean-room provenance audit passes.** Every wire-format behavior in
      `src/` cites the chapter and section of `docs/spec/` it derives from, no
      file carries foreign copyright or copyleft notices, no code derives from
      the `legacy-gpl` branch or any `v0.*` tag
      (`docs/adr/0001-mit-relicensing-clean-room.md`), and every dependency
      matches `deny.toml`'s MIT-compatible allow-list.
- [ ] **Architecture and public surface review passes.** Compile-time module
      boundaries (`client → session → {protocol, transport port}`, zero I/O or
      async in `src/protocol/*`, enforced by `tests/architecture.rs`) hold, no
      private layer or third-party transport/parser type leaks through
      `src/lib.rs`, `#![forbid(unsafe_code)]` holds, and library paths remain
      free of `.unwrap()`, `.expect()`, and unchecked indexing.
- [ ] **Transport support matches documentation and ADR-0002.** Verify a
      passing result for **session creation, rebind, recovery, liveness
      timeout, and resubscription** on **each** of WebSocket, HTTP streaming,
      and HTTP long polling (`docs/adr/0002-all-three-transports-in-1-0-0.md`)
      — checking each existing per-transport suite alone can miss an entire
      scenario on one transport — and confirm any remaining transport-specific
      limitations or coverage gaps are documented accurately in `README.md` and
      `docs/README.md`.
- [ ] **Every runtime dependency has a recorded justification.** For each
      runtime dependency in `Cargo.toml`, confirm its purpose, enabled
      features, MSRV impact (`rust-version`), and MIT-compatible licence.
      `cargo deny` confirms licence compatibility of the resolved graph; this
      check confirms each dependency belongs in the public library surface.
- [ ] **Protocol, session, and security invariants are verified.** Confirm
      credentials, session identifiers, and control links are redacted from
      logs, `Debug` output, and errors; subscription recovery, liveness, and
      bounded backpressure behave as documented; and any known open defects are
      either resolved or explicitly documented as deferred.

## 4. Release procedure

Once every gate above is green:

1. Bump `version` in the root `Cargo.toml` to the target `1.x.y`. This crate
   has no other workspace members to update — there is nothing analogous to
   examples-as-separate-crates here.
2. Finalize the `CHANGELOG.md` `[Unreleased]` section: give it the release
   version and date, confirm the licence section still accurately describes
   what shipped.
3. **`make clean` first**, then `make release-check` and `make pre-push`
   against the bumped version (a version bump touches `Cargo.lock`; re-run the
   full gate, not just `release-check`). Verify from a clean build, not an
   incremental one: an incremental `target/` can hide a real failure behind a
   stale artifact, or manufacture one — switching toolchains mid-investigation
   (`cargo +1.85` vs `cargo +1.88` against the same `target/`) produced a
   false-positive error while building the MSRV gate, and it only went away
   after `cargo clean`. Do not let that happen at release time, when it is
   much more expensive to notice.
4. Commit the version bump and changelog finalization.
5. Tag the release: `git tag -a v1.x.y -m "v1.x.y"`.
6. Publish: `cargo login <token>` (never commit or echo the token), then
   `cargo publish --dry-run` first, inspect its output, then `cargo publish`.
7. Push the tag: `git push origin v1.x.y`.
8. Create the GitHub Release from the tag, with the `CHANGELOG.md` section for
   this version as the release body. Call out the MIT relicensing explicitly
   in the release notes, not just in the CHANGELOG.
9. Notify `@daniloaz` that the crate has been rewritten and relicensed
   (courtesy, not obligation — see the note at the end of
   `docs/adr/0001-mit-relicensing-clean-room.md`).

## 5. Never do this

- Never yank or relabel versions ≤ 0.3.3 — they are legitimate GPL-3.0-only
  history, not a mistake to correct.
- Never add IG account credentials, a Lightstreamer demo-server password, or
  any other live-service secret as a CI secret, and never run the
  credentialed examples (`examples/ig_stream.rs` and friends) in CI — they are
  for a human to run locally against a real account.
- Never weaken `deny.toml`'s license allow-list or Clippy's `-D warnings` to
  make a release gate green — fix the underlying issue instead.
