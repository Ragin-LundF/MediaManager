//! The parts of TMDB's answers that are used. Unknown values are missing, `null`, empty or 0, depending on the
//! endpoint.

use serde::Deserialize;

/// Movies, shows and collections in lists. Shows and collections have a `name` where movies have a `title`.
#[derive(Deserialize)]
pub struct Item {
    pub id: u64,
    #[serde(alias = "name")]
    pub title: Option<String>,
    #[serde(alias = "original_name")]
    pub original_title: Option<String>,
    #[serde(alias = "first_air_date")]
    pub release_date: Option<String>,
    pub overview: Option<String>,
    pub poster_path: Option<String>,
}

#[derive(Deserialize)]
pub struct Page {
    pub results: Vec<Item>,
}

/// Answer of `/find`.
#[derive(Deserialize)]
pub struct Found {
    pub movie_results: Vec<Item>,
    pub tv_results: Vec<Item>,
}

/// Details that only serve to rate a search result.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RatingDetails {
    pub runtime: Option<u32>,
    pub episode_run_time: Vec<u32>,
    pub alternative_titles: AlternativeTitles,
}

#[derive(Deserialize, Default)]
pub struct AlternativeTitles {
    #[serde(default, alias = "results")]
    pub titles: Vec<AlternativeTitle>,
}

#[derive(Deserialize)]
pub struct AlternativeTitle {
    pub title: String,
}

/// A movie or show with everything appended. Each has fields the other lacks.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Details {
    pub id: u64,
    #[serde(alias = "name")]
    pub title: Option<String>,
    #[serde(alias = "original_name")]
    pub original_title: Option<String>,
    pub original_language: Option<String>,
    #[serde(alias = "first_air_date")]
    pub release_date: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub status: Option<String>,
    pub genres: Vec<Named>,
    pub production_companies: Vec<Named>,
    pub vote_average: f32,
    pub vote_count: u32,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub translations: Translations,
    pub images: Images,
    pub videos: Videos,
    pub external_ids: ExternalIds,

    // Movies only
    pub runtime: Option<u32>,
    pub production_countries: Vec<Country>,
    pub spoken_languages: Vec<Language>,
    pub belongs_to_collection: Option<CollectionReference>,
    pub release_dates: Results<CountryReleases>,
    pub credits: Credits,

    // Shows only
    pub episode_run_time: Vec<u32>,
    pub last_episode_to_air: Option<LastEpisode>,
    pub last_air_date: Option<String>,
    pub origin_country: Vec<String>,
    pub networks: Vec<Named>,
    pub created_by: Vec<Credit>,
    pub content_ratings: Results<ContentRating>,
    pub aggregate_credits: Credits,
    pub seasons: Vec<SeasonSummary>,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Results<T> {
    pub results: Vec<T>,
}

impl<T> Default for Results<T> {
    fn default() -> Self {
        Self { results: Vec::new() }
    }
}

#[derive(Deserialize)]
pub struct Named {
    pub name: String,
}

#[derive(Deserialize)]
pub struct Country {
    pub iso_3166_1: String,
}

#[derive(Deserialize)]
pub struct Language {
    pub iso_639_1: String,
}

#[derive(Deserialize)]
pub struct CollectionReference {
    pub id: u64,
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct LastEpisode {
    pub runtime: Option<u32>,
}

#[derive(Deserialize)]
pub struct SeasonSummary {
    pub season_number: u32,
}

#[derive(Deserialize)]
pub struct CountryReleases {
    pub iso_3166_1: String,
    pub release_dates: Vec<Release>,
}

#[derive(Deserialize)]
pub struct Release {
    pub certification: Option<String>,
    #[serde(rename = "type")]
    pub kind: u8,
}

#[derive(Deserialize)]
pub struct ContentRating {
    pub iso_3166_1: String,
    pub rating: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
#[expect(clippy::struct_field_names, reason = "the names of TMDB")]
pub struct ExternalIds {
    pub imdb_id: Option<String>,
    pub tvdb_id: Option<u64>,
    pub wikidata_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Credits {
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
}

#[derive(Deserialize)]
pub struct Credit {
    pub id: u64,
    pub name: String,
    pub character: Option<String>,
    pub job: Option<String>,
    pub order: Option<u32>,
    pub profile_path: Option<String>,
    /// Only in `aggregate_credits`, the most frequent role first.
    #[serde(default)]
    pub roles: Vec<Role>,
}

#[derive(Deserialize)]
pub struct Role {
    pub character: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Translations {
    pub translations: Vec<Translation>,
}

#[derive(Deserialize)]
pub struct Translation {
    pub iso_639_1: String,
    pub data: TranslatedTexts,
}

#[derive(Deserialize)]
pub struct TranslatedTexts {
    #[serde(alias = "name")]
    pub title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Images {
    pub posters: Vec<Image>,
    pub backdrops: Vec<Image>,
    pub logos: Vec<Image>,
    pub stills: Vec<Image>,
}

#[derive(Deserialize)]
pub struct Image {
    pub file_path: String,
    pub iso_639_1: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(default)]
    pub vote_average: f32,
    #[serde(default)]
    pub vote_count: u32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Videos {
    pub results: Vec<Video>,
}

#[derive(Deserialize)]
pub struct Video {
    pub iso_639_1: Option<String>,
    pub name: String,
    pub key: String,
    pub site: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub official: bool,
}

#[derive(Deserialize)]
pub struct SeasonDetails {
    pub id: u64,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub poster_path: Option<String>,
    pub episodes: Vec<EpisodeDetails>,
    #[serde(default)]
    pub images: Images,
}

#[derive(Deserialize)]
pub struct EpisodeDetails {
    pub id: u64,
    pub episode_number: u32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<u32>,
    pub still_path: Option<String>,
    #[serde(default)]
    pub vote_average: f32,
    #[serde(default)]
    pub vote_count: u32,
    #[serde(default)]
    pub crew: Vec<Credit>,
    #[serde(default)]
    pub guest_stars: Vec<Credit>,
}

#[derive(Deserialize)]
pub struct CollectionDetails {
    pub id: u64,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub parts: Option<Vec<Item>>,
}

#[derive(Deserialize)]
pub struct EpisodeGroups {
    pub results: Vec<EpisodeGroup>,
}

#[derive(Deserialize)]
pub struct EpisodeGroup {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: u32,
    pub episode_count: u32,
}

/// Answer of `/tv/episode_group`.
#[derive(Deserialize)]
pub struct EpisodeGroupDetails {
    pub groups: Vec<GroupedSeason>,
}

#[derive(Deserialize)]
pub struct GroupedSeason {
    pub name: Option<String>,
    /// The number of the season; 0 for the specials.
    pub order: u32,
    pub episodes: Vec<GroupedEpisode>,
}

#[derive(Deserialize)]
pub struct GroupedEpisode {
    pub id: u64,
    /// The first one has 0.
    pub order: u32,
}
