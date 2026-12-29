use std::collections::HashMap;
use std::hash::Hash;

use mm_domain::files::FileRole;
use mm_domain::ids::{LibraryId, MovieId, ShowId};
use mm_domain::languages::{is_covered, subtitle_languages};
use mm_domain::rows::MissingLanguages;
use rusqlite::Connection;
use serde::Deserialize;

use crate::files::VIDEO;
use crate::sql::json;
use crate::{Result, Store};

impl Store {
    /// The movies of a library, or of all, that lack a language of [`subtitle_languages`].
    pub fn movies_without_languages(&self, library: Option<LibraryId>) -> Result<HashMap<MovieId, MissingLanguages>> {
        let source = "movies t CROSS JOIN media_files f ON f.movie_id = t.id";
        self.read(|tx| missing(tx, source, "t.id", library, MovieId))
    }

    /// The same for shows: one episode with a video is enough.
    pub fn shows_without_languages(&self, library: Option<LibraryId>) -> Result<HashMap<ShowId, MissingLanguages>> {
        let source =
            "shows t CROSS JOIN episodes e ON e.show_id = t.id CROSS JOIN episode_files l ON l.episode_id = e.id
                      CROSS JOIN media_files f ON f.id = l.file_id";
        self.read(|tx| missing(tx, source, "e.id", library, ShowId))
    }
}

/// The part of [`mm_domain::streams::MediaInfo`] that matters here.
#[derive(Deserialize)]
struct Tracks {
    #[serde(default)]
    audio: Vec<Track>,
    #[serde(default)]
    subtitles: Vec<Track>,
}

#[derive(Deserialize)]
struct Track {
    language: Option<String>,
    #[serde(default)]
    forced: bool,
}

/// One bit for each of [`subtitle_languages`].
type Languages = u32;

/// What the files of a movie or an episode have.
#[derive(Default)]
struct Found {
    title: i64,
    has_video: bool,
    /// `ffprobe` has not read one of the videos, so nobody knows what is in it.
    is_unknown: bool,
    audio: Languages,
    subtitles: Languages,
}

/// `source` has the titles as `t` and their files as `f`; `item` is the id of the movie or episode.
fn missing<Id: Eq + Hash>(
    tx: &Connection,
    source: &str,
    item: &str,
    library: Option<LibraryId>,
    id: impl Fn(i64) -> Id,
) -> Result<HashMap<Id, MissingLanguages>> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT t.id AS title, {item} AS item, f.role, f.info FROM {source}
         WHERE NOT f.missing AND (f.role = ?1 OR f.role GLOB '{{\"subtitle\"*') AND (?2 IS NULL OR t.library_id = ?2)"
    ))?;
    let mut rows = statement.query(rusqlite::params![VIDEO, library.map(|id| id.0)])?;
    let known: Vec<&str> = subtitle_languages().collect();
    // Thousands of videos have the same few languages.
    let mut covered: HashMap<String, Languages> = HashMap::new();
    let mut add = |language: Option<String>, to: &mut Languages| {
        let Some(language) = language else { return };
        *to |= *covered.entry(language).or_insert_with_key(|found| {
            let bits = known.iter().enumerate().filter(|(_, wanted)| is_covered(wanted, found));
            bits.fold(0, |bits, (index, _)| bits | 1 << index)
        });
    };
    let mut items: HashMap<i64, Found> = HashMap::new();
    while let Some(row) = rows.next()? {
        let found = items.entry(row.get("item")?).or_default();
        found.title = row.get("title")?;
        if let FileRole::Subtitle(tags) = json(row, "role")? {
            add(tags.language.filter(|_| !tags.forced), &mut found.subtitles);
            continue;
        }
        found.has_video = true;
        let Some(tracks) = json::<Option<Tracks>>(row, "info")? else {
            found.is_unknown = true;
            continue;
        };
        tracks.audio.into_iter().for_each(|track| add(track.language, &mut found.audio));
        let subtitles = tracks.subtitles.into_iter().filter(|track| !track.forced);
        subtitles.for_each(|track| add(track.language, &mut found.subtitles));
    }
    let mut lacking: HashMap<i64, [Languages; 2]> = HashMap::new();
    for found in items.values().filter(|found| found.has_video && !found.is_unknown) {
        let title = lacking.entry(found.title).or_default();
        title[0] |= !found.audio;
        title[1] |= !found.subtitles;
    }
    let names = |lacks: Languages| {
        known.iter().enumerate().filter(|(index, _)| lacks & 1 << index != 0).map(|(_, code)| *code).collect()
    };
    Ok(lacking
        .into_iter()
        .map(|(title, [audio, subtitles])| {
            (id(title), MissingLanguages { audio: names(audio), subtitles: names(subtitles) })
        })
        .collect())
}
