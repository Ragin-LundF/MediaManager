//! What `TheTVDB` sends. Almost every field can be missing or `null`.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
pub struct Answer<T> {
    pub data: T,
    pub links: Option<Links>,
}

#[derive(Deserialize)]
pub struct Links {
    pub next: Option<String>,
}

#[derive(Deserialize)]
pub struct Token {
    pub token: String,
}

#[derive(Deserialize)]
pub struct Hit {
    pub tvdb_id: String,
    pub name: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub aliases: Vec<String>,
    /// By language.
    #[serde(default, deserialize_with = "or_default")]
    pub translations: HashMap<String, Option<String>>,
    pub overview: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub overviews: HashMap<String, Option<String>>,
    pub year: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Deserialize)]
pub struct Remote {
    pub series: Option<Record>,
    pub movie: Option<Record>,
}

#[derive(Deserialize)]
pub struct Record {
    pub id: u64,
}

/// A show or a movie.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub id: u64,
    pub name: Option<String>,
    pub image: Option<String>,
    pub year: Option<String>,
    /// Shows only.
    pub first_aired: Option<String>,
    /// Shows only.
    pub last_aired: Option<String>,
    /// Movies only.
    #[serde(rename = "first_release")]
    pub first_release: Option<Release>,
    /// Movies only.
    pub runtime: Option<u32>,
    /// Shows only.
    pub average_runtime: Option<u32>,
    pub status: Option<Name>,
    pub original_network: Option<Name>,
    #[serde(default, deserialize_with = "or_default")]
    pub studios: Vec<Name>,
    #[serde(default, deserialize_with = "or_default")]
    pub genres: Vec<Name>,
    #[serde(default, deserialize_with = "or_default")]
    pub remote_ids: Vec<RemoteId>,
    #[serde(default, deserialize_with = "or_default")]
    pub content_ratings: Vec<ContentRating>,
    #[serde(default, deserialize_with = "or_default")]
    pub characters: Vec<Character>,
    #[serde(default, deserialize_with = "or_default")]
    pub trailers: Vec<Trailer>,
    #[serde(default, deserialize_with = "or_default")]
    pub artworks: Vec<Artwork>,
    #[serde(default, deserialize_with = "or_default")]
    pub seasons: Vec<Season>,
    #[serde(default, deserialize_with = "or_default")]
    pub translations: Translations,
}

#[derive(Deserialize)]
pub struct Name {
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct Release {
    pub date: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteId {
    pub id: String,
    pub source_name: Option<String>,
}

#[derive(Deserialize)]
pub struct ContentRating {
    pub name: Option<String>,
    pub country: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    /// Of the character.
    pub name: Option<String>,
    pub person_name: Option<String>,
    pub people_type: Option<String>,
    #[serde(rename = "personImgURL")]
    pub person_image: Option<String>,
    pub sort: Option<i64>,
}

#[derive(Deserialize)]
pub struct Trailer {
    pub name: Option<String>,
    pub url: Option<String>,
    pub language: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    #[serde(rename = "type")]
    pub kind: Option<u32>,
    pub image: Option<String>,
    pub thumbnail: Option<String>,
    pub language: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub score: Option<f64>,
    pub season_id: Option<u64>,
}

#[derive(Deserialize)]
pub struct Season {
    pub id: u64,
    pub number: u32,
    pub name: Option<String>,
    pub image: Option<String>,
    #[serde(rename = "type")]
    pub order: Option<Order>,
}

#[derive(Deserialize)]
pub struct Order {
    /// E.g. "official".
    #[serde(rename = "type")]
    pub name: Option<String>,
    /// E.g. "Aired Order".
    #[serde(rename = "name")]
    pub label: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Translations {
    #[serde(default, deserialize_with = "or_default")]
    pub name_translations: Vec<Translation>,
    #[serde(default, deserialize_with = "or_default")]
    pub overview_translations: Vec<Translation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    pub language: Option<String>,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    /// Another name in the same language.
    pub is_alias: Option<bool>,
}

#[derive(Deserialize)]
pub struct Episodes {
    #[serde(default, deserialize_with = "or_default")]
    pub episodes: Vec<Episode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub id: u64,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub aired: Option<String>,
    pub runtime: Option<u32>,
    pub image: Option<String>,
    pub season_number: Option<u32>,
    pub number: Option<u32>,
    pub absolute_number: Option<u32>,
}

/// `null` counts as missing.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(value: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(value)?.unwrap_or_default())
}
