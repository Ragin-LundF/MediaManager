//! An invented library with music. It is only there when a link asks for it.

use std::path::PathBuf;

use gpui_kit::App;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, MediaFileId, RootId, Timestamp, TrackId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::locks::LockedFields;
use mm_domain::music::{
    Album, AlbumMetadata, Artist, ArtistMetadata, AudioFormat, TagProblem, Track, TrackTags, VARIOUS_ARTISTS,
};
use mm_domain::rows::{AlbumRow, ArtistRow, AttentionFlag, Home, ImageRef};

use super::art::{FONTS, PALETTES, PosterArt, Random, SCENE_COUNT};
use super::{MUSIC, titles};
use crate::app::i18n;
use crate::app::library_data::LibraryData;
use crate::app::title::{Title, TitleRow};

const ALBUM_COUNT: usize = 2500;
const ARTIST_COUNT: usize = 312;
/// Added to the place of an artist; albums come before.
const ARTISTS: usize = 50_000;
const NEWEST: i64 = 1_798_416_000;

/// Albums that show something special.
const NO_DISCS: usize = 1;
const COMPILATION: usize = 2;
const UNREADABLE: usize = 4;
const LONG_NAME: usize = 6;

const TEXTS: [&str; 2] = [
    "Recorded in nine nights in a disused ferry terminal, the album follows a brass section that has lost its \
     conductor. The first half hurries, the second half listens. Between the songs one hears the tide, the generator \
     and once, quite clearly, the caretaker. The band never played it in full again, but the tapes were kept, and this \
     edition restores the order in which they were made.",
    "In neun Nächten in einem stillgelegten Fährterminal aufgenommen, folgt das Album einer Blechbläsergruppe, die \
     ihren Dirigenten verloren hat. Die erste Hälfte eilt, die zweite hört zu. Zwischen den Stücken hört man die Flut, \
     den Generator und einmal ganz deutlich den Hausmeister. Vollständig hat die Band es nie wieder gespielt, doch die \
     Bänder wurden aufgehoben, und diese Ausgabe stellt die Reihenfolge der Aufnahmen wieder her.",
];

pub struct Music {
    pub albums: Vec<Title>,
    pub artists: Vec<Title>,
    /// With the id of the picture.
    pub art: Vec<(i64, PosterArt)>,
}

/// `0` stands for the compilations.
pub fn artist_id(index: usize) -> i64 {
    titles::item_id(MUSIC, ARTISTS + index)
}

pub fn library(german: bool) -> Library {
    Library {
        id: MUSIC,
        name: if german { "Musik" } else { "Music" }.to_owned(),
        kind: LibraryKind::Music,
        color: "violet".to_owned(),
        icon: "disc-3".to_owned(),
        roots: vec![LibraryRoot { id: RootId(MUSIC.0), path: PathBuf::from("/Volumes/Archive/Music") }],
        metadata_language: "de".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    }
}

pub fn unassigned() -> Vec<PathBuf> {
    let names = ["Rehearsal 12.mp3", "Answering machine.m4a"];
    names.into_iter().map(|name| PathBuf::from("/Volumes/Archive/Music/Loose").join(name)).collect()
}

pub fn music() -> Music {
    let mut random = Random::new(77);
    let names: Vec<String> = (1..ARTIST_COUNT)
        .map(|index| match index % 3 {
            0 => titles::person(&mut random),
            _ => format!("The {}s", titles::noun(&mut random)),
        })
        .collect();
    // Two artists of the same name are one.
    let mut names: Vec<String> = names.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    names.insert(0, VARIOUS_ARTISTS.to_owned());

    let mut art = Vec::new();
    let mut albums = Vec::with_capacity(ALBUM_COUNT);
    for (index, title) in titles::names(ALBUM_COUNT, &[]).into_iter().enumerate() {
        // A few artists have many albums.
        let artist = match index {
            COMPILATION => 0,
            _ if index % 24 == 5 => 0,
            _ => {
                let most = 1 + random.below(names.len() - 1);
                1 + random.below(most)
            }
        };
        let row = album_row(index, title, artist, &names[artist], &mut random);
        // Those without a cover are offered some.
        art.push((row.id.0, picture(index, &row.title, &names[artist])));
        albums.push(row);
    }

    let mut artists = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let id = ArtistId(artist_id(index));
        let own: Vec<&AlbumRow> = albums.iter().filter(|album| album.artist_id == id).collect();
        let Some(first) = own.first() else { continue };
        let is_various = index == 0;
        let has_folder = !is_various && index % 5 != 4;
        let has_picture = !is_various && index % 7 != 3;
        let mut attention = Vec::new();
        attention.extend((index % 41 == 5).then_some(AttentionFlag::Unidentified));
        attention.extend((has_folder && !has_picture).then_some(AttentionFlag::MissingPoster));
        attention.extend((has_folder && index % 29 == 6).then_some(AttentionFlag::MissingNfo));
        art.push((id.0, picture(ARTISTS + index, name, "")));
        artists.push(ArtistRow {
            id,
            library_id: MUSIC,
            name: name.clone(),
            sort_name: name.strip_prefix("The ").map(|name| format!("{name}, The")),
            picture: has_picture.then_some(ImageRef { file_id: MediaFileId(id.0), modified: Timestamp(0) }),
            genres: first.genres.clone(),
            album_count: count(own.len()),
            track_count: own.iter().map(|album| album.track_count).sum(),
            size: own.iter().map(|album| album.size).sum(),
            has_folder,
            name_differs: has_folder && index % 13 == 7,
            added: own.iter().map(|album| album.added).max().unwrap_or(first.added),
            attention,
        });
    }
    let title = |row| Title::from_row(row, None);
    Music {
        albums: albums.into_iter().map(|row| title(TitleRow::Album(row))).collect(),
        artists: artists.into_iter().map(|row| title(TitleRow::Artist(row))).collect(),
        art,
    }
}

