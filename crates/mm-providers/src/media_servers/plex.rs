//! Plex Media Server.

use serde::Deserialize;

use super::{MediaServerClient, ServerInfo, to_look_at};
use crate::error::ProviderError;
use crate::http::Method;

const ROOT: &str = "/";
const SECTIONS: &str = "/library/sections";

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
    #[serde(rename = "Location", default)]
    locations: Vec<Location>,
}

#[derive(Deserialize)]
struct Location {
    path: String,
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
        // A key goes into the path of the next request.
        if !section.key.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ProviderError::InvalidAnswer);
        }
        let path = format!("{SECTIONS}/{}/refresh", section.key);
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

async fn sections(client: &MediaServerClient) -> Result<Vec<Section>, ProviderError> {
    let answer: Answer<Sections> = client.read(SECTIONS, client.http.request(Method::GET, SECTIONS)).await?;
    Ok(answer.media_container.directory)
}
