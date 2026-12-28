# Decisions

| # | Decision | Reason |
|---|---|---|
| D1 | GPUI + `gpui-kit`, built like `wayfold`; no Tauri | user decision, 2026-12-28 (replaces the first Tauri draft) |
| D2 | TMDB needs the user's own API key; tinyMediaManager's key is not reused | it was issued to that project (board question MM-Q1) |
| D3 | TVmaze is the keyless default for series | works out of the box |
| D4 | Kodi output is supported but marked "untested" | the user cannot test it |
| D5 | Working name "MediaManager" | can change later |
| D6 | MM-Q1 (TMDB key): the user accepted the recommendation on the taskboard; D2 stands | answered 2026-12-28 |
| D7 | Default server profile: Jellyfin, Emby, Plex; Kodi opt-in | user uses the first three; Kodi untestable |
| D8 | Artwork: write the union of names of the enabled servers | one library serves several servers |
| D9 | Official server docs win over tinyMediaManager naming (04 section 7) | docs are current |
| D10 | Multi-episode NFO: stacked `episodedetails`; Kodi 22 per-episode files are P1 | read by J, E, P, Kodi 21; Kodi 22 change unconfirmed |
| D11 | Cast omitted from NFO only when Plex is the sole server | Plex advises against it, others need it |
| D12 | Field locks live in the database; NFO gets `lockdata` only for whole-item locks | no server format for field locks |
| D13 | Set artwork/NFO files only if a "set info folder" is configured; default off | no stray files in media folders |
| D14 | Season folders padded (`Season 01`), specials `Specials` | Jellyfin docs recommend padding |
| D15 | Automatic match applies only on equal title and year +-1 with one candidate | wrong metadata is worse than none |
| D16 | Removing from the app never deletes files; trash is a separate confirmed action | media is precious |
| D17 | Subtitle/trailer download, Trakt, Kodi RPC, export, CLI are P1 | first run must be solid |
| D18 | UI has one `Backend` interface with mock and Tauri implementations | UI can be built and checked in a browser |
