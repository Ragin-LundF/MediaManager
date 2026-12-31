# MediaManager

A native macOS app that keeps large movie and TV collections in order: metadata, NFO files, artwork and file names for
Plex, Emby, Jellyfin and Kodi. Written in Rust.

| | |
|---|---|
| ![Movies as posters](docs/screenshots/posters.png) | ![Movies as spines on a shelf](docs/screenshots/shelf.png) |
| ![A movie as an opened case](docs/screenshots/movie.png) | ![Preview of a rename](docs/screenshots/rename.png) |

All titles and posters in the pictures are invented (demo mode).

- **Any number of libraries**, each with its own folders: movies here, series there, kids series somewhere else,
  or movies and series together.
- **Music**: libraries for albums and artists, read from the tags of the audio files and from `album.nfo` and
  `artist.nfo`. A filter shows what is missing, such as covers, tags and years. Albums and artists
  are matched with MusicBrainz, TheAudioDB and, with your own token, Discogs. An album is only taken by itself when title,
  artist, tracks and their lengths fit exactly one, or when an id in its tags or NFO file names it and neither the artist
  nor title and tracks speak against that; all others wait for you. MusicBrainz answers one request a second, so
  a large collection takes hours; you see how long, and it goes on after a restart. When the service is overloaded, the
  job pauses and then goes on. You can edit albums and artists, write `album.nfo` and `artist.nfo`, choose covers and
  pictures, and rename folders and tracks, each with a preview first. `artist.nfo` and the pictures of an artist only go
  into a folder with the name of the artist. Covers inside the music files are offered first when you choose one. For
  albums without a cover, one clear front cover in the files is taken without asking a service; one smaller than 500
  pixels only when no service has a cover.
- **MP3 tags**: the page of an album can write what the app shows into its MP3 files: titles, numbers, disc, album, album
  artist, year and genre. This is off until you allow it (Settings > System); without it the app never changes an audio
  file. You see each change first and are asked every time, no field is emptied, and the old tags can be restored. Only
  the tags are written, never the sound. A file without room for the new tags is replaced by a copy and loses its Finder
  tags and special access rights, so try it with one copied album first.
- **Large collections**: 5,000 movies and 400 series with 20,000 episodes open in well under a second
  ([measurements](docs/performance.md)).
- **Up to date by itself**: changed folders are scanned after a moment, and if you like all libraries once an hour, every
  6 hours or once a day (Settings > System). For changes that other computers make on a NAS, choose such an interval:
  macOS does not report them. Or scan again right away: the whole library with ⌘R, or only the folder of a title or a
  folder of the folder view with a right click.
- **NFO files and artwork** with the names each of your media servers reads.
- **Matching** by ID, title and year. What is not certain waits for your decision.
- **Movie sets** that show which movies you do not have yet.
- **Duplicates**: movies, versions and episodes that are there more than once, next to each other with resolution, codec, languages and size (Go > Duplicates). You decide which goes to the Trash; the last video of a title always stays.
- **Storage** (Go > Storage): how much is free on each drive, and what the videos of each library take, by resolution.
- **Clean Up** (Go > Clean Up): finds what deleted videos leave behind: empty folders, folders without a video, samples, and unwanted files in the folders of your titles. You can see what is in a folder first, and nothing is picked for you. What you pick goes to the Trash after a question, and only if it is still exactly as it was shown.
- **Versions**: name them, split a file off as its own movie, or merge movies into one. Rescans keep what you decided.
- **Renaming** by templates, with a preview and undo. A library can choose its own rename profile, and unwanted files can
  go to the Trash on the way.
  For music, disc folders (`Album/CD 1`, `Album/CD 2`) keep their names, and tracks of several discs in one folder get the
  disc in front (`1-01`). A folder such as `Album CD1` is not renamed, because its number would be lost. Tracks keep theirs when the album has a playlist, cue sheet or checksum file,
  or when it is not clear which disc they are on. A folder that a playlist above it names stays as it is. Folders that
  hold more than one album are left alone.
- **Many titles at once**: genres, tags, studios, age rating and set of a whole selection, with the changes in the NFO
  files shown before they are written.
