//! The parts of the answers that are used. Tags, ratings and annotations are left out: their licence forbids commercial
//! use.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Groups {
    #[serde(default)]
    pub release_groups: Vec<Group>,
}

/// What people call an album; its releases are the editions.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Group {
    pub id: String,
    pub title: String,
    pub disambiguation: Option<String>,
    pub first_release_date: Option<String>,
    pub primary_type: Option<String>,
    #[serde(default)]
    pub secondary_types: Vec<String>,
    #[serde(default)]
    pub artist_credit: Vec<Credit>,
    #[serde(default)]
    pub relations: Vec<Relation>,
}

#[derive(Deserialize)]
pub struct Credit {
    /// As it is on the cover.
    pub name: String,
    /// What stands between it and the next one.
    #[serde(default)]
    pub joinphrase: String,
    pub artist: Artist,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Releases {
    pub release_count: usize,
    #[serde(default)]
    pub releases: Vec<Release>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Release {
    pub id: String,
    pub title: String,
    pub date: Option<String>,
    #[serde(rename = "release-group")]
    pub group: Option<Group>,
    #[serde(default)]
    pub label_info: Vec<LabelInfo>,
    #[serde(default)]
    pub media: Vec<Medium>,
    #[serde(default)]
    pub relations: Vec<Relation>,
}

#[derive(Deserialize)]
pub struct LabelInfo {
    pub label: Option<Label>,
}

#[derive(Deserialize)]
pub struct Label {
    pub name: String,
}

#[derive(Deserialize)]
pub struct Medium {
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Deserialize)]
pub struct Track {
    pub title: String,
    /// In milliseconds.
    pub length: Option<u64>,
    pub recording: Option<Recording>,
}

#[derive(Deserialize)]
pub struct Recording {
    /// `null` is possible.
    pub video: Option<bool>,
}

/// A link to another website.
#[derive(Deserialize)]
pub struct Relation {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: Option<Url>,
}

#[derive(Deserialize)]
pub struct Url {
    pub resource: String,
}

/// The albums that a page of another website is about.
#[derive(Deserialize)]
pub struct Page {
    #[serde(default)]
    pub relations: Vec<Target>,
}

/// Either of them.
#[derive(Deserialize)]
pub struct Target {
    pub release: Option<Entry>,
    pub release_group: Option<Entry>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub id: String,
}

#[derive(Deserialize)]
pub struct Artists {
    #[serde(default)]
    pub artists: Vec<Artist>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub sort_name: Option<String>,
    pub disambiguation: Option<String>,
    pub country: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub life_span: LifeSpan,
    #[serde(default)]
    pub aliases: Vec<Alias>,
    #[serde(default)]
    pub relations: Vec<Relation>,
}

#[derive(Deserialize)]
pub struct Alias {
    pub name: String,
}

#[derive(Deserialize, Default)]
pub struct LifeSpan {
    pub begin: Option<String>,
    pub end: Option<String>,
}
