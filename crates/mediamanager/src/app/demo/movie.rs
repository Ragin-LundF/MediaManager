//! The details of the invented movies, and their sets.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::App;
use mm_app::Duplicates;
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId, MovieId, MovieSetId, RootId, Timestamp};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Rating, UserState};
use mm_domain::movies::{ListedMovie, Movie, MovieLayout, MovieMetadata, MovieSet, SetMovie, SetReference};
use mm_domain::release::{Edition, Resolution};
use mm_domain::rows::ImageRef;
use mm_domain::streams::{AudioStream, MediaInfo, SubtitleStream, VideoStream};
use time::Date;
use time::macros::date;

use super::art::Random;
use super::{DOCUMENTARIES, DOCUMENTARY_COUNT, MOVIE_COUNT, MOVIES, titles};
use crate::app::i18n;
use crate::app::library_data::LibraryData;
use crate::app::title::{Gap, Title, TitleRow};

/// Added to the id of a movie; its poster has the id of the movie itself.
const BACKDROPS: i64 = 10_000_000;
/// Places among the movies.
const SETS: [(&str, &[usize]); 6] = [
    ("Kestrel", &[5, 44]),
    ("Harbour Stories", &[11, 17, 35, 31]),
    ("The Night Shift", &[25, 39, 15]),
    ("Tin Moon", &[21]),
    ("Northern Winters", &[1, 23, 50, 12, 48, 36]),
    ("To Sort", &[]),
];

/// Movies of the sets that are not in the library, with the day of their release.
const NOT_OWNED: [(i64, &str, Option<Date>); 6] = [
    (1, "Kestrel Falling", Some(date!(2019 - 09 - 12))),
    (1, "Kestrel Ascendant", None),
    (3, "The Night Porter's Shift", Some(date!(2008 - 02 - 21))),
    (4, "Tin Sun", Some(date!(2015 - 04 - 02))),
    (4, "Tin Stars", Some(date!(2021 - 11 - 18))),
    (4, "Tin Dawn", Some(date!(2099 - 03 - 05))),
];

pub(super) const PLOTS: [[&str; 2]; 2] = [
    [
        "When the last sea chart of the northern salt flats goes missing, a retired surveyor has nine days to redraw a \
         coastline nobody else remembers. Every line she puts on paper changes who owns the land beneath it.",
        "Als die letzte Seekarte der nördlichen Salzebenen verschwindet, hat eine pensionierte Vermesserin neun Tage, \
         um eine Küste neu zu zeichnen, an die sich sonst niemand erinnert. Jede Linie auf dem Papier entscheidet, wem \
         das Land darunter gehört.",
    ],
    ["Every coastline is a claim.", "Jede Küste ist eine Behauptung."],
];

/// The movie whose backdrop this is.
pub fn backdrop_owner(image: ImageRef) -> Option<ImageRef> {
    let id = image.file_id.0 - BACKDROPS;
    (id > 0 && id < BACKDROPS).then_some(ImageRef { file_id: MediaFileId(id), modified: image.modified })
}

/// The id of the backdrop of this title.
pub fn backdrop_of(title: i64) -> i64 {
    BACKDROPS + title
}

pub fn sets() -> Vec<MovieSet> {
    let sets = SETS.iter().zip(1..).map(|((name, movies), id)| MovieSet {
        id: MovieSetId(id),
        name: (*name).to_owned(),
        sort_name: None,
        plot: None,
        ids: Vec::new(),
        locked: LockedFields::default(),
        movies: movies.iter().map(|index| MovieId(titles::item_id(MOVIES, *index))).collect(),
        files: Vec::new(),
    });
    sets.collect()
}

pub fn set_lists() -> HashMap<MovieSetId, Vec<ListedMovie>> {
    let mut lists: HashMap<MovieSetId, Vec<ListedMovie>> = HashMap::new();
    for ((set, title, release_date), number) in NOT_OWNED.into_iter().zip(200_000..) {
        let id = ExternalId { provider: Provider::Tmdb, value: number.to_string() };
        let movie = SetMovie { id, title: title.to_owned(), release_date };
        lists.entry(MovieSetId(set)).or_default().push(ListedMovie { movie, owners: Vec::new() });
    }
    lists
}