- **Saved views** keep a filter, search and order under a name. Any list can be exported as a web page, CSV or JSON.
- Posters, spines, a table with the columns you want, or the folders as they are on disk; five themes, light and dark; German and English; everything by keyboard (⌘K).

## Start

On a Mac with Apple Silicon, with [Homebrew](https://brew.sh):

```sh
brew install --cask ragin-lundf/tap/mediamanager
```

Or take the DMG from the [releases](https://github.com/Ragin-LundF/MediaManager/releases). The app is not signed with an
Apple developer certificate. macOS refuses the first start: open **System Settings › Privacy & Security** and choose
**Open Anyway**.

You can also [build the app](docs/developer.md#build-the-app) yourself, or try it on invented data, without touching any file: `MEDIAMANAGER_DEMO=lib/movies cargo run --release -p mediamanager`.

At the first start, choose your media servers and add a folder. The scan reads what is there and changes nothing. With
[ffmpeg](https://ffmpeg.org) installed (`brew install ffmpeg`), MediaManager also reads resolution, codecs and languages.

**Movies need a TMDB key.** It is free: create an account at [themoviedb.org](https://www.themoviedb.org/settings/api),
ask for an API key and enter it in Settings > Metadata sources. It is kept in a file that only your user account can read. Series work without a
key, through [TVmaze](https://www.tvmaze.com).

More sources are optional, each with a key of your own in the same place: [TheTVDB](https://www.thetvdb.com) for series
and movies (some keys need a PIN too), [fanart.tv](https://fanart.tv) for artwork (a project key, not only a personal one), and [OMDb](https://www.omdbapi.com)
for the ratings of IMDb, Rotten Tomatoes and Metacritic. The first source says which title it is, the next ones fill what
it left empty; "Which source for what" on the same page sets the order.

## Trailers and subtitles

Trailers are loaded with [yt-dlp](https://github.com/yt-dlp/yt-dlp), which you install and keep up to date yourself, with
ffmpeg beside it (`brew install yt-dlp ffmpeg`). The app finds it, or you choose it in Settings > System. Pick a trailer
in the menu of a title, or get the missing ones for a selection. "Get trailers after a match" is off until you want it.

Subtitles come from [OpenSubtitles.com](https://www.opensubtitles.com), with an API key and an account of your own
(Settings > Metadata sources). Pick one for a video, or get what is missing in your languages for a selection; that never
takes translations by a machine, and leaves out videos that ffprobe has not read yet. Every subtitle counts for the daily limit of your account; the app shows what is left.

Files that are there stay, unless you pick another one and confirm.

## Media servers

Choose yours in Settings > Media servers, for all libraries or for one. Then make each server read the files:

| Server | Setting there |
|---|---|
| **Plex** | Needs Plex Media Server 1.43.1 or newer. Set the agent of the library to *Plex NFO Movie* or *Plex NFO Series*, and turn on local assets for artwork. Movies in several files (`cd1`, `cd2`) are not supported by these agents. |
| **Jellyfin** | In the library, turn on *Nfo* as a metadata reader and put it first. Turn the *Nfo* metadata saver off, or both apps write the same files. |
| **Emby** | As in Jellyfin: the *Nfo* reader on and first, the *Nfo* saver off. |
| **Kodi** | Set the information provider of the folder to *Local information only*. Untested so far. |

### Tell them about changes

Enter the address and key of your servers in Settings > Connections. After files have changed and all work is done, each
server looks at the changed folders. If a server sees the files under another path (`/data/media` instead of
`/Volumes/Media`), enter that path there; "Test connection" says which folders the server does not know. A server that
cannot be reached is noted once in the activity and disturbs nothing.

Kodi works through its remote control via HTTP and is untested so far.

### Take over what was watched

"Compare" in Settings > Connections asks Jellyfin, Emby, Plex or Kodi what was watched there, shows how much would change
here, and asks. Nothing is sent to the server but questions, and nothing becomes unwatched here.

- Jellyfin and Emby: choose the user first. The API key belongs to nobody.
- Plex: it is the account of the token.
- Titles are found by their ids (IMDb, TMDB, TheTVDB), never by name only. When one of these has another id for the title
  here, it is not the same title. All copies of a title become watched.
- An episode without an id both sides know is found by its series and its number, but only if the number means the same
  episode in the aired order and in the order the series has here.
- What is not in your library, has no ids, or may be another title, is counted, and the app can list it with the reason.

## Trakt

Sync what you watched, rated and own, from Trakt, to Trakt, or both (Settings > Connections). You need an app of your own
at [trakt.tv](https://app.trakt.tv/settings/apps); enter its client ID, then log in with the code that is shown.
Every sync first shows what would change and asks.

- Watched wins over not watched.
- The newer rating wins. When it is not known which one is newer, both sides keep theirs, and the app says how many.
- Nothing is ever removed, neither here nor at Trakt.
- Changes from Trakt and the media servers go to the library only. An NFO file gets them the next time it is written.

## Missing languages

The filter of a library has a group "Missing language": no audio or no subtitles in German, English and the languages you
chose for subtitles (Settings, Metadata sources). Subtitles in the video and subtitle files both count, forced ones do not. A
series is listed when one episode lacks the language. A track without a known language counts as another one. Videos that
`ffprobe` has not read yet are never listed.

## Damaged videos

The app marks videos that may be damaged: empty files, files that cannot be read as a video, files without a picture, and
videos that are less than 60 % as long as their title should be. The length is not compared for other cuts, parts,
specials, files with several episodes, recordings (TS, M2TS, MPG, VOB), and series whose episodes all have the same
runtime.

"Check videos" (menu of a title, selection, or ⌘K for the whole library) finds files whose end is missing, such as after a
broken copy. It works for MKV, WebM, MP4 and MOV; other files are listed as not checked. It only reads, less than 2 KB per
file as a rule, and never deletes anything.

## Your files are safe

- A scan only reads. Files are written when you match, edit, choose artwork, rename, or ask for NFO files.
- A title whose files you deleted leaves the lists with the next scan. The filter "Video not found" shows it, and it comes
  back with notes and ratings if its files do. While a drive is away, its titles stay visible.
- A rename shows every new name first, never replaces an existing file, and can be undone in the history, also after a
  crash.
- The log (View > Log) lists what happened since you opened the app: messages, finished jobs with their problems, and every
  file that was written, moved, put in the Trash or deleted. It can be copied as text and is gone when the app closes.
- Before files change, the app shows which ones, and what changes in each NFO file. You can also save in the app only.
- Nothing is deleted: replaced NFO files and images, titles you remove from the disk, and the unwanted files you listed for
  renaming go to the Trash. A network drive has none for the Mac; there they go to the recycle bin of the NAS
  (`#recycle` on Synology, `@Recycle` on QNAP). If it is switched off, the old file
  stays and the app says so, unless you allow deleting for good (Settings, System).
- Tags of other programs in an NFO file stay. Fields you edit are locked, so that no update changes them.
- Removing a library only forgets it. Your files stay.

Data of the app is in `~/Library/Application Support/MediaManager`.

## Backup

Settings > System > Backup writes library, settings, looks and saved views into one file. API keys and passwords are not
in it; they stay on this computer, in `~/Library/Preferences/MediaManager/keys.json`. Restore checks the file, shows what is in it, replaces everything in the app and
starts it anew. The state from before is kept in the folder `backups` of the app data, like the one from before an
update that changes the database; the last three of each stay. Restore opens those too. If the library is damaged, the
app offers a restore when it starts and keeps the damaged files in `backups`. Your own commands are in a backup with
their arguments, so put no passwords there; after a restore you allow them again. The addresses of media servers and the
paths of `ffprobe` and `yt-dlp` stay as they are on this computer.

The app also makes a backup by itself, once a week when it starts, if something has changed. The last three stay in
`backups/auto` and can be restored right in the settings; your own backups are never removed. There is a switch for it. If
the drive has less than about 1 GB left, no backup is made and the log says so. If the copy before an update fails, the
update does not happen and the app says why.

**Portable**: create a folder `MediaManager-Data` next to the app, and all data lies there instead, for example on an
external drive. API keys stay on each Mac. Move the app out of the download folder first, or macOS runs it
from another place and it does not find the folder. On each computer the app asks once before it uses the folder, because
it could come from somebody else. Program paths, own commands and addresses of media servers in it do not count there before
you have set, allowed or tested them in the settings. What you have allowed is stored in
`~/Library/Preferences/MediaManager`, never in the data folder.

## Offline mode

For a library on a NAS that you want to look things up in on the road: choose an empty folder on your notebook or a stick
in Settings > System > Offline library. The app keeps a copy of the library there, with small images but without your
videos, and updates it by itself some minutes after the library has changed. The app also shows the
images from it, which is quicker than reading them from the NAS and works while a drive is away.

"Open offline library…", also on the first page of a new app, opens such a folder in a second window. Search, filters,
details and exports work there, but nothing can be changed. The folder can be copied to another computer. Servers, your
own commands, tool paths, keys and the history of renames are not in it. Notes, ratings, watched marks, saved views, the
paths of your files and videos without a title are.

The folder belongs to this library. When another one is at its place, for example on another stick, or after you have
restored a backup, the app leaves it alone until you choose it again in the settings.

To turn it off, use the same place in the settings. That deletes nothing; remove the folder yourself.

## Without a window

For scripts and schedules, with the app closed:

```sh
alias mediamanager=/Applications/MediaManager.app/Contents/MacOS/MediaManager
mediamanager scan --all                             # finds new and changed files
mediamanager match --library "Movies"               # lists what would be written
mediamanager rename --library "Movies" --write      # really renames
```

Only `--write` changes media files. `match` overwrites NFO files with the new metadata and adds missing images; when a title
turns out to be another one, its old images go to the Trash. `rename` leaves unwanted files where they are unless you add
`--trash`. The list goes to the standard output, everything else to the error output. Exit codes: 0 done, 1 did not work, 2
wrong call, 3 done but some titles had problems, 4 the app is open or another call is running, 130 stopped, e.g. by Ctrl-C.
`--help` says more.

## Your own commands

Settings > Commands: a program with arguments, run from the menu of the selected titles or, if you switch it on, after
matching or renaming. The app shows the program and its arguments before the first run and after every change, and runs it
without a shell. When the program ends, everything it left running in the background ends too. Output and problems are in the
activity.

What is known about a title is in the environment: `MM_PATH`, `MM_FOLDER`, `MM_NFO`, `MM_TITLE` and `MM_YEAR`; what is not
known is not set. `{path}`, `{folder}`, `{nfo}` and `{year}` can also be arguments, each on its own. There is no `{title}`:
titles come from the internet, and some programs would run them as code. File names hold titles too, so shells and
interpreters get these arguments only after the path of an existing script file, with no option behind it, and programs that
start others (`env`, `xargs`, `watch` …) never do.

| Program | Arguments | |
|---|---|---|
| `/bin/sh` | `-c`, `echo "$MM_TITLE"` | works |
| `/Users/me/tidy.sh` | `--file`, `{path}` | works |
| `/bin/sh` | `/Users/me/tidy.sh`, `{path}` | works |
| `/bin/sh` | `-c`, `echo {path}` | refused |

## Credits

Metadata by [TMDB](https://www.themoviedb.org), [TheTVDB](https://www.thetvdb.com) and
[TVmaze](https://www.tvmaze.com) (CC BY-SA), images by [fanart.tv](https://fanart.tv), music by
[MusicBrainz](https://musicbrainz.org), the [Cover Art Archive](https://coverartarchive.org),
[TheAudioDB](https://www.theaudiodb.com) and [Discogs](https://www.discogs.com), ratings by
[OMDb](https://www.omdbapi.com) (CC BY-NC), subtitles by [OpenSubtitles.com](https://www.opensubtitles.com). This product uses the TMDB API but is not endorsed or certified by TMDB.
This application uses Discogs' API but is not affiliated with, sponsored or endorsed by Discogs. 'Discogs' is a trademark of Zink Media, LLC.
Fonts and libraries: `Contents/Resources/Licenses` in the app.