fn album_row(index: usize, title: String, artist: usize, artist_name: &str, random: &mut Random) -> AlbumRow {
    const GENRES: [&str; 7] = ["Folk", "Jazz", "Brass Band", "Electronic", "Death Metal", "Chamber Music", "Dub"];
    let title = if index == LONG_NAME {
        "Songs for a Lighthouse Keeper Who Has Never Seen the Sea, Volume Two".to_owned()
    } else {
        title
    };
    let id = AlbumId(titles::item_id(MUSIC, index));
    let mut tag_problems = Vec::new();
    match index {
        NO_DISCS => tag_problems.push(TagProblem::DiscUnknown),
        COMPILATION => tag_problems.push(TagProblem::AlbumArtist),
        UNREADABLE => tag_problems.push(TagProblem::Unreadable),
        _ if index % 57 == 9 => tag_problems.extend([TagProblem::AlbumName, TagProblem::TrackNumber]),
        _ if index % 61 == 10 => tag_problems.push(TagProblem::DiscNotInTags),
        _ => {}
    }
    let is_unknown = index % 40 == 7;
    let has_cover = !is_unknown && index % 31 != 3 && index != LONG_NAME;
    let attention = [
        (is_unknown, AttentionFlag::Unidentified),
        (!has_cover, AttentionFlag::MissingPoster),
        (index % 83 == 8, AttentionFlag::MissingNfo),
        (!tag_problems.is_empty(), AttentionFlag::IncompleteTags),
    ];
    let disc_count = if index < 3 || index % 61 == 10 { 3 } else { 1 + u32::from(index % 9 == 0) };
    let track_count = disc_count * 12;
    let year = 1961 + u16::try_from(random.below(65)).unwrap_or_default();
    let genre = random.below(GENRES.len());
    let name_differs = index % 7 == 4;
    let folder = match artist {
        0 => title.clone(),
        _ if name_differs => format!("{artist_name}/[{year}] {title}"),
        _ => format!("{artist_name}/{title} ({year})"),
    };
    AlbumRow {
        id,
        library_id: MUSIC,
        artist_id: ArtistId(artist_id(artist)),
        artist: artist_name.to_owned(),
        title,
        sort_title: None,
        year: (index % 97 != 11).then_some(year),
        cover: has_cover.then_some(ImageRef { file_id: MediaFileId(id.0), modified: Timestamp(0) }),
        genres: vec![GENRES[genre].to_owned()],
        labels: vec![["Low Tide Records", "Kiosk", "Meridian Sound"][index % 3].to_owned()],
        rating: None,
        formats: match index % 11 {
            10 => vec!["FLAC".to_owned(), "MP3".to_owned()],
            0..4 => vec!["MP3".to_owned()],
            _ => vec!["FLAC".to_owned()],
        },
        lossless: index % 11 >= 4 && index % 11 != 10,
        disc_count,
        track_count,
        duration_seconds: (0..track_count as usize).map(seconds).sum(),
        size: u64::from(track_count) * 27_300_000,
        home: Home { root: RootId(MUSIC.0), folder: folder.into(), is_shared: false },
        name_differs,
        added: Timestamp(NEWEST - i64::try_from(index).unwrap_or_default() * 7200),
        gone: false,
        tag_problems,
        attention: attention.into_iter().filter(|(is_so, _)| *is_so).map(|(_, flag)| flag).collect(),
    }
}

