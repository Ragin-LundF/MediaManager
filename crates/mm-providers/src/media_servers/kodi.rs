//! Kodi through JSON-RPC over HTTP. Nobody has tried it with a real Kodi yet.

use std::collections::HashMap;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::tv::EpisodeNumber;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

use super::{MediaServerClient, ServerInfo};
use crate::entry::{Entry, EntryKind, Watched};
use crate::error::ProviderError;
use crate::http::Method;

const RPC: &str = "/jsonrpc";

/// An error has no result; what it was is of no use to the user.
#[derive(Deserialize)]
struct Answer<T> {
    result: Option<T>,
}

#[derive(Deserialize)]
struct Application {
    name: String,
}

#[derive(Deserialize)]
struct Movies {
    #[serde(default)]
    movies: Vec<Video>,
}

#[derive(Deserialize)]
struct Shows {
    #[serde(default)]
    tvshows: Vec<Show>,
}

#[derive(Deserialize)]
struct Episodes {
    #[serde(default)]
    episodes: Vec<Video>,
}

#[derive(Deserialize)]
struct Show {
    tvshowid: i64,
    #[serde(default)]
    uniqueid: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Video {
    #[serde(default)]
    uniqueid: HashMap<String, String>,
    #[serde(default)]
    playcount: u32,
    #[serde(default)]
    lastplayed: String,
    #[serde(default)]
    tvshowid: i64,
    #[serde(default)]
    season: i64,
    #[serde(default)]
    episode: i64,
}

pub async fn check(client: &MediaServerClient) -> Result<ServerInfo, ProviderError> {
    let app: Application = call(client, "Application.GetProperties", json!({ "properties": ["name"] })).await?;
    Ok(ServerInfo { name: app.name, folders: Vec::new() })
}

pub async fn refresh(client: &MediaServerClient, folders: Option<&[String]>) -> Result<(), ProviderError> {
    let Some(folders) = folders else {
        return call::<Value>(client, "VideoLibrary.Scan", json!({ "showdialogs": false })).await.map(drop);
    };
    for folder in folders {
        // Kodi knows its folders with a separator at the end.
        let separator = if folder.contains('\\') { '\\' } else { '/' };
        let directory = format!("{}{separator}", folder.trim_end_matches(separator));
        let params = json!({ "directory": directory, "showdialogs": false });
        call::<Value>(client, "VideoLibrary.Scan", params).await?;
    }
    Ok(())
}

pub async fn watched(client: &MediaServerClient) -> Result<Vec<Entry<Watched>>, ProviderError> {
    let properties = json!({ "properties": ["playcount", "lastplayed", "uniqueid"] });
    let movies: Movies = call(client, "VideoLibrary.GetMovies", properties).await?;
    let shows: Shows = call(client, "VideoLibrary.GetTVShows", json!({ "properties": ["uniqueid"] })).await?;
    let properties = json!({ "properties": ["playcount", "lastplayed", "season", "episode", "tvshowid"] });
    let episodes: Episodes = call(client, "VideoLibrary.GetEpisodes", properties).await?;

    let shows: HashMap<i64, Vec<ExternalId>> =
        shows.tvshows.into_iter().map(|show| (show.tvshowid, ids(show.uniqueid))).collect();
    let movies = movies.movies.into_iter().filter(|movie| movie.playcount > 0).map(|movie| {
        let value = watched_of(&movie);
        Entry { ids: ids(movie.uniqueid), kind: EntryKind::Movie, value }
    });
    let episodes = episodes.episodes.into_iter().filter(|episode| episode.playcount > 0).filter_map(|episode| {
        let (season, number) = (u32::try_from(episode.season).ok()?, u32::try_from(episode.episode).ok()?);
        let kind = EntryKind::Episode(EpisodeNumber { season, episode: number });
        Some(Entry { ids: shows.get(&episode.tvshowid)?.clone(), kind, value: watched_of(&episode) })
    });
    Ok(movies.chain(episodes).collect())
}

fn watched_of(video: &Video) -> Watched {
    // In the time zone of Kodi, which it does not tell. This computer is most likely in the same one.
    let format = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    let last = PrimitiveDateTime::parse(&video.lastplayed, format).ok();
    let offset_at = |time| UtcOffset::local_offset_at(time).unwrap_or(UtcOffset::UTC);
    Watched { plays: video.playcount, last: last.map(|last| in_zone(last, offset_at)) }
}

/// With the offset of that day, not of today: the first guess is off by hours at most, the second one is right.
fn in_zone(time: PrimitiveDateTime, offset_at: impl Fn(OffsetDateTime) -> UtcOffset) -> Timestamp {
    let guess = time.assume_offset(offset_at(time.assume_utc()));
    Timestamp(time.assume_offset(offset_at(guess)).unix_timestamp())
}

fn ids(ids: HashMap<String, String>) -> Vec<ExternalId> {
    let known = ids.into_iter().map(|(provider, value)| ExternalId { provider: Provider::from(provider), value });
    known.filter(|id| !matches!(id.provider, Provider::Other(_)) && !id.value.is_empty()).collect()
}

async fn call<T: DeserializeOwned>(
    client: &MediaServerClient,
    method: &str,
    params: Value,
) -> Result<T, ProviderError> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let mut request = client.http.request(Method::POST, RPC).json(&body);
    if let Some((user, password)) = &client.login {
        request = request.basic_auth(user, Some(password));
    }
    let answer: Answer<T> = client.read(RPC, request).await?;
    answer.result.ok_or(ProviderError::InvalidAnswer)
}

#[cfg(test)]
mod tests {
    use time::macros::{datetime, offset};

    use super::*;

    #[test]
    fn a_time_counts_in_the_offset_of_its_day() {
        // Germany: summer time began on 2026-03-29 at 01:00 UTC.
        let germany = |time| if time < datetime!(2026-03-29 01:00 UTC) { offset!(+1) } else { offset!(+2) };
        for (local, utc) in [
            (datetime!(2026-01-10 20:00), datetime!(2026-01-10 19:00 UTC)),
            (datetime!(2026-07-10 20:00), datetime!(2026-07-10 18:00 UTC)),
            (datetime!(2026-03-29 01:30), datetime!(2026-03-29 00:30 UTC)),
        ] {
            assert_eq!(in_zone(local, germany), Timestamp(utc.unix_timestamp()), "{local}");
        }
    }
}
