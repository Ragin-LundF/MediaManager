//! Turns TMDB's image lists into artwork candidates.

use std::path::Path;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::Provider;

use super::answers::{Image, Images};
use crate::provider::ScrapeLocale;

const IMAGE_URL: &str = "https://image.tmdb.org/t/p";
const ORIGINAL: &str = "original";
const POSTER_PREVIEW: &str = "w342";
const WIDE_PREVIEW: &str = "w300";
const PERSON_SIZE: &str = "h632";

fn url(size: &str, path: &str) -> String {
    format!("{IMAGE_URL}/{size}{path}")
}

pub fn poster_preview(path: &str) -> String {
    url(POSTER_PREVIEW, path)
}

pub fn person_image(path: &str) -> String {
    url(PERSON_SIZE, path)
}

/// All images in order of preference. The main images fill in for a kind without any, as TMDB lists only images
/// in the requested languages.
pub fn candidates(
    images: Images,
    main_poster: Option<&str>,
    main_backdrop: Option<&str>,
    locale: &ScrapeLocale,
) -> Vec<ArtworkCandidate> {
    let mut sorted = images;
    for list in [&mut sorted.posters, &mut sorted.backdrops, &mut sorted.logos, &mut sorted.stills] {
        sort(list, locale);
    }
    let mut found = Vec::new();
    for poster in &sorted.posters {
        found.push(candidate(ArtworkKind::Poster, poster));
        if poster.iso_639_1.is_none() {
            found.push(candidate(ArtworkKind::Keyart, poster));
        }
    }
    for backdrop in &sorted.backdrops {
        // A backdrop with a language has the title in it.
        let kind = if backdrop.iso_639_1.is_some() { ArtworkKind::Landscape } else { ArtworkKind::Fanart };
        found.push(candidate(kind, backdrop));
    }
    // Some logos are vector files, which no media server shows.
    let logos = sorted.logos.iter().filter(|logo| !is_vector(&logo.file_path));
    found.extend(logos.map(|logo| candidate(ArtworkKind::Clearlogo, logo)));
    found.extend(sorted.stills.iter().map(|still| candidate(ArtworkKind::Thumb, still)));

    for (kind, path) in [(ArtworkKind::Poster, main_poster), (ArtworkKind::Fanart, main_backdrop)] {
        if let Some(path) = path
            && !found.iter().any(|candidate| candidate.kind == kind)
        {
            found.push(main_image(kind, path));
        }
    }
    found
}

/// An image TMDB names without any details.
pub fn main_image(kind: ArtworkKind, path: &str) -> ArtworkCandidate {
    let image = Image {
        file_path: path.to_owned(),
        iso_639_1: None,
        width: None,
        height: None,
        vote_average: 0.0,
        vote_count: 0,
    };
    candidate(kind, &image)
}

fn candidate(kind: ArtworkKind, image: &Image) -> ArtworkCandidate {
    let preview = if matches!(kind, ArtworkKind::Poster | ArtworkKind::Keyart) { POSTER_PREVIEW } else { WIDE_PREVIEW };
    ArtworkCandidate {
        kind,
        provider: Provider::Tmdb,
        url: url(ORIGINAL, &image.file_path),
        preview_url: Some(url(preview, &image.file_path)),
        width: image.width,
        height: image.height,
        language: image.iso_639_1.clone(),
        votes: image.vote_count,
    }
}

fn is_vector(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

fn sort(images: &mut [Image], locale: &ScrapeLocale) {
    let language_rank = |image: &Image| match image.iso_639_1.as_deref() {
        Some(language) if language == locale.language => 0,
        Some(language) if language == locale.fallback_language => 1,
        None => 2,
        Some(_) => 3,
    };
    images.sort_by(|left, right| {
        language_rank(left)
            .cmp(&language_rank(right))
            .then(right.vote_average.total_cmp(&left.vote_average))
            .then(right.vote_count.cmp(&left.vote_count))
    });
}
