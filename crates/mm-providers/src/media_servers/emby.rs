//! Jellyfin and Emby, which share this part of their API.

use serde::Deserialize;
use serde_json::json;

use super::{MediaServerClient, ServerInfo, to_look_at};
use crate::error::ProviderError;
use crate::http::Method;

const INFO: &str = "/System/Info";
const FOLDERS: &str = "/Library/VirtualFolders";
const UPDATED: &str = "/Library/Media/Updated";
const ALL: &str = "/Library/Refresh";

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
