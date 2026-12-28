use mm_domain::metadata::{ExternalId, Provider};
use serde::{Deserialize, Deserializer};
use time::format_description::well_known::Rfc3339;

use super::{Entry, EntryKind, EpisodeNumber, OffsetDateTime, Rated, Timestamp, Watched};

#[derive(Deserialize)]
pub struct Code {
    #[serde(rename = "device_code")]
    pub device: String,
    #[serde(rename = "user_code")]
    pub user: String,
    pub verification_url: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Deserialize)]
pub struct Token {
    #[serde(rename = "access_token")]
    pub access: String,
    #[serde(rename = "refresh_token")]
    pub refresh: String,
    /// In seconds from now.
    pub expires_in: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Ids {
    trakt: Option<u64>,
    imdb: Option<String>,
    tmdb: Option<u64>,
    tvdb: Option<u64>,
}

impl Ids {
    fn list(self) -> Vec<ExternalId> {
        let number = |provider, id: Option<u64>| id.map(|id| ExternalId { provider, value: id.to_string() });
        let imdb = self.imdb.filter(|id| !id.is_empty()).map(|value| ExternalId { provider: Provider::Imdb, value });
        let others =
            [number(Provider::Tmdb, self.tmdb), number(Provider::Tvdb, self.tvdb), number(Provider::Trakt, self.trakt)];
        imdb.into_iter().chain(others.into_iter().flatten()).collect()
    }
}

#[derive(Deserialize)]
struct Title {
    #[serde(default)]
    ids: Ids,
}

#[derive(Deserialize)]
pub struct WatchedMovie {
    #[serde(default)]
    plays: u32,
    last_watched_at: Option<String>,
    movie: Title,
}

impl WatchedMovie {
    pub fn entry(self) -> Entry<Watched> {
        let value = Watched { plays: self.plays.max(1), last: timestamp(self.last_watched_at.as_deref()) };
        Entry { ids: self.movie.ids.list(), kind: EntryKind::Movie, value }
    }
}

#[derive(Deserialize)]
pub struct WatchedShow {
    show: Title,
    #[serde(default, deserialize_with = "list")]
    seasons: Vec<Season>,
}

#[derive(Deserialize)]
struct Season {
    number: u32,
    #[serde(default, deserialize_with = "list")]
    episodes: Vec<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    number: u32,
    #[serde(default)]
    plays: u32,
    last_watched_at: Option<String>,
}

impl WatchedShow {
    pub fn entries(self) -> impl Iterator<Item = Entry<Watched>> {
        let ids = self.show.ids.list();
        self.seasons
            .into_iter()
            .flat_map(|season| season.episodes.into_iter().map(move |episode| (season.number, episode)))
            .filter(|(_, episode)| episode.plays > 0)
            .map(move |(season, episode)| Entry {
                ids: ids.clone(),
                kind: EntryKind::Episode(EpisodeNumber { season, episode: episode.number }),
                value: Watched { plays: episode.plays, last: timestamp(episode.last_watched_at.as_deref()) },
            })
    }
}

#[derive(Deserialize)]
struct NumberedEpisode {
    season: u32,
    number: u32,
}

#[derive(Deserialize)]
pub struct RatedItem {
    rating: u8,
    rated_at: Option<String>,
    movie: Option<Title>,
    show: Option<Title>,
    episode: Option<NumberedEpisode>,
}

impl RatedItem {
    pub fn entry(self) -> Option<Entry<Rated>> {
        let (title, kind) = match (self.movie, self.show, self.episode) {
            (Some(movie), ..) => (movie, EntryKind::Movie),
            (_, Some(show), Some(episode)) => {
                let number = EpisodeNumber { season: episode.season, episode: episode.number };
                (show, EntryKind::Episode(number))
            }
            (_, Some(show), None) => (show, EntryKind::Show),
            _ => return None,
        };
        let value = Rated { rating: self.rating, at: timestamp(self.rated_at.as_deref()) };
        (1..=10).contains(&self.rating).then(|| Entry { ids: title.ids.list(), kind, value })
    }
}

#[derive(Deserialize)]
pub struct Collected {
    movie: Option<Title>,
    show: Option<Title>,
    #[serde(default, deserialize_with = "list")]
    seasons: Vec<Season>,
}

impl Collected {
    pub fn entries(self) -> Vec<Entry<()>> {
        if let Some(movie) = self.movie {
            return vec![Entry { ids: movie.ids.list(), kind: EntryKind::Movie, value: () }];
        }
        let ids = self.show.map_or_default(|show| show.ids.list());
        let numbers = self.seasons.iter().flat_map(|season| {
            season.episodes.iter().map(|episode| EpisodeNumber { season: season.number, episode: episode.number })
        });
        numbers.map(|number| Entry { ids: ids.clone(), kind: EntryKind::Episode(number), value: () }).collect()
    }
}

/// Trakt says `null` for some lists that are empty.
fn list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

fn timestamp(text: Option<&str>) -> Option<Timestamp> {
    OffsetDateTime::parse(text?, &Rfc3339).ok().map(|time| Timestamp(time.unix_timestamp()))
}
