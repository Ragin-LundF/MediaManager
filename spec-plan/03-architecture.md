# Architecture

Binding for every ticket. Changes to this file need a note in `06-decisions.md`.

## Stack

Tauri 2 shell, Rust core, React 19 + TypeScript + Vite webview (same stack as `renamer`). SQLite (`rusqlite`, bundled)
holds the library. The webview only renders: no file access and no network from TypeScript.

Why not GPUI or egui (used by wayfold and rudownloader): this app is a poster wall with several visual themes, long
forms and animated transitions. CSS does that best, and the UI can be checked in a plain browser with mock data.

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
| `src-tauri` | commands, events, DTOs, image protocol. No logic. | IPC | mm-app |
| `ui` | React app, `src/features/<feature>/`, `src/shared/` | IPC | - |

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
- Grids and tables are virtualised. Search, filter and sort on loaded rows run in the UI in < 50 ms.
- A rescan compares path + size + mtime, and reads only changed files. `ffprobe` runs as its own later job.
- Database writes are batched in transactions. WAL mode, one writer, several readers. No N+1 queries.
- Images are served from a thumbnail cache through a custom `mmimg` protocol, sized for the grid.
- Never block the UI or the async runtime: file, database and process work runs on worker threads.
- Targets (release build, local SSD): first list with 5,000 movies < 300 ms from the database; unchanged rescan of
  5,000 movies < 3 s; scrolling at 60 fps.

## Safety rules

- User media is precious. Nothing is deleted: removal means OS trash. Rename always has a preview and a journal; undo works.
- Never overwrite an existing target. Validate every generated path: inside the library root, no `..`, sanitised.
- Write to a temporary file in the same folder, then rename. An existing NFO's unknown elements survive a rewrite.
- API keys live in the OS keychain, never in the database, logs or error messages.
- Text from providers and NFOs is untrusted: XML without external entities, no raw HTML in the UI.

## Runtime

`mm-app::App` is the only entry point for `src-tauri`. Long work is a **job** (scan, probe, scrape, rename, artwork) with
id, progress, cancel and per-item errors. Jobs publish events; the UI throttles them. One failing item never stops a job.

## Conventions

- Edition 2024, `rustfmt` width 120, clippy `pedantic` as warnings, `unwrap_used` denied outside tests, `unsafe` forbidden.
- Library errors with `thiserror`. No stringly typed errors across crates.
- IPC types are generated with `tauri-specta`; a test fails when the TypeScript bindings are stale.
- UI strings only through i18n; a test proves German and English have the same keys. Core sends codes, not sentences.
- Tests: unit tests next to the code, fixtures in `tests/fixtures`, temp folders only. **Never touch real media or any
  folder outside the repository and the temp directory.** No live network in tests; providers use recorded answers.
- Cargo through `/opt/homebrew/opt/rustup/bin`. Tests and dependencies build without debug info.

## Checks before every hand-over

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
npm --prefix ui run typecheck && npm --prefix ui test && npm --prefix ui run build
```
