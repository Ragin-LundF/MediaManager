# MediaManager

A native macOS app that keeps large movie and TV collections in order: metadata, NFO files, artwork and file names for
Plex, Emby, Jellyfin and Kodi. Written in Rust, after the ideas of
[tinyMediaManager](https://www.tinymediamanager.org).

| | |
|---|---|
| ![Movies as posters](docs/screenshots/posters.png) | ![Movies as spines on a shelf](docs/screenshots/shelf.png) |
| ![A movie as an opened case](docs/screenshots/movie.png) | ![Preview of a rename](docs/screenshots/rename.png) |

All titles and posters in the pictures are invented (demo mode).

- **Any number of libraries**, each with its own folders: movies here, series there, kids series somewhere else.
- **Large collections**: 5,000 movies and 400 series with 20,000 episodes open in well under a second
  ([measurements](docs/performance.md)).
- **Up to date by itself**: changed folders are scanned after a moment, and if you like all libraries once an hour, every
  6 hours or once a day (Settings > System). For changes that other computers make on a NAS, choose such an interval:
  macOS does not report them.
- **NFO files and artwork** with the names each of your media servers reads.
- **Matching** by ID, title and year. What is not certain waits for your decision.
- **Movie sets** that show which movies you do not have yet.
- **Renaming** by templates, with a preview and undo.
- Posters, spines or a table; five themes, light and dark; German and English; everything by keyboard (⌘K).

## Start

There is no download yet. [Build the app](docs/developer.md#build-the-app), or try it on invented data, without touching
any file: `MEDIAMANAGER_DEMO=lib/movies cargo run --release -p mediamanager`.

At the first start, choose your media servers and add a folder. The scan reads what is there and changes nothing. With
[ffmpeg](https://ffmpeg.org) installed (`brew install ffmpeg`), MediaManager also reads resolution, codecs and languages.

**Movies need a TMDB key.** It is free: create an account at [themoviedb.org](https://www.themoviedb.org/settings/api),
ask for an API key and enter it in Settings > Metadata sources. It is kept in the macOS keychain. Series work without a
key, through [TVmaze](https://www.tvmaze.com).

## Media servers

Choose yours in Settings > Media servers, for all libraries or for one. Then make each server read the files:

| Server | Setting there |
|---|---|
| **Plex** | Needs Plex Media Server 1.43.1 or newer. Set the agent of the library to *Plex NFO Movie* or *Plex NFO Series*, and turn on local assets for artwork. Movies in several files (`cd1`, `cd2`) are not supported by these agents. |
| **Jellyfin** | In the library, turn on *Nfo* as a metadata reader and put it first. Turn the *Nfo* metadata saver off, or both apps write the same files. |
| **Emby** | As in Jellyfin: the *Nfo* reader on and first, the *Nfo* saver off. |
| **Kodi** | Set the information provider of the folder to *Local information only*. Untested so far. |

## Your files are safe

- A scan only reads. Files are written when you match, edit, choose artwork, rename, or ask for NFO files.
- A rename shows every new name first, never replaces an existing file, and can be undone in the history, also after a
  crash.
- Nothing is deleted: replaced NFO files and images, and titles you remove from the disk, go to the Trash.
- Tags of other programs in an NFO file stay. Fields you edit are locked, so that no update changes them.
- Removing a library only forgets it. Your files stay.

Data of the app is in `~/Library/Application Support/MediaManager`.

## Credits

Metadata by [TMDB](https://www.themoviedb.org) and [TVmaze](https://www.tvmaze.com) (CC BY-SA). This product uses the
TMDB API but is not endorsed or certified by TMDB. Fonts and libraries: `Contents/Resources/Licenses` in the app, and
[NOTICE](NOTICE) for test data.