/// What the album page shows, made up from its line in the list.
pub fn album(id: AlbumId, cx: &App) -> Option<(Album, Vec<Track>)> {
    let (_, title) = LibraryData::global(cx).find(ItemRef::Album(id))?;
    let TitleRow::Album(row) = &title.row else { return None };
    let index = usize::try_from(id.0 - titles::item_id(MUSIC, 0)).ok()?;
    let is_known = !row.attention.contains(&AttentionFlag::Unidentified);
    let album = Album {
        id,
        library_id: MUSIC,
        artist_id: row.artist_id,
        root_id: row.home.root,
        folder: row.home.folder.clone(),
        metadata: AlbumMetadata {
            title: row.title.clone(),
            year: row.year,
            genres: row.genres.clone(),
            labels: row.labels.clone(),
            review: is_known.then(|| TEXTS[usize::from(i18n::is_german())].to_owned()),
            ..AlbumMetadata::default()
        },
        locked: LockedFields::default(),
        tag_problems: row.tag_problems.clone(),
        added: row.added,
        files: Vec::new(),
    };
    let mut random = Random::new(u32::try_from(index).unwrap_or_default());
    let names = titles::names(row.track_count as usize + index % 50, &[]);
    let is_unknown = |problem| row.tag_problems.contains(&problem);
    let tracks = names.into_iter().take(row.track_count as usize).enumerate().map(|(place, name)| {
        let (disc, number) = (count(place / 12) + 1, count(place % 12) + 1);
        let format = &row.formats[place % row.formats.len()];
        let is_broken = is_unknown(TagProblem::Unreadable) && place == 3;
        let file = format!("{number:02} {name}.{}", format.to_lowercase());
        let folder = if row.disc_count > 1 {
            row.home.folder.join(format!("Part {}", ["A", "B", "C"][place / 12]))
        } else {
            row.home.folder.clone()
        };
        let artist = if row.artist == VARIOUS_ARTISTS { titles::person(&mut random) } else { row.artist.clone() };
        Track {
            id: TrackId(id.0 * 100 + i64::from(count(place))),
            album_id: Some(id),
            root_id: row.home.root,
            disc: (row.disc_count > 1 && !is_unknown(TagProblem::DiscUnknown)).then_some(disc),
            number: (!is_unknown(TagProblem::TrackNumber)).then_some(number),
            title: name,
            tags: TrackTags { artist: Some(artist), ..TrackTags::default() },
            audio: (!is_broken).then(|| AudioFormat {
                name: format.clone(),
                lossless: format == "FLAC",
                duration_seconds: seconds(place),
                bitrate: Some(if format == "FLAC" { 914 } else { 320 }),
                sample_rate: Some(44_100),
                bit_depth: (format == "FLAC").then_some(16),
                channels: Some(2),
            }),
            files: vec![MediaFile {
                id: MediaFileId(id.0 * 100 + i64::from(count(place))),
                root_id: row.home.root,
                path: folder.join(file),
                role: FileRole::Audio,
                size: 27_300_000,
                modified: Timestamp(0),
                part: None,
                version: None,
                missing: false,
                info: None,
            }],
        }
    });
    let mut tracks: Vec<Track> = tracks.collect();
    tracks.sort_by_key(|track| (track.disc, track.number, track.files[0].path.clone()));
    Some((album, tracks))
}

pub fn artist(id: ArtistId, cx: &App) -> Option<Artist> {
    let (_, title) = LibraryData::global(cx).find(ItemRef::Artist(id))?;
    let TitleRow::Artist(row) = &title.row else { return None };
    let is_known = row.name != VARIOUS_ARTISTS && !row.attention.contains(&AttentionFlag::Unidentified);
    let of_known = |text: &str| is_known.then(|| text.to_owned());
    Some(Artist {
        id,
        library_id: MUSIC,
        home: row.has_folder.then(|| (RootId(MUSIC.0), PathBuf::from(&row.name))),
        metadata: ArtistMetadata {
            name: row.name.clone(),
            sort_name: row.sort_name.clone(),
            biography: of_known(TEXTS[usize::from(i18n::is_german())]),
            formed: of_known("1988"),
            disbanded: (id.0 % 3 == 0).then(|| of_known("2004")).flatten(),
            genres: row.genres.clone(),
            styles: if is_known { vec!["Harbour Brass".to_owned(), "Slow Dub".to_owned()] } else { Vec::new() },
            ids: Vec::new(),
        },
        locked: LockedFields::default(),
        added: row.added,
        files: Vec::new(),
    })
}

fn picture(index: usize, title: &str, artist: &str) -> PosterArt {
    let mut random = Random::new(count(index) * 31 + 5);
    PosterArt {
        seed: count(index),
        palette: random.below(PALETTES.len()),
        scene: random.below(SCENE_COUNT),
        font: random.below(FONTS.len()),
        title_on_top: false,
        title: title.to_owned(),
        director: artist.to_owned(),
    }
}

/// How long the track at this place is.
fn seconds(place: usize) -> u32 {
    131 + count(place * 37 % 214)
}

fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or_default()
}
