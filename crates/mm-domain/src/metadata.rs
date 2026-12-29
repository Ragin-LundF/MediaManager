//! Building blocks of metadata shared by movies and TV.

use serde::{Deserialize, Serialize};

use crate::ids::Timestamp;
use crate::text_enum::text_enum;

text_enum! {
    /// Where an id, a rating or an image comes from. The text is the one NFO files use for `uniqueid`.
    Provider {
        Imdb = "imdb",
        Tmdb = "tmdb",
        Tvdb = "tvdb",
        Tvmaze = "tvmaze",
        Trakt = "trakt",
        Wikidata = "wikidata",
        FanartTv = "fanarttv",
        // Knows the ratings of others.
        Omdb = "omdb",
        Metacritic = "metacritic",
        RottenTomatoes = "rottentomatoes",
        MusicBrainz = "musicbrainz",
        TheAudioDb = "theaudiodb",
        Discogs = "discogs",
        // Artists and albums have ids of their own there, and an album two of them.
        MusicBrainzAlbum = "musicbrainzalbum",
        MusicBrainzReleaseGroup = "musicbrainzreleasegroup",
        MusicBrainzArtist = "musicbrainzartist",
        AudioDbAlbum = "audiodbalbum",
        AudioDbArtist = "audiodbartist",
        // A master stands for all releases of an album.
        DiscogsMaster = "discogsmaster",
        DiscogsRelease = "discogsrelease",
        DiscogsArtist = "discogsartist",
    }
}

impl Provider {
    /// Its ids are those of artists, also when an album has them.
    #[must_use]
    pub fn is_artist(&self) -> bool {
        matches!(self, Self::MusicBrainzArtist | Self::AudioDbArtist | Self::DiscogsArtist)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExternalId {
    pub provider: Provider,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rating {
    pub provider: Provider,
    pub value: f32,
    /// Top of the scale: 10 or 100 for most providers.
    pub max: f32,
    pub votes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonRole {
    Actor,
    GuestStar,
    Director,
    Writer,
    Producer,
    Composer,
    Creator,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub role: PersonRole,
    /// The played character.
    pub character: Option<String>,
    pub image_url: Option<String>,
    pub ids: Vec<ExternalId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certification {
    pub country: Option<String>,
    /// As the country writes it: "PG-13", "FSK 12".
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trailer {
    pub name: String,
    pub url: String,
}

/// What the user did with a movie or episode. Scraping never touches it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserState {
    pub watched: bool,
    pub play_count: u32,
    pub last_played: Option<Timestamp>,
    /// 0 to 10.
    pub rating: Option<f32>,
    pub note: Option<String>,
}
