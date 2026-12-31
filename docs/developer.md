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
| `mm-providers` | Metadata and artwork from the internet, Trakt, and media servers in the network. |
| `mm-files` | Safe writes, tags of MP3 files, rename with undo, OS trash, images. |
| `mm-app` | Use cases, job queue and events: the only entry point for the interface. |
| `mediamanager` | The app: `app/` (no rendering), `ui/<feature>/`, `ui_tests/<feature>`. |

## Data folder, lock and backups

`app/backend/folder.rs` picks the folder: `MEDIAMANAGER_DATA`, then `MediaManager-Data` next to the app, then the one of the
user. In a test without the variable it panics. A portable folder can be planted, so it has to belong to the user, and
`data_folder` refuses it until the user has agreed (`failure.rs` asks, the command line only says so).

What the user has allowed is in `consents.json` in the config folder of the user (`mm-app/src/consent.rs`), as hashes that
begin with the data folder: commands with program and arguments, and for a portable folder also program paths and server
addresses. `UserCommand::is_allowed` is not stored with the settings. **Read settings with `Core::settings`** when a program
is started or a key is sent; `core.store.settings()` holds what nobody has checked. `App::save_settings` takes everything in
it as said by the user, so only the interface may call it.

`App::open` holds a lock on `in-use.lock` for as long as the app lives; a second process gets `Error::InUse`. So a test that
opens the same folder twice has to drop the first app. The window tries for 3 seconds, because after a restart the old
process may not have ended.

A backup is a copy of the database (`VACUUM INTO`) with a table `backup` that holds `looks.json`. `read_backup` copies the
file to `restore.new`, checks it (size, version, integrity, and before anything is written the same `sqlite_schema` as a new
database of that version, with the code of every trigger) and takes away what could do harm: the paths of `ffprobe` and
`yt-dlp`, and addresses of servers this computer has a key for. `accept_backup` renames the folder to `restore`; the next
`App::open` exchanges the files before anybody uses them and forgets the permissions of commands. A present database that
cannot be opened goes to `backups/damaged-…` with its `-wal` and `-shm`; a backup that could not be restored stays in
`restore.failed`. A new setting that starts a program or sends a secret somewhere belongs in `distrust`
(`mm-app/src/backup/mod.rs`) and in `consent.rs`.

## Offline library

`mm-app/src/offline/`. The chosen folder holds `library.mmoffline`, a backup with reduced settings (appearance and default
profile only) and, in the text of its looks, the time it was written, and `images/0012/12034-1735400000.jpg`: file id /
1000, file id, time of change. The name follows from the `ImageRef`, so there is no index.

File ids mean nothing in another database. So the data folder has a random id (`offline.id`), which a restore removes, and
the offline folder has a copy of it in `library.id` (`offline/id.rs`). Updates and the image fallback use only a folder with
the own id. When a folder of another library is taken over, the id is written last. Its second line is a fingerprint of
what was copied as a whole; as long as it is the same, there is no update.

`JobKind::Offline` adds missing images, replaces the database in one step and then removes images nobody refers to. Only
files with exactly such names, and unfinished writes older than an hour, are ever removed, and links are not followed.
Folders of libraries that do not answer within 5 seconds count as away; their images come from the thumbnail cache only. It writes only when `library.mmoffline` is
there: an unmounted drive must not be filled at its mount point. `keep.rs` starts it when nothing has changed for a while.

`App::open_offline` works on a copy in a temporary folder and never writes to the chosen one. Reading only does not depend
on the UI: the store refuses writes (`Store::read_only`), the job queue is closed, the disk is `Disk::Keep`, and there are no
keys, providers or servers. What the UI blocks goes through `commands::read_only` or `commands::locked`; pages that are
there for changes are listed in `Route::is_for_changes`. `MediaManager --offline <folder>` opens it in a process of its
own, which does not touch the data folder and its lock or log.

## Without a window

`src/cli/` parses the arguments by hand and calls the same functions of `mm_app::App` as the pages. A preview of a match is a
scrape job with `Files::Preview`: it asks the sources and works on a copy of the database. `App::stop_on_signals` turns
INT, TERM and HUP into the end of all jobs, so that no program of the user outlives the call. A trailer job follows a match
as in the window: only when the setting for it is on. `nohup` has no effect, because HUP is handled.

## Titles by folder