pub fn movie(id: MovieId, cx: &App) -> Option<Movie> {
    let (library, title) = LibraryData::global(cx).find(ItemRef::Movie(id))?;
    Some(details(id, library, title))
}

/// Two movies with a copy in another library, one with two more in its own, and titles with two versions.
pub fn duplicates(cx: &App) -> Duplicates {
    let movies = || (0..MOVIE_COUNT).filter_map(|index| movie(MovieId(titles::item_id(MOVIES, index)), cx));
    let versions = movies().filter_map(|movie| {
        let year = movie.metadata.year.map_or_default(|year| format!(" ({year})"));
        let item = ItemRef::Movie(movie.id);
        super::with_versions(item, item, movie.library_id, format!("{}{year}", movie.metadata.title), movie.files)
    });
    let versions = versions.take(3).collect();
    Duplicates { movies: copies(cx), versions, episodes: super::tv::versions(cx) }
}

fn copies(cx: &App) -> Vec<Vec<Movie>> {
    let copies: [(usize, &[(LibraryId, usize)]); 3] =
        [(2, &[(DOCUMENTARIES, 4)]), (7, &[(MOVIES, 60), (MOVIES, 75), (DOCUMENTARIES, 9)]), (30, &[(MOVIES, 81)])];
    let load = |library, index| movie(MovieId(titles::item_id(library, index)), cx);
    let group = |(index, others): (usize, &[(LibraryId, usize)])| {
        let first = load(MOVIES, index)?;
        let same = others.iter().filter_map(|(library, index)| {
            let mut copy = load(*library, *index)?;
            copy.metadata.clone_from(&first.metadata);
            Some(copy)
        });
        Some(std::iter::once(first.clone()).chain(same).collect())
    };
    copies.into_iter().filter_map(group).collect()
}

fn details(id: MovieId, library: LibraryId, title: &Title) -> Movie {
    let index = usize::try_from(id.0 - titles::item_id(library, 0)).unwrap_or_default();
    let count = if library == DOCUMENTARIES { DOCUMENTARY_COUNT } else { MOVIE_COUNT };
    let mut random = Random::new(u32::try_from(id.0).unwrap_or_default());
    let known = !title.has(Gap::Match);
    let set = sets().into_iter().find(|set| set.movies.contains(&id));
    let person = |name, role, character: Option<&str>| Person {
        name,
        role,
        character: character.map(str::to_owned),
        image_url: None,
        ids: Vec::new(),
    };
    let mut cast = Vec::new();
    for character in ["Ines", "The surveyor", "Captain Roth", "Milo", "The clerk", "Aunt Tilda", "A pilot"] {
        cast.push(person(titles::person(&mut random), PersonRole::Actor, Some(character)));
    }
    let crew = vec![
        person(titles::director(index, count), PersonRole::Director, None),
        person(titles::person(&mut random), PersonRole::Writer, None),
    ];
    let text = |texts: [&str; 2]| texts[usize::from(i18n::is_german())].to_owned();
    let external = |provider, value| ExternalId { provider, value };
    let metadata = if known {
        MovieMetadata {
            title: title.name().to_owned(),
            original_title: Some(title.name().to_owned()),
            tagline: Some(text(PLOTS[1])),
            plot: Some(text(PLOTS[0])),
            year: title.year(),
            runtime_minutes: title.runtime_minutes(),
            certification: Some(Certification { country: Some("DE".to_owned()), value: "FSK 12".to_owned() }),
            genres: title.genres().to_vec(),
            tags: title.tags().to_vec(),
            studios: vec!["Slack Tide Pictures".to_owned()],
            countries: vec!["DE".to_owned(), "DK".to_owned()],
            spoken_languages: vec!["de".to_owned(), "en".to_owned()],
            ratings: vec![
                Rating { provider: Provider::Tmdb, value: title.rating().unwrap_or(7.), max: 10., votes: 1_284 },
                Rating { provider: Provider::RottenTomatoes, value: 81., max: 100., votes: 64 },
            ],
            ids: vec![
                external(Provider::Tmdb, (100_000 + index).to_string()),
                external(Provider::Imdb, format!("tt{}", 7_000_000 + index)),
            ],
            cast,
            crew,
            set: set.as_ref().map(|set| SetReference { name: set.name.clone(), ..Default::default() }),
            ..Default::default()
        }
    } else {
        MovieMetadata { title: title.name().to_owned(), ..Default::default() }
    };
    let folder = PathBuf::from(match title.year() {
        Some(year) => format!("{} ({year})", title.name()),
        None => title.name().to_owned(),
    });
    let watched = title.is_watched();
    Movie {
        id,
        library_id: library,
        root_id: RootId(library.0),
        layout: MovieLayout::OwnFolder,
        locked: LockedFields { all: false, fields: [LockableField::Title, LockableField::Genres].into() },
        user: UserState { watched, play_count: u32::from(watched), ..Default::default() },
        edition: (index % 7 == 5).then_some(Edition::DirectorsCut),
        source: match &title.row {
            TitleRow::Movie(row) => row.source,
            _ => None,
        },
        set_id: set.map(|set| set.id),
        added: title.added(),
        original_filename: None,
        files: files(id, library, title, &folder),
        metadata,
        folder,
    }
}

