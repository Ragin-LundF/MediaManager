//! The parts of `TVmaze`'s answers that are used.

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Hit {
    pub show: Show,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Show {
    pub id: u64,
    pub name: String,
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub runtime: Option<u32>,
    pub average_runtime: Option<u32>,
    pub premiered: Option<String>,
    pub ended: Option<String>,
    pub rating: Rating,
    pub network: Option<Channel>,
    pub web_channel: Option<Channel>,
    pub externals: Externals,
    pub image: Option<ImageUrls>,
    pub summary: Option<String>,
    #[serde(default, rename = "_embedded")]
    pub embedded: Embedded,
}

#[derive(Deserialize)]
pub struct Rating {
    pub average: Option<f32>,
}

/// A TV network or a streaming service.
#[derive(Deserialize)]
pub struct Channel {
    pub name: String,
    pub country: Option<Country>,
}

#[derive(Deserialize)]
pub struct Country {
    pub code: String,
}

#[derive(Deserialize)]
pub struct Externals {
    pub thetvdb: Option<u64>,
    pub imdb: Option<String>,
}

#[derive(Deserialize)]
pub struct ImageUrls {
    pub medium: Option<String>,
    pub original: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Embedded {
    pub akas: Vec<Aka>,
    pub cast: Vec<CastMember>,
    pub crew: Vec<CrewMember>,
    pub images: Vec<Image>,
    pub seasons: Vec<Season>,
}

/// The title in another country.
#[derive(Deserialize)]
pub struct Aka {
    pub name: String,
    pub country: Option<Country>,
}

#[derive(Deserialize)]
pub struct CastMember {
    pub person: Person,
    pub character: Character,
}

#[derive(Deserialize)]
pub struct Character {
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct CrewMember {
    #[serde(rename = "type")]
    pub job: String,
    pub person: Person,
}

#[derive(Deserialize)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub image: Option<ImageUrls>,
}

#[derive(Deserialize)]
pub struct Image {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub main: bool,
    pub resolutions: Resolutions,
}

#[derive(Deserialize)]
pub struct Resolutions {
    pub original: Resolution,
    pub medium: Option<Resolution>,
}

#[derive(Deserialize)]
pub struct Resolution {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Season {
    pub id: u64,
    pub number: u32,
    pub name: Option<String>,
    pub premiere_date: Option<String>,
    pub image: Option<ImageUrls>,
    pub summary: Option<String>,
}

#[derive(Deserialize)]
pub struct Episode {
    pub id: u64,
    pub name: Option<String>,
    pub season: u32,
    /// `None` for specials.
    pub number: Option<u32>,
    pub airdate: Option<String>,
    pub runtime: Option<u32>,
    pub rating: Rating,
    pub image: Option<ImageUrls>,
    pub summary: Option<String>,
}
