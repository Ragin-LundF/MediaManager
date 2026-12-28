//! Titles, plots and other values that depend on language or country.

use mm_domain::metadata::{Certification, ExternalId, Provider, Rating, Trailer};

use super::answers::{Details, ExternalIds, Translation, Translations, Video};
use super::tmdb_id;
use crate::provider::ScrapeLocale;
use crate::text::filled;

/// The texts of a movie or show, each in the best language there is.
pub struct Texts {
    pub title: String,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
}

impl Texts {
    /// Takes the texts out of `details`.
    pub fn take(details: &mut Details, locale: &ScrapeLocale) -> Self {
        let translations = std::mem::take(&mut details.translations);
        let original_title = filled(details.original_title.take());
        let mut title = filled(details.title.take());
        // TMDB answers with the original title when there is none in the requested language.
        let is_untranslated =
            title == original_title && details.original_language.as_deref() != Some(locale.language.as_str());
        if title.is_none() || is_untranslated {
            title = translated(&translations, locale, |entry| entry.data.title.as_ref()).or(title);
        }
        Self {
            title: title.or_else(|| original_title.clone()).unwrap_or_default(),
            original_title,
            overview: filled(details.overview.take())
                .or_else(|| translated(&translations, locale, |entry| entry.data.overview.as_ref())),
            tagline: filled(details.tagline.take())
                .or_else(|| translated(&translations, locale, |entry| entry.data.tagline.as_ref())),
        }
    }
}

/// The first text there is in the fallback language; a language can have an entry per country.
fn translated(
    translations: &Translations,
    locale: &ScrapeLocale,
    text: impl Fn(&Translation) -> Option<&String>,
) -> Option<String> {
    let fallback = translations.translations.iter().filter(|entry| entry.iso_639_1 == locale.fallback_language);
    fallback.map(|entry| filled(text(entry).cloned())).find_map(|text| text)
}

pub fn certification(country: &str, value: &str) -> Certification {
    // TMDB stores the German ones as bare numbers.
    let is_number = value.bytes().all(|byte| byte.is_ascii_digit());
    let value = if country == "DE" && is_number { format!("FSK {value}") } else { value.to_owned() };
    Certification { country: Some(country.to_owned()), value }
}

/// Nobody has voted when the average is 0.
pub fn ratings(average: f32, votes: u32) -> Vec<Rating> {
    if votes == 0 {
        return Vec::new();
    }
    vec![Rating { provider: Provider::Tmdb, value: average, max: 10.0, votes }]
}

pub fn ids(id: u64, others: ExternalIds) -> Vec<ExternalId> {
    let mut ids = vec![tmdb_id(id)];
    let others = [
        (Provider::Imdb, others.imdb_id),
        (Provider::Tvdb, others.tvdb_id.map(|id| id.to_string())),
        (Provider::Wikidata, others.wikidata_id),
    ];
    let known = others.into_iter().filter_map(|(provider, value)| Some(ExternalId { provider, value: filled(value)? }));
    ids.extend(known);
    ids
}

/// Trailers in the requested language first, official ones before others.
pub fn trailers(videos: Vec<Video>, locale: &ScrapeLocale) -> Vec<Trailer> {
    let mut trailers: Vec<Video> = videos.into_iter().filter(|video| video.kind == "Trailer").collect();
    trailers.sort_by_key(|video| (video.iso_639_1.as_deref() != Some(locale.language.as_str()), !video.official));
    trailers.into_iter().filter_map(|video| Some(Trailer { url: video_url(&video)?, name: video.name })).collect()
}

fn video_url(video: &Video) -> Option<String> {
    let is_plain = video.key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !is_plain || video.key.is_empty() {
        return None;
    }
    match video.site.as_str() {
        "YouTube" => Some(format!("https://www.youtube.com/watch?v={}", video.key)),
        "Vimeo" => Some(format!("https://vimeo.com/{}", video.key)),
        _ => None,
    }
}
