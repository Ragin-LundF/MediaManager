# Developing MediaManager

A native Rust app: the interface uses GPUI through [`gpui-kit`](https://crates.io/crates/gpui-kit), SQLite holds the
library. There is no webview and no Node.

## Set up and run

Needed: Rust through [rustup](https://rustup.rs) (`rust-toolchain.toml` picks the version) and Xcode with its command
line tools. Homebrew's rustup is not on the default `PATH`:

```bash
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
cargo run -p mediamanager                             # MEDIAMANAGER_LOG=info shows more of the log
```

RustRover has run configurations for this, the checks and the app bundle (`.run/`).

## Crates

Dependencies point downwards only. Pure crates do no I/O.

| Crate | What |
|---|---|
| `mm-domain` | Entities, ids, settings and the types other crates exchange. Pure. |
| `mm-parser` | Facts from file and folder names. Pure. |
| `mm-nfo` | Reads and writes NFO files as strings. Pure. |
| `mm-naming` | File names per media server, rename templates and plans. Pure. |
| `mm-scan` | Walks library roots and detects changes. Read-only. |
| `mm-probe` | Technical data through `ffprobe`. |
| `mm-store` | SQLite repositories and migrations. |
| `mm-providers` | Metadata and artwork from the internet. |
| `mm-files` | Safe writes, rename with undo, OS trash, images. |
| `mm-app` | Use cases, job queue and events: the only entry point for the interface. |
| `mediamanager` | The app: `app/` (no rendering), `ui/<feature>/`, `ui_tests/<feature>`. |

## Checks

Run before every hand-over:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

Tests use temp folders only, never real media, and no network. UI texts live in
`crates/mediamanager/src/app/i18n/`; a test proves that both languages have the same keys.

## Build the app

`scripts/package-app.sh` writes `target/release/MediaManager.app`, signed ad hoc: the first start needs
right-click > Open. The icon is a placeholder; after changing `crates/mediamanager/assets/icon/app.svg`, run
`scripts/make-icon.sh` (needs Inkscape).
