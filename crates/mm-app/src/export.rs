//! Facts for a list of titles that the user takes out of the app, and the file for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, LibraryId, MovieId, RootId, ShowId, Timestamp};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::release::{Edition, MediaSource, Resolution};
use mm_domain::rows::{MovieRow, ShowRow};
use mm_domain::streams::HdrFormat;
use mm_domain::tv::ShowStatus;
use mm_files::{Existing, FileError, LibraryRoot};
use mm_store::Store;
use serde::Serialize;
use time::OffsetDateTime;

use crate::items::{Scope, videos};
use crate::{App, FileChangeKind, Reply, Result};

/// One movie or show of a list. The names are those of the fields in an exported file, so they must stay.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ListedTitle {
    /// "movie" or "show"
    pub kind: &'static str,
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub year: Option<u16>,
    pub edition: Option<Edition>,
    pub set: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub certification: Option<String>,
    /// 0 to 10.
    pub rating: Option<f32>,
    pub my_rating: Option<f32>,
    pub runtime_minutes: Option<u32>,
    pub plot: Option<String>,
    /// Of a show: whether all of its episodes were.
    pub watched: bool,
    pub status: Option<ShowStatus>,
    pub seasons: Option<u32>,
    /// With a video.
    pub episodes: Option<u32>,
    pub episodes_watched: Option<u32>,
    pub episodes_missing: Option<u32>,
    pub resolution: Option<Resolution>,
    pub hdr: Vec<HdrFormat>,
    pub video_codec: Option<String>,
    pub audio_languages: Vec<String>,
    pub source: Option<MediaSource>,
    /// Of all videos.
    pub size_bytes: Option<u64>,
    /// The day, as 2026-12-28.
    pub added: String,
    pub imdb: Option<String>,
    pub tmdb: Option<String>,
    pub tvdb: Option<String>,
    /// Of the first video, or of the folder of a show.
    pub path: Option<PathBuf>,
}

impl App {
    /// These movies and shows of a library, in this order. Those that are gone are left out.
    pub fn listed_titles(&self, library: LibraryId, items: Vec<ItemRef>) -> Reply<Vec<ListedTitle>> {
        self.run(move |core| {
            let roots = Scope::load(&core.store, library)?.library.roots;
            let roots: HashMap<RootId, PathBuf> = roots.into_iter().map(|root| (root.id, root.path)).collect();
            let mut movies: HashMap<MovieId, MovieRow> = HashMap::new();
            let mut shows: HashMap<ShowId, ShowRow> = HashMap::new();
            if items.iter().any(|item| matches!(item, ItemRef::Movie(_))) {
                movies = core.store.movie_rows(Some(library))?.into_iter().map(|row| (row.id, row)).collect();
            }
            if items.iter().any(|item| matches!(item, ItemRef::Show(_))) {
                shows = core.store.show_rows(Some(library))?.into_iter().map(|row| (row.id, row)).collect();
            }
            let mut titles = Vec::with_capacity(items.len());
            for item in items {
                let title = match item {
                    ItemRef::Movie(id) => movies.remove(&id).map(|row| movie(&core.store, row, &roots)).transpose()?,
                    ItemRef::Show(id) => shows.remove(&id).map(|row| show(&core.store, row, &roots)).transpose()?,
                    _ => None,
                };
                titles.extend(title.flatten());
            }
            Ok(titles)
        })
    }

    /// Writes a list to the place the user chose, in one step. A file that is there already is replaced: the save dialog
    /// of the system has asked. No [`crate::Files`] here, as this is no file of a title.
    pub fn write_list(&self, target: PathBuf, content: Vec<u8>) -> Reply<()> {
        self.run(move |core| {
            let (folder, name) = target.parent().zip(target.file_name()).ok_or(FileError::NotFound)?;
            let kind = FileChangeKind::of_write(&target);
            LibraryRoot::open(folder)?.write(Path::new(name), &content, Existing::Replace)?;
            core.note_file(folder, Path::new(name), kind);
            Ok(())
        })
    }
}

fn movie(store: &Store, row: MovieRow, roots: &HashMap<RootId, PathBuf>) -> Result<Option<ListedTitle>> {
    let Some(movie) = store.movie(row.id)? else { return Ok(None) };
    let video = videos(&movie.files).next();
    let data = movie.metadata;
    Ok(Some(ListedTitle {
        kind: "movie",
        title: row.title,
        original_title: row.original_title,
        sort_title: row.sort_title,
        year: row.year,
        edition: row.edition,
        set: data.set.map(|set| set.name),
        genres: row.genres,
        tags: row.tags,
        studios: data.studios,
        countries: data.countries,
        certification: row.certification,
        rating: row.rating,
        my_rating: movie.user.rating,
        runtime_minutes: row.runtime_minutes,
        plot: data.plot,
        watched: row.watched,
        resolution: row.resolution,
        hdr: row.hdr,
        video_codec: row.video_codec,
        audio_languages: row.audio_languages,
        source: row.source,
        size_bytes: Some(row.size),
        added: day(row.added),
        imdb: id_of(&data.ids, &Provider::Imdb),
        tmdb: id_of(&data.ids, &Provider::Tmdb),
        tvdb: id_of(&data.ids, &Provider::Tvdb),
        path: video.and_then(|video| Some(roots.get(&video.root_id)?.join(&video.path))),
        ..ListedTitle::default()
    }))
}

fn show(store: &Store, row: ShowRow, roots: &HashMap<RootId, PathBuf>) -> Result<Option<ListedTitle>> {
    let Some(show) = store.show(row.id)? else { return Ok(None) };
    let data = show.metadata;
    Ok(Some(ListedTitle {
        kind: "show",
        title: row.title,
        original_title: row.original_title,
        sort_title: row.sort_title,
        year: row.year,
        genres: row.genres,
        tags: row.tags,
        studios: data.studios,
        countries: data.countries,
        certification: row.certification,
        rating: row.rating,
        my_rating: show.user_rating,
        runtime_minutes: data.runtime_minutes,
        plot: data.plot,
        watched: row.episode_count > 0 && row.watched_count >= row.episode_count,
        status: row.status,
        seasons: Some(row.season_count),
        episodes: Some(row.episode_count),
        episodes_watched: Some(row.watched_count),
        episodes_missing: Some(row.missing_count),
        added: day(row.added),
        imdb: id_of(&data.ids, &Provider::Imdb),
        tmdb: id_of(&data.ids, &Provider::Tmdb),
        tvdb: id_of(&data.ids, &Provider::Tvdb),
        path: roots.get(&show.root_id).map(|root| root.join(&show.folder)),
        ..ListedTitle::default()
    }))
}

fn id_of(ids: &[ExternalId], provider: &Provider) -> Option<String> {
    ids.iter().find(|id| id.provider == *provider).map(|id| id.value.clone())
}

fn day(time: Timestamp) -> String {
    OffsetDateTime::from_unix_timestamp(time.0).map_or_default(|time| time.date().to_string())
}
