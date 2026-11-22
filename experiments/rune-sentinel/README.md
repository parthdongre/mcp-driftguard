# Sentinel evidence in Rune

Standalone native viewer for Sentinel decision evidence. It supports synthetic fixtures and a read-only snapshot of an existing local workspace. The macOS Rust desktop package bundles the viewer as a companion. Open **MCP graph → Call history → Open native preview** to use the current desktop workspace.

The `allowed` scene shows a human baseline A, wording-only version B accepted by `same_capabilities`, a received response, and a later current block. Other scenes cover a pre-dispatch denial (`denied`), ambiguous delivery (`unknown`), old-engine evidence (`legacy`), and oversized Unicode definitions (`large`).

## Reproduce

Rune is pinned to `e61dc49e9dda2ce2d206766f67c633972800c4ad`; `rust-toolchain.toml` selects Rust 1.99.1. This crate mirrors Rune's required platform/accessibility patches at that revision. Its own lockfile freezes dependencies independently from DriftGuard. The explicit `tooling` feature keeps headless snapshots and trees available in release builds. From this directory:

```sh
cargo fetch --locked
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
cargo run --release --locked -- --snap /tmp/sentinel-rune.png --scene allowed
cargo run --release --locked -- --snap /tmp/sentinel-rune-large.png --scene large
```

Run without arguments to open the fixture window. Use Tab and Space to disclose the retained definitions. Rune's upstream `AppSpec` handles `--snap` and `--scene`; no separate fixture CLI is introduced.

## View a workspace

For a standalone development run, build the current Rust engine and pass absolute paths to the executable and existing review database:

```sh
DRIFTGUARD_RUNE_ENGINE="/absolute/path/to/driftguard-rust" \
DRIFTGUARD_RUNE_DB="/absolute/path/to/review.sqlite3" \
cargo run --release --locked
```

The engine reads the latest eight calls in a single read-only SQLite transaction
and gives Rune a versioned snapshot. Select a call to see its receipt, retained
definitions and validated audit event references. Version eligibility reflects
the time of the snapshot. Reopen the viewer to load a new one. The engine omits
individual definitions larger than 128 KiB of serialized JSON, and Rune bounds
the displayed text as described below. The database and engine paths come from
the launching process. Use a trusted engine binary and a database accessible to
your current OS user. Unset both variables to return to fixtures.

## Evidence and accessibility

The viewer uses typed deserialization of `../../rust-version/tests/fixtures/sentinel-evidence-v1.json` through `include_str!`. Unknown receipt versions display an explicit unavailable message. Unknown delivery values remain unknown. It labels historical decision and current version eligibility separately and shows the full captured digests. Definitions are plain escaped text; each preview is bounded to 4,096 Unicode characters and marked when truncated. The responsive comparison wraps into stacked panes on narrow windows.

Headless runtime tests check the rendered facts, AccessKit heading text, keyboard call selection and disclosure, narrow stacking, and bounded large previews. They do not establish VoiceOver usability or cross-platform accessibility parity. Native spoken VoiceOver review and an interactive Tauri startup comparison remain open. The [macOS preview measurements](../../docs/RUNE_AND_WORKOS.md#apple-silicon-preview-measurements) cover packaged renders, archive size, and interactive memory. Packaging is macOS-only.

The synthetic fixture contains no call arguments, credentials, responses, exception bodies or credential-derived hashes. Its digests identify synthetic tool definitions only; the illustrative event IDs have no relationship to a user's workspace.

## Attribution

View structure follows [Rune's hello example](https://github.com/anomalyco/rune/blob/e61dc49e9dda2ce2d206766f67c633972800c4ad/examples/hello/src/main.rs). Rune is MIT licensed, copyright 2026 Anomaly. The macOS package includes [RUNE-LICENSE](RUNE-LICENSE) under `Contents/Resources/notices`.

## Local verification — 20 November 2026

On this Apple Silicon Mac, `cargo fmt -- --check`, `cargo test --locked` (4 tests), and `cargo build --release --locked` passed with Rust 1.99.1. Release snapshots and element/accessibility trees were captured for `allowed` and a 420-point-wide `large` scene. Visual inspection confirmed readable decision/version/current-policy text and stacked narrow definitions. A repeated `allowed` capture was byte-identical (PNG SHA-256 `2d7fff3869b15ab0dad0f643ea0717c2e6a91b7d81e662c49f67299486a28f4b`). The release executable was 29,761,664 bytes on this build; this is not an installed-product or comparative renderer measurement.

The desktop sandbox did not expose a Metal device, so screenshot runs used the approved unsandboxed execution path; no code or permission workaround was added to the viewer. Outputs: `/tmp/sentinel-rune.png`, `/tmp/sentinel-rune.json`, `/tmp/sentinel-rune-large.png`, and `/tmp/sentinel-rune-large.json`. Native VoiceOver, startup/RSS comparison and other operating systems remain unmeasured.
