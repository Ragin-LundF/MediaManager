//! What the server says. Everything the app can do without may be missing or `null`.

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
pub struct List {
    pub data: Vec<Entry>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub attributes: Found,
}

#[derive(Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "the server has them like this")]
pub struct Found {
    pub language: Option<String>,
    pub release: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub hearing_impaired: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub foreign_parts_only: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub moviehash_match: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub ai_translated: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub machine_translated: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub from_trusted: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub download_count: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub files: Vec<File>,
}

#[derive(Deserialize)]
pub struct File {
    pub file_id: u64,
    pub file_name: Option<String>,
}

#[derive(Deserialize)]
pub struct Session {
    pub token: String,
}

#[derive(Deserialize)]
pub struct User {
    pub data: Downloads,
}

#[derive(Deserialize)]
pub struct Downloads {
    pub allowed_downloads: u32,
    pub remaining_downloads: u32,
}

#[derive(Deserialize)]
pub struct Link {
    pub link: String,
    pub remaining: Option<u32>,
}

fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(deserializer: D) -> Result<T, D::Error> {
    Option::deserialize(deserializer).map(Option::unwrap_or_default)
}
