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

RustRover has run configurations for this, demo mode, a test library, the checks and the app bundle (`.run/`).

| Variable | Effect |
|---|---|
| `MEDIAMANAGER_DATA=<folder>` | Another folder for the database, thumbnails and settings. Use it for every try-out. |
| `MEDIAMANAGER_DEMO=lib/movies` | Demo mode: invented titles, nothing is read or written. `app/demo/link.rs` lists what a link can say. |
| `MEDIAMANAGER_LOG=debug` | More of the log. It goes to the standard error output and to `mediamanager.log` in the data folder. |

A library with real, tiny videos to try everything on, in a new folder (needs `ffmpeg`; sizes are movies, series and
episodes):

```bash
cargo run --release -p mm-app --example generate_library -- /tmp/test-library 500 40 1200
MEDIAMANAGER_DATA=/tmp/test-data cargo run -p mediamanager
```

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

## Scans that start by themselves

`mm-app/src/watch` is one thread that sleeps until macOS reports a change, a job ends or a scan is due. It has no list of
what the app writes itself: before a scan, `mm_scan::has_changes` compares the reported paths with what the library knows.
So whoever writes a file into a library must store it under `Core::change_items`, or a needless scan follows. A scan
that is cancelled or fails is made up for after ten minutes. Tests and demo mode have no watcher unless they call
`App::scan_by_itself`.

## Checks

Run before every hand-over:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

Tests use temp folders only, never real media, and no network. UI texts live in
`crates/mediamanager/src/app/i18n/`; a test proves that both languages have the same keys.

Some tests need `ffmpeg`, the network or a lot of time, and only run by hand:

```bash
cargo test --release -p mm-app --test end_to_end -- --ignored   # all steps on a generated library; one show from TVmaze
cargo test -p mm-probe -- --ignored                             # the real ffprobe
```

[performance.md](performance.md) has the measurements and their commands. The pictures in `docs/screenshots` come from
`ui_tests/pictures.rs`, which paints demo mode without a screen.

## Build the app

`scripts/package-app.sh` writes `target/release/MediaManager.app`, signed ad hoc: the first start needs
right-click > Open. It needs `cargo install --locked cargo-about`, which collects the licences of all libraries; a licence
that is not in `scripts/licenses/about.toml` stops it. After changing the icon, `crates/mediamanager/assets/icon/AppIcon.svg`, run
`scripts/make-icon.sh` (needs Inkscape).