fn files(id: MovieId, library: LibraryId, title: &Title, folder: &std::path::Path) -> Vec<MediaFile> {
    let file = |offset: i64, name: String, role, size| MediaFile {
        id: MediaFileId(id.0 + offset),
        root_id: RootId(library.0),
        path: folder.join(name),
        role,
        size,
        modified: Timestamp(0),
        part: None,
        version: None,
        missing: false,
        info: None,
    };
    let name = &title.file_name;
    let stem = name.trim_end_matches(".mkv");
    let video = |offset, name, size, resolution| MediaFile {
        info: Some(info(title, resolution)),
        ..file(offset * BACKDROPS, name, FileRole::Video, size)
    };
    let german = SubtitleTags { language: Some("de".to_owned()), ..Default::default() };
    let resolution = title.resolution().unwrap_or(Resolution::P1080);
    let mut files = vec![
        video(2, name.to_string(), title.size().unwrap_or_default(), resolution),
        file(3 * BACKDROPS, format!("{stem}.de.srt"), FileRole::Subtitle(german), 94_000),
    ];
    // Every ninth movie is there twice.
    if id.0 % 9 == 0 {
        files.push(video(4, format!("{stem}.720p.mkv"), 2_100_000_000, Resolution::P720));
    }
    if !title.has(Gap::Match) && !title.has(Gap::Nfo) {
        files.push(file(5 * BACKDROPS, format!("{stem}.nfo"), FileRole::Nfo, 6_100));
    }
    if title.poster().is_some() {
        files.push(file(0, "poster.jpg".to_owned(), FileRole::Artwork(ArtworkKind::Poster), 1_210_000));
        if !title.has(Gap::Backdrop) {
            files.push(file(BACKDROPS, "fanart.jpg".to_owned(), FileRole::Artwork(ArtworkKind::Fanart), 2_830_000));
        }
    }
    files
}

fn info(title: &Title, resolution: Resolution) -> MediaInfo {
    let TitleRow::Movie(row) = &title.row else { return MediaInfo::default() };
    let (width, height) = match resolution {
        Resolution::P2160 => (3840, 1600),
        Resolution::P1080 => (1920, 800),
        Resolution::P720 => (1280, 720),
        _ => (720, 576),
    };
    let audio = row.audio_languages.iter().enumerate().map(|(index, language)| AudioStream {
        codec: "dts".to_owned(),
        profile: Some(if index == 0 { "DTS-HD MA" } else { "DTS" }.to_owned()),
        channels: 6,
        bitrate: Some(1_509_000),
        language: Some(language.clone()),
        title: None,
        default: index == 0,
    });
    let subtitles = ["en", "fr"].map(|language| SubtitleStream {
        codec: "subrip".to_owned(),
        language: Some(language.to_owned()),
        title: None,
        default: false,
        forced: false,
    });
    MediaInfo {
        container: "mkv".to_owned(),
        duration_secs: row.runtime_minutes.map(|minutes| minutes * 60),
        video: Some(VideoStream {
            codec: row.video_codec.clone().unwrap_or_default(),
            width,
            height,
            aspect_ratio: None,
            frame_rate: Some(23.976),
            bit_depth: Some(10),
            bitrate: Some(18_400_000),
            hdr: if resolution == Resolution::P2160 { row.hdr.clone() } else { Vec::new() },
        }),
        audio: audio.collect(),
        subtitles: subtitles.into(),
    }
}