`app/folders.rs` works out one level of the folder view from `MovieRow::home` and `ShowRow::home`; nothing there reads the
drive. It runs on the worker right after `arrange`, and `Arranged` holds the result: `shown` are the titles listed one by one,
`fitting()` also those in the folders on the page. **Actions on all titles use `fitting()`**, the keyboard and Select All
use `shown`. Positions on the page count the folders first (`LibraryView::title` returns `None` for them). A folder with one title
is no level, unless the scan stored `MovieLayout::SharedFolder` for it or another title lies in it.

## Commands of the user

`mm-app/src/commands/`: the program starts without a shell, in a process group of its own (`process.rs`, also for `yt-dlp`).
The whole group ends when the program ends, is cancelled or takes too long, so a command cannot leave anything in the
background; a program that opens a group of its own escapes this. The facts about a title are always in the environment
(`MM_TITLE` and others). A placeholder is a whole argument, and there is none for the title: it comes from the
internet, and no list of programs that take text for code can be complete. Names of files hold titles too: programs in
`LAUNCHERS` get no placeholder, except `INTERPRETERS` after an existing script file and without an option behind it. The user
decides with `is_allowed`, which counts for the program, its arguments and when it runs by itself.

## Scans that start by themselves

`mm-app/src/watch` is one thread that sleeps until macOS reports a change, a job ends or a scan is due. It has no list of
what the app writes itself: before a scan, `mm_scan::has_changes` compares the reported paths with what the library knows.
So whoever writes a file into a library must store it under `Core::change_items`, or a needless scan follows. A scan
that is cancelled or fails is made up for after ten minutes. Tests and demo mode have no watcher unless they call
`App::scan_by_itself`.

## Scans of some folders

`App::start_folder_scan` is a `JobKind::Scan` with `JobStatus::folders`; the watcher and the time of the last scan do not
count it. It must store for the titles in these folders what a scan of the whole library would. Grouping looks at
neighbours, so `mm-scan/src/part.rs` puts the known files of all folders that are not read into the tree as unchanged ones,
and the usual rules run on the whole tree. Then:

- Titles without a file in the wanted folders are left out of the result, and files elsewhere are never missing.
- A title with files on both sides, or a new file that has left another folder, makes the scan read these folders as well
  and start over. So a season reads its show, and `Heat CD1` the other parts.
- Of the folders above only the files are read, and in those below the root also subfolders that the library does not
  know: they can decide what the folder is.
- A library folder that was away is scanned as a whole.

A new rule for grouping needs nothing here as long as it only looks at the tree. `mm-app/tests/scan_folders.rs` compares
both kinds of scan; its ignored test does so for random folders.

## Files are written after a question

Whatever changes files in media folders takes a `mm_app::Files`: write, write exactly what a preview showed, change only
the library of the app, or make the preview. A preview is no second renderer: the use case runs on a database transaction
that is rolled back (`Store::rehearse`), and `disk.rs` notes the changes instead of making them. It runs on a copy of the
database in memory (`Store::copy`), so a slow network drive keeps nobody else from saving. `Files::Shown` rehearses
again first and fails with `Error::FilesChanged` when anything differs from the preview. So a use case must change files
only through the methods of `Core` in `disk.rs`; renames have their own preview and journal.

In the UI everything goes through `ui/confirm/`: `ask` for calls with a preview, `ask_plainly` for work whose files are
not known yet. `MEDIAMANAGER_DEMO='lib/movies?open=confirm'` shows the question.

Images of actors (`mm-app/src/artwork/actors.rs`) are the one kind of file the library does not know: scans leave the
hidden folder `.actors` out, so the disk tells which are there, and an existing one is never replaced. An extra backdrop
takes the first number that is free on the disk.

An artwork job never replaces a file the library does not know (`ErrorCode::Changed`), and after another match it only
trashes extra backdrops whose names the app gives itself, and only when it has new ones.

Covers inside music files (`artwork/embedded.rs`) are candidates like all others. Their address, `in-track:<file>:<hash>`,
is read from the file again when it is needed; `embedded::load` is the one place that loads an image of a candidate.

## The log on screen

`App::take_records` gives what happened since the last call: jobs that ended, with problems and files, and files that
changed outside of jobs (`mm-app/src/record.rs`). `disk.rs` and the renames note a file after it changed, never for a
preview. A use case that runs as a job must work on `Core::for_job`, or its files stand alone in the log. The files of a
job come with its end, so thousands of them make no events; `AppEvent::FilesChanged` only says that there is something to
take. Not noted: folders that are only created, removed when empty or changed in letter case, the images of the offline
library, and what the user's own commands do.

