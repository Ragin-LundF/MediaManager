# Fixtures

- `tvmaze/`: real answers of the TVmaze API, recorded on 2026-12-28 with curl and shortened (cast, images,
  episodes). Data: TVmaze (https://www.tvmaze.com), CC BY-SA 4.0.
- `fanart/`, `omdb/`, `tvdb/`: written by hand after the official client of fanart.tv (`@fanart-tv/api`; `artist.json` from memory, its page could not be read), the OMDb website
  (https://www.omdbapi.com) and the API description of TheTVDB (https://github.com/thetvdb/v4-api), as there were no keys
  to record answers. The values are invented for the tests.
- `discogs/`: written by hand from memory, as its documentation could not be read and there was no token. All values are
  invented.
- `tmdb/`: written by hand after the examples in the TMDB documentation (https://developer.themoviedb.org), as there
  was no key to record answers. Shapes follow the documentation; many values are invented for the tests.
- `musicbrainz/`, `theaudiodb/`: real answers, recorded on 2026-12-29 with curl and shortened. The core data of
  MusicBrainz (https://musicbrainz.org) is in the public domain (CC0). Texts of TheAudioDB (https://www.theaudiodb.com)
  are cut after a few words.
