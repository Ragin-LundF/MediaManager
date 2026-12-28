# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## Unreleased

First version.

### Added
- Libraries for movies and series, each with its own folders, media servers and rename templates.
- Scan with NFO files, artwork, discs, movies in several files, versions and files with several episodes; technical data
  through `ffprobe`.
- NFO files and artwork for Plex, Emby, Jellyfin and Kodi (untested). Tags of other programs are kept.
- Metadata and artwork from TMDB (with your own key) and TVmaze; a queue for matches that are not certain.
- Editing of movies, sets, series, seasons and episodes, also of several titles at once, with locked fields.
- Renaming by templates with preview, history and undo.
- Sets show the movies of their TMDB collection that are in no library, and those not released yet. Matching movies gets
  the lists; "Look for missing movies" on the sets page gets them for all sets.
- Posters, spines and table with search and filters; five themes, light and dark; German and English; command palette.
- Libraries are scanned by themselves when their folders change (on network drives only for changes from this Mac), and if
  wanted every hour, every 6 hours or once a day (Settings, System).
- A list of the videos that the scan could not give to a title, and a log file (Settings, System).
