//! `album.nfo` and `artist.nfo`. Media servers take the tracks from the tags in the audio files; the list of tracks in an
//! album NFO is only a copy that Jellyfin writes and never reads.

use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{AlbumMetadata, ArtistMetadata};

use crate::document;
use crate::error::NfoError;
use crate::fields::{common, ids, ratings, values};
use crate::links::Subject;
use crate::options::{ReadNfo, WriteOptions};
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AlbumNfo {
    pub metadata: AlbumMetadata,
    // These three are a copy of the tags that no server reads. Empty ones leave those of an old file alone.
    pub album_artists: Vec<String>,
    /// Of the tracks.
    pub artists: Vec<String>,
    pub tracks: Vec<TrackNfo>,
    /// The album is locked as a whole.
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackNfo {
    pub disc: Option<u32>,
    pub position: Option<u32>,
    pub title: String,
    pub duration_seconds: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtistNfo {
    pub metadata: ArtistMetadata,
    /// Title and year. As in an album, an empty list leaves those of an old file alone.
    pub albums: Vec<(String, Option<u16>)>,
    /// The artist is locked as a whole.
    pub locked: bool,
}

const ALBUM: &str = "album";
const ARTIST: &str = "artist";

const ALBUM_IDS: &[(&str, Provider)] = &[
    ("musicbrainzalbumid", Provider::MusicBrainzAlbum),
    ("musicbrainzreleasegroupid", Provider::MusicBrainzReleaseGroup),
    ("musicbrainzalbumartistid", Provider::MusicBrainzArtist),
    ("audiodbalbumid", Provider::AudioDbAlbum),
    ("audiodbartistid", Provider::AudioDbArtist),
];
const ARTIST_IDS: &[(&str, Provider)] =
    &[("musicbrainzartistid", Provider::MusicBrainzArtist), ("audiodbartistid", Provider::AudioDbArtist)];

const OWN_OF_ALBUM: &[&str] = &[
    "title",
    "sorttitle",
    "review",
    "year",
    "premiered",
    "releasedate",
    "ratings",
    "rating",
    "votes",
    "genre",
    "style",
    "studio",
    "artist",
    "albumartist",
    "track",
    "musicbrainzalbumid",
    "musicbrainzreleasegroupid",
    "musicbrainzalbumartistid",
    "audiodbalbumid",
    "audiodbartistid",
    "lockdata",
    "tmm_locked",
];

const OWN_OF_ARTIST: &[&str] = &[
    "title",
    "name",
    "sorttitle",
    "sortname",
    "biography",
    "formed",
    "disbanded",
    "genre",
    "style",
    "album",
    "musicbrainzartistid",
    "audiodbartistid",
    "lockdata",
    "tmm_locked",
];

/// # Errors
/// When the file is no album NFO or exceeds the limits.
pub fn read_album(bytes: &[u8]) -> Result<ReadNfo<AlbumNfo>, NfoError> {
    document::read_single(bytes, ALBUM, Subject::Music, |root| {
        let release_date = root.first_text(&["premiered", "releasedate"]);
        let year = root.child_text("year").and_then(|text| values::year(&text));
        let studios = common::read_list(root, "studio");
        AlbumNfo {
            metadata: AlbumMetadata {
                title: root.child_text("title").unwrap_or_default(),
                sort_title: root.child_text("sorttitle"),
                year: year.or_else(|| release_date.as_deref().and_then(values::year)),
                release_date: release_date.as_deref().and_then(values::date),
                genres: common::read_list(root, "genre"),
                styles: common::read_list(root, "style"),
                labels: if studios.is_empty() { common::read_list(root, "label") } else { studios },
                review: root.child_text("review"),
                ratings: ratings::read(root),
                ids: read_ids(root, ALBUM_IDS),
            },
            album_artists: root.child_texts("albumartist"),
            artists: root.child_texts("artist"),
            tracks: root.children_named("track").map(read_track).collect(),
            locked: common::read_locked(root),
        }
    })
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as an album NFO.
pub fn write_album(nfo: &AlbumNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    let copies = [
        ("artist", nfo.artists.is_empty()),
        ("albumartist", nfo.album_artists.is_empty()),
        ("track", nfo.tracks.is_empty()),
    ];
    document::write_single(ALBUM, Subject::Music, existing, &[&without(OWN_OF_ALBUM, &copies)], |root, existing| {
        let album = &nfo.metadata;
        root.push_text("title", &album.title);
        root.push_option("sorttitle", album.sort_title.as_deref());
        root.push_option("review", album.review.as_deref());
        root.push_value("year", album.year);
        let date = album.release_date.map(values::date_text);
        root.push_option("premiered", date.as_deref());
        root.push_option("releasedate", date.as_deref());
        ratings::write(root, &album.ratings);
        root.push_all("genre", &album.genres);
        root.push_all("style", &album.styles);
        root.push_all("studio", &album.labels);
        root.push_all("artist", &nfo.artists);
        root.push_all("albumartist", &nfo.album_artists);
        for (name, provider) in ALBUM_IDS {
            root.push_option(name, ids::find(&album.ids, provider));
        }
        for track in &nfo.tracks {
            root.push(track_element(track));
        }
        write_lock(root, nfo.locked, existing, options);
    })
}

/// # Errors
/// When the file is no artist NFO or exceeds the limits.
pub fn read_artist(bytes: &[u8]) -> Result<ReadNfo<ArtistNfo>, NfoError> {
    document::read_single(bytes, ARTIST, Subject::Music, |root| {
        let album = |album: &Element| {
            let year = album.child_text("year").and_then(|text| values::year(&text));
            Some((album.child_text("title")?, year))
        };
        ArtistNfo {
            metadata: ArtistMetadata {
                name: root.first_text(&["title", "name"]).unwrap_or_default(),
                sort_name: root.first_text(&["sorttitle", "sortname"]),
                biography: root.child_text("biography"),
                formed: root.child_text("formed"),
                disbanded: root.child_text("disbanded"),
                genres: common::read_list(root, "genre"),
                styles: common::read_list(root, "style"),
                ids: read_ids(root, ARTIST_IDS),
            },
            albums: root.children_named("album").filter_map(album).collect(),
            locked: common::read_locked(root),
        }
    })
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as an artist NFO.
pub fn write_artist(nfo: &ArtistNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    let own = without(OWN_OF_ARTIST, &[("album", nfo.albums.is_empty())]);
    document::write_single(ARTIST, Subject::Music, existing, &[&own], |root, existing| {
        let artist = &nfo.metadata;
        // Jellyfin and Emby read the title, Kodi the name.
        root.push_text("title", &artist.name);
        root.push_text("name", &artist.name);
        root.push_option("sorttitle", artist.sort_name.as_deref());
        root.push_option("biography", artist.biography.as_deref());
        root.push_option("formed", artist.formed.as_deref());
        root.push_option("disbanded", artist.disbanded.as_deref());
        root.push_all("genre", &artist.genres);
        root.push_all("style", &artist.styles);
        for (name, provider) in ARTIST_IDS {
            root.push_option(name, ids::find(&artist.ids, provider));
        }
        for (title, year) in &nfo.albums {
            let mut album = Element::new("album");
            album.push_text("title", title);
            album.push_value("year", *year);
            root.push(album);
        }
        write_lock(root, nfo.locked, existing, options);
    })
}

/// `kept`: names, and whether those of the old file stay.
fn without<'a>(own: &[&'a str], kept: &[(&str, bool)]) -> Vec<&'a str> {
    own.iter().copied().filter(|name| !kept.contains(&(name, true))).collect()
}

/// Jellyfin always says whether an item is locked, so an unlocked one says so too.
fn write_lock(root: &mut Element, locked: bool, existing: Option<&Element>, options: &WriteOptions) {
    if !locked && existing.is_some_and(|existing| existing.child_text("lockdata").is_some()) {
        root.push_text("lockdata", "false");
    }
    common::write_lock(root, locked, existing, options);
}

fn read_ids(root: &Element, names: &[(&str, Provider)]) -> Vec<ExternalId> {
    let mut found = Vec::new();
    for (name, provider) in names {
        ids::add(&mut found, provider.clone(), root.child_text(name).unwrap_or_default());
    }
    found
}

fn read_track(track: &Element) -> TrackNfo {
    let number = |name: &str| track.child_text(name).and_then(|text| values::positive(&text));
    TrackNfo {
        disc: number("disc"),
        position: number("position"),
        title: track.child_text("title").unwrap_or_default(),
        duration_seconds: track.child_text("duration").and_then(|text| seconds(&text)),
    }
}

fn track_element(track: &TrackNfo) -> Element {
    let mut element = Element::new("track");
    element.push_value("disc", track.disc);
    element.push_value("position", track.position);
    element.push_text("title", &track.title);
    let duration = track.duration_seconds.map(|seconds| format!("{:02}:{:02}", seconds / 60, seconds % 60));
    element.push_option("duration", duration.as_deref());
    element
}

/// `04:12` and `1:04:12`
fn seconds(text: &str) -> Option<u32> {
    text.trim().split(':').try_fold(0_u32, |sum, part| sum.checked_mul(60)?.checked_add(part.parse().ok()?))
}
