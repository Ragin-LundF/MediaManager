//! Plex Media Server.

use std::collections::HashMap;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::ExternalId;
use serde::Deserialize;

use super::{MediaServerClient, PAGE_SIZE, Page, ServerInfo, all_pages, episode_number, known_ids, to_look_at};
use crate::entry::{Play, PlayedEpisode, Watched};
use crate::error::ProviderError;
use crate::http::Method;

const ROOT: &str = "/";
const SECTIONS: &str = "/library/sections";
/// Numbers of the types of items.
const MOVIE: &str = "1";
const SHOW: &str = "2";
const EPISODE: &str = "4";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer<T> {
    media_container: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    friendly_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Sections {
    #[serde(default)]
    directory: Vec<Section>,
}

#[derive(Deserialize)]
struct Section {
    key: String,
    /// `movie`, `show` or something the app does not know.
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "Location", default)]
    locations: Vec<Location>,
}

#[derive(Deserialize)]
struct Location {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    #[serde(rename = "Metadata", default)]
    list: Vec<Item>,
    /// Only there when the answer is a part of the list.
    offset: Option<usize>,
    total_size: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    rating_key: String,
    #[serde(default)]
    title: String,
    year: Option<i32>,
    #[serde(rename = "Guid", default)]
    guids: Vec<Guid>,
    /// The show of an episode.
    grandparent_rating_key: Option<String>,
    grandparent_title: Option<String>,
    /// The number of the season.
    parent_index: Option<i64>,
    index: Option<i64>,
    #[serde(default)]
    view_count: u32,
    last_viewed_at: Option<i64>,
}

/// An id somewhere else, as `imdb://tt0113277`.
#[derive(Deserialize)]
struct Guid {
    id: String,
}

pub async fn check(client: &MediaServerClient) -> Result<ServerInfo, ProviderError> {
    let server: Answer<Server> = client.read(ROOT, client.http.request(Method::GET, ROOT)).await?;
    let folders = sections(client).await?.into_iter().flat_map(|section| section.locations);
    Ok(ServerInfo {
        name: server.media_container.friendly_name,
        folders: folders.map(|location| location.path).collect(),
    })
}

/// Plex scans a folder only as a part of the library it is in. Folders of no library are none of its business.
pub async fn refresh(client: &MediaServerClient, folders: Option<&[String]>) -> Result<(), ProviderError> {
    let mut has_any = folders.is_none();
    for section in sections(client).await? {
        let path = path_in(&section, "refresh")?;
        let Some(folders) = folders else {
            client.send(&path, client.http.request(Method::GET, &path)).await?;
            continue;
        };
        let locations: Vec<String> = section.locations.into_iter().map(|location| location.path).collect();
        for folder in to_look_at(&locations, folders) {
            client.send(&path, client.http.request(Method::GET, &path).query(&[("path", folder)])).await?;
            has_any = true;
        }
    }
    if has_any { Ok(()) } else { Err(ProviderError::UnknownFolders) }
}

fn path_in(section: &Section, what: &str) -> Result<String, ProviderError> {
    // The key comes from the server.
    if !section.key.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ProviderError::InvalidAnswer);
    }
    Ok(format!("{SECTIONS}/{}/{what}", section.key))
}

async fn sections(client: &MediaServerClient) -> Result<Vec<Section>, ProviderError> {
    let answer: Answer<Sections> = client.read(SECTIONS, client.http.request(Method::GET, SECTIONS)).await?;
    Ok(answer.media_container.directory)
}

pub async fn plays(client: &MediaServerClient) -> Result<Vec<Play>, ProviderError> {
    let mut plays = Vec::new();
    for section in sections(client).await? {
        let path = path_in(&section, "all")?;
        match section.kind.as_str() {
            "movie" => plays.extend(items(client, &path, MOVIE, true).await?.iter().filter_map(movie)),
            "show" => {
                let episodes = items(client, &path, EPISODE, true).await?;
                if episodes.is_empty() {
                    continue;
                }
                let shows = items(client, &path, SHOW, false).await?;
                let shows: HashMap<String, Vec<ExternalId>> =
                    shows.into_iter().map(|show| (show.rating_key, ids_of(&show.guids))).collect();
                plays.extend(episodes.into_iter().filter_map(|item| episode(item, &shows)));
            }
            _ => {}
        }
    }
    Ok(plays)
}

async fn items(
    client: &MediaServerClient,
    path: &str,
    kind: &str,
    only_watched: bool,
) -> Result<Vec<Item>, ProviderError> {
    all_pages(async |start| {
        let mut request = client
            .http
            .request(Method::GET, path)
            .query(&[("type", kind), ("includeGuids", "1"), ("sort", "addedAt")])
            .header("x-plex-container-start", start)
            .header("x-plex-container-size", PAGE_SIZE);
        if only_watched {
            request = request.query(&[("unwatched", "0")]);
        }
        let Answer { media_container: Items { list, offset, total_size } } = client.read(path, request).await?;
        // Without a place it is the whole list, although a part was asked for.
        let total = total_size.or_else(|| offset.is_none().then_some(list.len()));
        Ok(Page { items: list, total })
    })
    .await
}

fn movie(movie: &Item) -> Option<Play> {
    let watched = watched(movie)?;
    let title = movie.year.map_or_else(|| movie.title.clone(), |year| format!("{} ({year})", movie.title));
    Some(Play { title, ids: ids_of(&movie.guids), episode: None, watched })
}

fn episode(episode: Item, shows: &HashMap<String, Vec<ExternalId>>) -> Option<Play> {
    let watched = watched(&episode)?;
    let number = episode_number(episode.parent_index, episode.index);
    let ids = episode.grandparent_rating_key.and_then(|show| shows.get(&show).cloned()).unwrap_or_default();
    let own = PlayedEpisode { number, ids: ids_of(&episode.guids), last: None };
    Some(Play { title: episode.grandparent_title.unwrap_or_default(), ids, episode: Some(own), watched })
}

/// `None` when it was not, also if the server did not leave it out.
fn watched(item: &Item) -> Option<Watched> {
    (item.view_count > 0).then(|| Watched { plays: item.view_count, last: item.last_viewed_at.map(Timestamp) })
}

fn ids_of(guids: &[Guid]) -> Vec<ExternalId> {
    let parts = guids.iter().filter_map(|guid| guid.id.split_once("://"));
    known_ids(parts.map(|(provider, id)| (provider.to_owned(), id.to_owned())))
}