`app/logbook.rs` keeps the entries in memory: the latest 2,000, with 500 problems and 500 files per job. Every message at the bottom left
goes there by itself. Use `toast_problem` or `problem_anywhere` for what did not work, or the log does not show it as a
problem. `MEDIAMANAGER_DEMO=log` shows the page. It has nothing to do with the log file, which is written by `tracing`.

## Renames

`mm-naming` plans the names from what the library knows, `mm-app/src/rename/unwanted.rs` adds the unwanted files it finds on
the disk, and `mm-files` runs the plan from the journal. The job plans again and refuses every title whose plan is not the
one of the preview. Marks in the journal can be missing at its end after a crash, so an undo compares with the disk; what
stays unclear is reported (`ErrorCode::Unclear`), never guessed. Only `RenameOperation::Trash` is marked before it runs:
the journal must never say less than what is in the Trash. An undo cannot take it back and reports it.

A library folder that cannot be read, or that looks empty to a scan and has none of the names of the journal, is offline
(`drop_offline`): nothing is settled then, and the run stays open. When the drive is there but a file is at none of its
names, the user took it away: "Keep" and undo finish the rest, close the run and mark the operation as `missing`, for the
history (`mm_domain::rename::missing_files`).

The cleanup keeps what is in doubt. `MORE_VIDEOS` and `PROTECTED` in `unwanted.rs` are types that only it knows; in the
lists of `mm-parser` they would change what a scan takes for a video.

The templates come from `Library::rename_templates`: the rename profile the library chose, or else the templates of its
rules. Nothing else may read `Profile::templates` to name files.

Music (`plan/albums.rs`, `mm-app/src/rename/music.rs`): only a folder with exactly one album gets another name, and the
folder of an artist only as a whole, when all in it is theirs; `ArtistPlace` says how an album lies to it. The preview,
which also runs right before the rename, looks on the disk for lists that name the files (`lists.rs`); "Name differs"
does not. After a run `scan::place_again` gives the artists their folders as a scan would, so the next scan finds
nothing new.
`tests/rescan_music.rs` mixes changes, writes, renames and undo at random and compares with a first scan.

## Tags of MP3 files

`mm-files/src/mp3` changes single text frames and copies all other bytes; `lofty` would drop what it does not know, so it
only reads: before, and as a second opinion on the result (`check.rs`). `patch.rs` makes the new file in memory. What is
unclear about a file is a `Refusal`, never a guess. The preview reads only the start and the end of a file (`ends.rs`).
`replace.rs` reads the whole file, compares it with what was shown and saves the old tags. If the new tag is as long as the
old one, it overwrites only the tags and reads them back: on a network drive that takes a fraction of the time. A write that
is cut off leaves a mix of both tags, and `recover_tags` puts the old ones back. Otherwise it writes a copy beside the file,
reads that back and renames it over the file. It stays the only way to write music files.

On a network drive macOS makes that rename in two steps, so a `.mm-write-*.tmp` in a music library can be the only copy of
a song. Never delete one there. So `mm-app/src/tags` notes each write in `tag-backups/<time>/run.json` before it starts, and calls
`LibraryRoot::recover_tags` for those without an end: when the app starts, before each scan of a music library, and when a
drive is back. An entry ends only when the song has its name again. The old tags lie beside `run.json` until the user removes
them. `Disk::write_tags` refuses without the setting `write_mp3_tags`; restoring never does.

After a write or restore `reread.rs` stores the new tags of the file itself and leaves the album alone. A scan would take
over what the tags say wherever the library has its values from tags, and after a write that is everything.

## NFO files of single episodes

Kodi 22 prefers `<video>-S01E02.nfo` to the common NFO of a video with several episodes. A scan reads both: the newer file
wins for each field, a tie goes to the single one, and what only the other has is kept. Before the app writes a single one
it fills gaps of the library with what it never read of it (`take_unread` in `mm-app/src/nfo/shows.rs`), but never locked
fields, what this very save changed, or what the user noted (watched, rating). One with an old episode number goes
to the Trash. All of this needs the setting, except for the reading.

## Libraries with movies and series

`LibraryKind::Mixed` has both. Whoever needs to know what a title is asks the title (`ItemRef::is_of_show`, `TitleRow`),
never the library; `LibraryKind::has_movies` and `has_shows` only say what a library can have. A job can work on both
kinds, so it takes its sources per title from `scrape::JobSources`.

