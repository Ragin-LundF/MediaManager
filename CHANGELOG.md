# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## Unreleased

First version.

### Added
- Libraries for movies and series, each with its own folders, media servers and rename templates.
- Libraries with movies and series together. The scan tells from the folders which is which, a filter shows one of them,
  and a library that has only one kind can take the other later (Settings, Libraries) without changing its titles. If a
  folder was taken for the wrong kind, the menu of the title corrects it, also for several titles.
- Scan with NFO files, artwork, discs, movies in several files, versions and files with several episodes; technical data
  through `ffprobe`, with a second try for videos on a network drive that was asleep.
- A movie whose file was replaced by one with another name stays one entry, with your notes, ratings and locked fields.
- A title whose files were deleted leaves the library with the next scan. The filter "Video not found" still shows it, to
  remove it for good; if its files come back, so do your notes and ratings. While a drive is away, its titles stay.
- NFO files and artwork for Plex, Emby, Jellyfin and Kodi (untested). Tags of other programs are kept.
- Metadata and artwork from TMDB (with your own key) and TVmaze; a queue for matches that are not certain.
- More sources with your own keys: TheTVDB for series and movies, fanart.tv for artwork, OMDb for the ratings of IMDb,
  Rotten Tomatoes and Metacritic. Several sources fill one title together, in an order you choose.
- "Update ratings" for selected titles or a whole library changes nothing but the ratings.
- More backdrops per title, by themselves (how many and how wide is a setting) or one by one on the artwork page, and
  images of actors in `.actors` for Kodi (untested). Both are off until switched on in Settings, Media servers.
- Images can be made smaller and saved as JPEG (Settings, Artwork). WebP is always converted for
  Plex, which cannot read it, and when a largest size is set.
- Editing of movies, sets, series, seasons and episodes, also of several titles at once, with locked fields.
- Several titles at once: add, remove or replace genres, tags and studios, and set or remove the age rating.
- Saved views: filter, search and order of a library under a name, in the bookmark menu of the filter bar and in ⌘K, which
  also offers the actions for the selected titles.
- A button behind the name of a movie, series, season, episode or set copies the title.
- Log (menu View, ⌘K, and a link in the activity): every message in full, every job that has ended with its problems, and
  every file the app wrote, moved or put in the Trash, with the time. It can show problems only and copies as text. It is
  kept until the app is closed, up to 2,000 entries, with 500 problems and 500 files per job.
- Export of the selected titles, the titles shown or a whole library as a web page, CSV or JSON.
- Renaming by templates with preview, history and undo.
- Backup of library, settings, looks and saved views in one file, and the way back (Settings, System). API keys and
  passwords are not in it. The database is also copied before an update changes it. If the library is damaged, the app
  offers a restore when it starts.
- Offline mode: a copy of the library with small images in a folder of your choice, which follows the library by itself
  (Settings, System). "Open offline library…" shows it in a second window that can only be read. The app also takes images
  from it, which is quicker than reading them from a network drive and works while a drive is away.
- `MediaManager scan`, `match` and `rename` work without a window. They only list changes unless `--write` is given, and
  unwanted files stay unless `--trash` is given.
- Your own commands for selected titles, and if wanted after matching or renaming (Settings, Commands). Each one has to be
  allowed first, also after a restore. Scripts find title, year and paths in environment variables such as `MM_TITLE`.
- Portable: a folder `MediaManager-Data` next to the app holds all data. The app asks before it uses one on a computer for
  the first time.
- Only one MediaManager at a time works with the same data; a second one says so.
- Named rename profiles: sets of name rules that a library can choose instead of the default (Settings, Renaming).
- Unwanted files, a list of names like `*.txt` that is empty at first: renaming a title moves them from its folder to the
  Trash and removes the folders that are empty then. The preview lists each file, and the app asks in any case. An undo
  gives the names back, but not the files, and says which ones are in the Trash.
- If wanted, an NFO file for each episode of a video with several, as Kodi 22 reads them (untested; Settings, Media
  servers).
- Sets show the movies of their TMDB collection that are in no library, and those not released yet. Matching movies gets
  the lists; "Look for missing movies" on the sets page gets them for all sets.
- Folder view: one more layout of a library, with the folders as the last scan found them, one level at a time. It works
  while the drive is away and in an offline library. Search and filters count for the open folder and what is below it.
- Posters, spines and table with search and filters, such as resolution (also for series); five themes, light and dark;
  German and English; command palette.
- Libraries are scanned by themselves when their folders change (on network drives only for changes from this Mac), and if
  wanted every hour, every 6 hours or once a day (Settings, System).
- "Scan folder again" in the menu of titles and of folders reads only these folders, and says when nothing has changed. A
  button beside the layouts scans the whole library, like ⌘R.
- Jellyfin, Emby, Plex and Kodi (untested) look at the changed folders after files have changed, also when they see them
  under another path (Settings, Connections).
- Trakt: sync of watched state, ratings and collection with your own Trakt app, in the direction you choose. It asks
  first and never removes anything. The watched state of Kodi (untested) can be taken over too.
- Before files in the media folders change, a question shows them all, with the changes in NFO files line by line. "Save in
  the app only" leaves the files alone. Settings, System switches the question off; the Trash always asks.
- "Duplicate Movies" (menu Go) shows movies that are there more than once, in all libraries, with what helps to decide.
- Episode order per series: as aired, as on DVD, counted through, or one that TMDB or TheTVDB offers. A list shows first
  which file becomes which episode; new files and later matches use the order.
- Files of a series can be given other episode numbers, several files at once and with several episodes in one file.
- Versions of a movie can be named, split off as an own movie, and merged. Files keep their names until you rename them.
- The columns of the table can be chosen, moved and resized, for movies and series on their own.
- Trailers for movies and series: pick one, or get the missing ones for many titles, and if wanted after each match (off
  at first). They are loaded with `yt-dlp`, which you install yourself; the activity shows the progress.
- Subtitles from OpenSubtitles.com with your own key and account: pick one for a video, or get those that are missing in
  your languages for many titles. The app shows how many downloads are left today. Portuguese and Chinese can be chosen
  with their region, which is also in the file name (`Heat.pt-BR.srt`).
- A list of the videos that the scan could not give to a title, and a log file (Settings, System).

### Fixed
- On a NAS, NFO files and images can be replaced and titles removed: the old files go to the recycle bin of the NAS,
  because such a drive has no Trash. If it has no recycle bin either, the files stay, or you
  allow the app to delete them for good (Settings, System).
- Long messages wrap instead of being cut off.
- An interrupted rename stays open while its drive is not connected, also when the folder of the drive is still there.
  A file that you deleted meanwhile no longer keeps it open: the history names it as missing.
- The NFO files that Kodi exports for each episode of a video with several are all read, not only the first one.
- An interrupted rename that swapped names: "Keep" and undo no longer mix up files when the last notes of the history were
  lost or the drive is offline. When the app cannot tell what had happened, it says so and leaves the files alone.
- On volumes that tell upper and lower case apart, a merged movie stays in its folder beside one in another case.
