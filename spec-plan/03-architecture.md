# Architecture

Binding for every ticket. Changes to this file need a note in `06-decisions.md`.

## Stack

Native Rust app built like `wayfold`: GPUI with `gpui-kit` =1.1.0 (gpui-component), no webview, no Node. SQLite
(`rusqlite`, bundled) holds the library. The app crate renders state and never does I/O on the UI thread.

## Crates

Dependencies point downwards only. Pure crates do no I/O.

| Crate | Responsibility | I/O | May depend on |
|---|---|---|---|
| `mm-domain` | entities, ids, enums, settings model, library profiles | no | - |
| `mm-parser` | file and folder names → title, year, season/episode, edition, source, language, file role | no | domain |
| `mm-nfo` | read and write NFO: Kodi, Jellyfin, Emby, Plex; keeps unknown elements | no (strings) | domain |
| `mm-naming` | artwork/NFO/trailer file names per media server; rename templates; rename plan | no | domain |
| `mm-scan` | walk roots, group files into movies/shows/episodes, detect changes | read | domain, parser |
| `mm-probe` | technical data via `ffprobe` | process | domain |
| `mm-store` | SQLite repositories, migrations | db | domain |
| `mm-providers` | metadata/artwork provider traits and implementations (TMDB, TVmaze, fanart.tv, ...) | network | domain |
| `mm-files` | safe writes, journalled rename + undo, OS trash, image download, thumbnail cache | fs, network | domain |
| `mm-app` | use cases, job queue, events, composition root | through the others | all above |
| `mediamanager` | the GPUI app: `app/` (actions, keymap, state, i18n; no rendering), `ui/<feature>/`, `ui_tests/<feature>/` | window | mm-app, mm-domain |

Inside a crate: one module per feature (`movies`, `tv`, `sets`, ...), files below ~400 lines.

## Core model

- **Library**: name, kind (`movies` / `tv`), colour, icon, 1..n root folders, metadata language, and a *profile*. Any
  number of libraries of the same kind may exist (Movies, Series, Kids series).
- **Profile**: which media servers to serve (Plex, Emby, Jellyfin, Kodi), NFO on/off, artwork kinds and names, rename
  templates. Global default, overridable per library.
- **Movie**, **MovieSet**, **Show** → **Season** → **Episode**, **MediaFile** (role: video, subtitle, artwork, nfo,
  trailer, extra), **Person**, **Rating**, **ExternalId**. Fields can be locked; scraping never overwrites a locked field.

## Performance rules (5,000+ movies, 400+ shows, 20,000+ episodes)

- Lists load as slim rows (no plot, cast or file list) in one call; details load on demand by id.
- Grids and tables are virtualised. Search, filter and sort work on the loaded rows, off the UI thread, in < 50 ms.
- A rescan compares path + size + mtime, and reads only changed files. `ffprobe` runs as its own later job.
- Database writes are batched in transactions. WAL mode, one writer, several readers. No N+1 queries.
- Images come from a thumbnail cache on disk, sized for the grid, decoded off the UI thread, and held in a bounded
  in-memory cache that also frees GPU textures.
- Never block the UI thread or the async runtime: file, database and process work runs on worker threads.
- Targets (release build, local SSD): first list with 5,000 movies < 300 ms from the database; unchanged rescan of
  5,000 movies < 3 s; scrolling at 60 fps.

## Safety rules

- User media is precious. Nothing is deleted: removal means OS trash. Rename always has a preview and a journal; undo works.
- Never overwrite an existing target. Validate every generated path: inside the library root, no `..`, sanitised.
- Write to a temporary file in the same folder, then rename. An existing NFO's unknown elements survive a rewrite.
- API keys live in the OS keychain, never in the database, logs or error messages.
- Text from providers and NFOs is untrusted: XML without external entities.

## Runtime

`mm-app::App` is the only entry point for the UI crate. It owns a tokio runtime on background threads; GPUI talks to it
through async channels. Long work is a **job** (scan, probe, scrape, rename, artwork) with
id, progress, cancel and per-item errors. Jobs publish events; the UI throttles them. One failing item never stops a job.

## Conventions

- Edition 2024, `rustfmt` width 120, clippy `pedantic` as warnings, `unwrap_used` denied outside tests, `unsafe` forbidden.
- Library errors with `thiserror`. No stringly typed errors across crates.
- Colours, sizes and fonts only through the theme (loaded from the design tokens); no literals in views.
- UI strings only through i18n; a test proves German and English have the same keys. Core sends codes, not sentences.
- Tests: unit tests next to the code, fixtures in `tests/fixtures`, temp folders only. **Never touch real media or any
  folder outside the repository and the temp directory.** No live network in tests; providers use recorded answers.
- Cargo through `/opt/homebrew/opt/rustup/bin`. Tests and dependencies build without debug info.

## Checks before every hand-over

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```