`mm-scan/src/mixed.rs` splits the folders of a root, and `movies::group` and `shows::group_shows` do the rest as in a
library of one kind. **A scan never changes the kind of a title it knows**, also when its files were missing or have another
path now (same size and time). So a known show makes its folder a show, and a folder with a known movie is none; a movie
inside the folder of a show stays a movie. What nobody owns goes by signs, from the top:

- `tvshow.nfo`, or a season or episode folder with a video. Such a folder is still none when shows with an NFO file or
  seasons of their own lie beside it.
- More than half of the videos have season and episode in their names, and nothing else with videos lies below. Loose
  episodes beside other titles are unassigned, as those in the root.
- Everything else is a movie.

The user corrects the kind (`mm-app/src/kinds.rs`): the answer goes into `folder_kinds`, before every sign, the titles in the
folder are removed from the database, and a scan finds the files again. A library of one kind can become mixed
(`App::save_library`), but not the other way.

A movie folder template without `/` and `${parent}` leaves a movie of a mixed library beside its neighbours
(`MovieToRename::stays_beside_others`); every other template builds the path from the root, as in a library of movies.

## Versions the user sorted

`mm-app/src/versions.rs` names, splits and merges in the database only, and marks the movies with `movies.by_hand`. The scan
groups by names as always; then `scan/assigned.rs` gives the videos of marked movies back to them. Whatever groups files
into movies must go through `regroup`, or the next scan undoes what the user decided. Movies of different library folders
cannot become one: a movie has one root.

`MEDIAMANAGER_DEMO=duplicates` shows the duplicates; the links `duplicates?open=merge` and `duplicates?open=versions` of the
pictures show the dialogs.

## Orders of episodes

A show has one `EpisodeOrder`. `Alternative` is an episode group of TMDB or a season type of TheTVDB: `Show.alternative`
says which one, `EpisodeNumbers.alternative` holds the numbers. Unlike the other orders it has no next best number, so an
episode that is not in it has none. `aired` stays the number of the first broadcast, for Trakt and for images.

- `mm-app/src/order.rs` changes the order of a show and the numbers of files. An `Episode` row belongs to its file: what the
  user noted, locks and images stay with it, only numbers and metadata change. Rows without a file follow the source.
- A number that agrees with the file name stays, and the file becomes the episode with it in the new order. Any other
  number came from the user or an NFO file, so the file keeps its episode.
- No two files become one episode or get one number (`Change::targets`), except for versions that shared it before. Locked
  episodes come first, then names, then the others; who is left gets no number.
- Nothing changes an episode that is locked as a whole, with or without a file: a new order works around it, and other
  numbers for its file are refused (`Error::EpisodeLocked`).
- Parts of an existing NFO go to the episode with the same id, else with the same former number (`episodes::blocks_of`).
- Which episode a file was says its number, not the id: the user can have changed it after the match.
- `set_episode_order` compares with the `EpisodeChanges` that the user saw and fails with `FilesChanged` otherwise.
- A scan knows episodes by their files and puts the numbers of new files into the field of the order
  (`EpisodeNumbers::set`). A match asks for the order again (`Sources::renumber`); without an answer nothing changes.
- A match with another title goes back to the usual order. Sources have no images for the seasons of an alternative order.
- NFO files hold the numbers of the order. No tag says which order it is.

The pictures `show/series-0?open=order` and `open=numbers` show the dialogs.

## Saved views and exports

Saved views (`app/saved_views.rs`) are part of `looks.json`. A view or another part of that file that cannot be read is left
out and logged; the rest stays, and the old file is kept as `looks.json.bak`. So a new `Criterion` needs no migration, but
renaming one loses the views that use it.

`App::listed_titles` collects the facts and `app/export/` makes the file. The field names of `ListedTitle` are the column
names of CSV and JSON, so they must not change. CSV has semicolons when the app speaks German, otherwise commas. Text that
a spreadsheet would take for a formula gets an apostrophe in front; `-30-` stays as it is (the exact rule and how to undo
it are at the top of `csv.rs`). The web page loads nothing and holds no paths.
`MEDIAMANAGER_DEMO='lib/movies?open=export'` shows the dialog, `open=save` the one for a view.

## Several sources for one title

