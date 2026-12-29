//! Jellyfin and Emby, which share this part of their API.

use std::collections::HashMap;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::ExternalId;
use mm_domain::servers::ServerUser;
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{MediaServerClient, PAGE_SIZE, Page, ServerInfo, all_pages, episode_number, known_ids, to_look_at};
use crate::entry::{Play, PlayedEpisode, Watched};
use crate::error::ProviderError;
use crate::http::Method;

const INFO: &str = "/System/Info";
const FOLDERS: &str = "/Library/VirtualFolders";
const UPDATED: &str = "/Library/Media/Updated";
const ALL: &str = "/Library/Refresh";
const USERS: &str = "/Users";
const ITEMS: &str = "/Items";
/// More episodes than any file holds.
const MOST_IN_A_FILE: u32 = 50;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Info {
    server_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Library {
    #[serde(default)]
    locations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct User {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Items {
    items: Vec<Item>,
    total_record_count: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    id: String,
    name: Option<String>,
    production_year: Option<i32>,
    provider_ids: Option<HashMap<String, Option<String>>>,
    series_id: Option<String>,
    series_name: Option<String>,
    /// The number of the season.
    parent_index_number: Option<i64>,
    index_number: Option<i64>,
    /// Of the last episode in a file with several.
    index_number_end: Option<i64>,
    user_data: Option<UserData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserData {
    #[serde(default)]
    played: bool,
    #[serde(default)]
    play_count: u32,
    last_played_date: Option<String>,
}

pub async fn check(client: &MediaServerClient) -> Result<ServerInfo, ProviderError> {
    let info: Info = client.read(INFO, client.http.request(Method::GET, INFO)).await?;
    Ok(ServerInfo { name: info.server_name, folders: locations(client).await? })
}

async fn locations(client: &MediaServerClient) -> Result<Vec<String>, ProviderError> {
    let libraries: Vec<Library> = client.read(FOLDERS, client.http.request(Method::GET, FOLDERS)).await?;
    Ok(libraries.into_iter().flat_map(|library| library.locations).collect())
}

pub async fn refresh(client: &MediaServerClient, folders: Option<&[String]>) -> Result<(), ProviderError> {
    let Some(folders) = folders else {
        return client.send(ALL, client.http.request(Method::POST, ALL)).await.map(drop);
    };
    // The server takes any path and says nothing when it has no use for it.
    let folders = to_look_at(&locations(client).await?, folders);
    if folders.is_empty() {
        return Err(ProviderError::UnknownFolders);
    }
    let updates: Vec<_> = folders.iter().map(|path| json!({ "Path": path, "UpdateType": "Modified" })).collect();
    let request = client.http.request(Method::POST, UPDATED).json(&json!({ "Updates": updates }));
    client.send(UPDATED, request).await.map(drop)
}

pub async fn users(client: &MediaServerClient) -> Result<Vec<ServerUser>, ProviderError> {
    let users: Vec<User> = client.read(USERS, client.http.request(Method::GET, USERS)).await?;
    Ok(users.into_iter().map(|User { id, name }| ServerUser { id, name }).collect())
}

pub async fn plays(client: &MediaServerClient, user: &str) -> Result<Vec<Play>, ProviderError> {
    let movies = items(client, user, "Movie", true).await?;
    let episodes = items(client, user, "Episode", true).await?;
    let shows = if episodes.is_empty() { Vec::new() } else { items(client, user, "Series", false).await? };
    let shows: HashMap<String, Vec<ExternalId>> =
        shows.into_iter().map(|show| (show.id, ids_of(show.provider_ids))).collect();
    let mut plays: Vec<Play> = movies.into_iter().filter_map(movie).collect();
    plays.extend(episodes.into_iter().filter_map(|item| episode(item, &shows)));
    Ok(plays)
}

/// The user goes into the query, because paths are logged.
async fn items(
    client: &MediaServerClient,
    user: &str,
    kind: &str,
    only_played: bool,
) -> Result<Vec<Item>, ProviderError> {
    let limit = PAGE_SIZE.to_string();
    let fixed = [
        ("UserId", user),
        ("IncludeItemTypes", kind),
        ("Recursive", "true"),
        // Only newer versions of Emby want to be asked for the year; Jellyfin does not mind.
        ("Fields", "ProviderIds,ProductionYear"),
        ("EnableUserData", "true"),
        ("EnableImages", "false"),
        // Jellyfin can show the sets in place of their movies.
        ("CollapseBoxSetItems", "false"),
        ("SortBy", "DateCreated,SortName"),
        ("Limit", &limit),
    ];
    all_pages(async |start| {
        let mut request = client.http.request(Method::GET, ITEMS).query(&fixed).query(&[("StartIndex", start)]);
        if only_played {
            request = request.query(&[("IsPlayed", "true")]);
        }
        let page: Items = client.read(ITEMS, request).await?;
        // Without a count, the list ends with an empty page.
        Ok(Page { items: page.items, total: page.total_record_count.filter(|total| *total > 0) })
    })
    .await
}

fn movie(movie: Item) -> Option<Play> {
    let watched = watched(movie.user_data)?;
    let name = movie.name.unwrap_or_default();
    let title = movie.production_year.map_or_else(|| name.clone(), |year| format!("{name} ({year})"));
    Some(Play { title, ids: ids_of(movie.provider_ids), episode: None, watched })
}

/// The ids of the item are those of the first episode in the file.
fn episode(episode: Item, shows: &HashMap<String, Vec<ExternalId>>) -> Option<Play> {
    let watched = watched(episode.user_data)?;
    let number = episode_number(episode.parent_index_number, episode.index_number);
    let last = number.zip(episode.index_number_end).and_then(|(first, last)| {
        let last = u32::try_from(last).ok().filter(|last| *last > first.episode)?;
        Some(last.min(first.episode.saturating_add(MOST_IN_A_FILE)))
    });
    let ids = episode.series_id.and_then(|show| shows.get(&show).cloned()).unwrap_or_default();
    let own = PlayedEpisode { number, ids: ids_of(episode.provider_ids), last };
    Some(Play { title: episode.series_name.unwrap_or_default(), ids, episode: Some(own), watched })
}

/// `None` when it was not, also if the server did not leave it out.
fn watched(data: Option<UserData>) -> Option<Watched> {
    let data = data.filter(|data| data.played)?;
    let last = data.last_played_date.and_then(|date| OffsetDateTime::parse(&date, &Rfc3339).ok());
    Some(Watched { plays: data.play_count.max(1), last: last.map(|last| Timestamp(last.unix_timestamp())) })
}

fn ids_of(ids: Option<HashMap<String, Option<String>>>) -> Vec<ExternalId> {
    known_ids(ids.into_iter().flatten().filter_map(|(provider, id)| Some((provider, id?))))
}