`mm-app/src/scrape/sources.rs` asks the first usable source of the settings which title it is, and the others with the ids
known by then. `fill.rs` only fills what is empty; ratings are collected from all. A further source that fails is noted
once in the job and never makes a title fail; `outages.rs` decides when a source is left out and when it is tried again. A new source implements the traits in `mm-providers/src/provider.rs`, gets a
line in `Online` (`mm-app/src/services.rs`) and a key row in `ui/settings/sources`. Without a key it is never called.

## Trailers and subtitles

`mm-app/src/trailers` never hands a link of the metadata to `yt-dlp`: `links.rs` builds it anew from the site and the key of
the video. `ytdlp.rs` starts the program without a shell, in a process group of its own that ends with the job, and with
limits for time and size. The group is killed before the program is waited for, because its number may belong to others
after that. It writes into a temporary folder; the result goes into the library through `disk.rs` if it is an MP4 file. A
new option for `yt-dlp` belongs before the `--`. Scans, renames and the Trash may run during a download, so a job looks up
the title and its folder again inside `JobContext::place`, which keeps them away while the file is written.

`mm-app/src/subtitles` searches by the hash of the file and by ids; only a search by hand also uses the title. Of an episode
only the aired number is sent. For a part of a movie, a file with several episodes and an episode without that number, a job
takes nothing but what has the hash of the file. Languages are codes of two letters; Portuguese and Chinese may have a
region (`Heat.pt-BR.srt`, `REGIONAL` in `mm-domain/src/languages.rs`). The client in
`mm-providers/src/opensubtitles` sends the token to the API host only. The file itself comes through
`mm-files/src/subtitles.rs`, which takes nothing but a small SubRip file from the internet. Each download counts for the
user, so a preview never makes one, a job leaves out videos that `ffprobe` has not read, and a second try after a changed file uses the first download again.

Tests use a script instead of `yt-dlp`. Set `trailers.ytdlp_path` in each test that may start a trailer, or it finds the
real one of the computer.

## Media servers and Trakt

Whoever writes, moves or trashes a media file calls `Core::file_changed`. It only takes a note; `mm-app/src/servers/refresh.rs`
sends one message per server when no job works on files and nothing changed for five seconds. Nothing is tried again, and notes
are lost when the app ends. Tests and demo mode tell nobody unless they call `App::refresh_servers`.

`mm-app/src/sync/compare.rs` holds the rules of a sync as a pure function; `take_over` in `sync/mod.rs` is the one place where
watched state and ratings of others come in, and it only writes to the database. The refresh token of Trakt works once, so
`sync/trakt.rs` renews it under a lock and never cuts that short. The client in `mm-providers/src/trakt` has no request that
removes something. A comparison is only good until the next sync starts (`Core::syncs`), or plays would be sent twice; a rating
is replaced only if it is still the one that was compared. Tests use the local server in `mm-providers/src/test_server.rs`.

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

Run `scripts/make-signing-cert.sh` once: it makes a certificate of your own, "MediaManager Local Signing", in the login
keychain, and macOS asks for your password to trust it. Builds that are signed with it count as the same app, so macOS keeps
the permissions for folders and network drives. Without it the app is signed ad hoc.

API keys and logins are in `keys.json` in the config folder (`KeyFile` in `mm-app/src/settings.rs`), not in the keychain:
that goes by the single build unless Apple issued the certificate, so it asked again after each update. The file is only
readable for its owner, but any program of that user can read it. What older versions left in the keychain moves over when
it is first needed.

`scripts/package-app.sh` writes `target/release/MediaManager.app`. It is not notarized: on another Mac the first start needs
right-click > Open. It needs `cargo install --locked cargo-about`, which collects the licences of all libraries; a licence
that is not in `scripts/licenses/about.toml` stops it. After changing the icon, `crates/mediamanager/assets/icon/AppIcon.svg`, run
`scripts/make-icon.sh` (needs Inkscape).

## Publish a release

The GitHub runners cannot build the app, so releases are built on a Mac:

1. Set `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and give `CHANGELOG.md` a section
   `## <version> - <date>`. It becomes the text of the release. Commit.
2. `git tag -a v<version> -m v<version> && git push origin main v<version>`
3. `scripts/publish-release.sh` builds and signs the DMG and publishes the release. It stops when the files differ from the
   tag or the certificate is missing.

The [Homebrew tap](https://github.com/Ragin-LundF/homebrew-tap) follows within an hour, or right away with its workflow
**Update casks**.
