//! Turns the answers of `TheTVDB` into domain types.

use std::collections::HashMap;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::languages::to_two_letters;
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Trailer};
use mm_domain::movies::MovieMetadata;
use mm_domain::scraped::{ScrapedEpisode, ScrapedMovie, ScrapedSeason, ScrapedShow, SearchResult};
use mm_domain::tv::{EpisodeMetadata, EpisodeNumber, EpisodeNumbers, SeasonMetadata, ShowMetadata, ShowStatus};

use super::answers::{Artwork, Character, ContentRating, Details, Episode, Hit, Name, RemoteId, Season, Translation};
use super::{languages, tvdb_id};
use crate::matching::Candidate;
use crate::provider::ScrapeLocale;
use crate::text::{date, filled, is_generic_name, year};
use crate::tmdb::certification;

const IMAGE_URL: &str = "https://artworks.thetvdb.com";
const MAX_CAST: usize = 40;

/// Two letters as in the settings, three as in the answers.
const COUNTRIES: [(&str, &str); 14] = [
    ("DE", "deu"),
    ("AT", "aut"),
    ("CH", "che"),
    ("GB", "gbr"),
    ("US", "usa"),
    ("FR", "fra"),
    ("ES", "esp"),
    ("IT", "ita"),
    ("NL", "nld"),
    ("SE", "swe"),
    ("DK", "dnk"),
    ("NO", "nor"),
    ("CA", "can"),
    ("AU", "aus"),
];

pub fn candidate(mut hit: Hit, locale: &ScrapeLocale) -> Candidate {
    let in_best = |texts: &mut HashMap<String, Option<String>>| {
        languages(locale).iter().find_map(|language| filled(texts.remove(language)?))
    };
    let title = in_best(&mut hit.translations);
    let overview = in_best(&mut hit.overviews).or(filled(hit.overview));
    let original_title = filled(hit.name);
    Candidate {
        runtime_minutes: None,
        alternative_titles: hit.aliases.into_iter().chain(hit.translations.into_values().flatten()).collect(),
        result: SearchResult {
            id: ExternalId { provider: Provider::Tvdb, value: hit.tvdb_id },
            title: title.or_else(|| original_title.clone()).unwrap_or_default(),
            original_title,
            year: hit.year.and_then(|year| year.parse().ok()),
            overview,
            poster_url: image_url(hit.image_url),
            score: 0.0,
            reasons: Vec::new(),
            music: None,
        },
    }
}

/// For an id the user typed.
pub fn result(details: &Details, locale: &ScrapeLocale) -> SearchResult {
    let texts = Texts::of(details, locale);
    SearchResult {
        id: tvdb_id(details.id),
        title: texts.title,
        original_title: texts.original_title,
        year: details.year.as_ref().and_then(|year| year.parse().ok()),
        overview: texts.plot,
        poster_url: image_url(details.image.clone()),
        score: 1.0,
        reasons: Vec::new(),
        music: None,
    }
}

pub fn movie(details: Details, locale: &ScrapeLocale) -> ScrapedMovie {
    let texts = Texts::of(&details, locale);
    let release_date = date(details.first_release.as_ref().and_then(|release| release.date.as_deref()));
    ScrapedMovie {
        artwork: artwork(&details, None, locale),
        metadata: MovieMetadata {
            title: texts.title,
            original_title: texts.original_title,
            tagline: texts.tagline,
            plot: texts.plot,
            year: details.year.and_then(|year| year.parse().ok()).or(year(release_date)),
            release_date,
            runtime_minutes: details.runtime.filter(|minutes| *minutes > 0),
            certification: age_rating(details.content_ratings, &locale.certification_country),
            genres: names(details.genres),
            studios: names(details.studios),
            ids: ids(details.id, details.remote_ids),
            trailers: trailers(details.trailers, locale),
            crew: crew(&details.characters),
            cast: cast(details.characters),
            ..MovieMetadata::default()
        },
    }
}

pub fn show(details: Details, episodes: Vec<Episode>, locale: &ScrapeLocale) -> ScrapedShow {
    let texts = Texts::of(&details, locale);
    let artwork_of_show = artwork(&details, None, locale);
    let seasons = seasons(&details, locale);
    let first_aired = date(details.first_aired.as_deref());
    let status = details.status.and_then(|status| status.name).and_then(|status| match status.as_str() {
        "Continuing" => Some(ShowStatus::Continuing),
        "Ended" => Some(ShowStatus::Ended),
        "Upcoming" => Some(ShowStatus::Planned),
        _ => None,
    });
    ScrapedShow {
        artwork: artwork_of_show,
        seasons,
        episodes: episodes.into_iter().map(episode).collect(),
        metadata: ShowMetadata {
            title: texts.title,
            original_title: texts.original_title,
            tagline: texts.tagline,
            plot: texts.plot,
            year: details.year.and_then(|year| year.parse().ok()).or(year(first_aired)),
            first_aired,
            ended: date(details.last_aired.as_deref()).filter(|_| status == Some(ShowStatus::Ended)),
            status,
            runtime_minutes: details.average_runtime.filter(|minutes| *minutes > 0),
            certification: age_rating(details.content_ratings, &locale.certification_country),
            genres: names(details.genres),
            studios: names(details.original_network),
            ids: ids(details.id, details.remote_ids),
            trailers: trailers(details.trailers, locale),
            crew: crew(&details.characters),
            cast: cast(details.characters),
            ..ShowMetadata::default()
        },
    }
}

/// `TheTVDB` also lists the seasons of other orders.
fn seasons(details: &Details, locale: &ScrapeLocale) -> Vec<ScrapedSeason> {
    let is_aired = |season: &&Season| {
        season.order.as_ref().and_then(|order| order.name.as_deref()).is_none_or(|order| order == "official")
    };
    let seasons = details.seasons.iter().filter(is_aired).map(|season| {
        let mut artwork = artwork(details, Some(season.id), locale);
        if !artwork.iter().any(|image| image.kind == ArtworkKind::Poster) {
            artwork.extend(single_image(ArtworkKind::Poster, season.image.clone()));
        }
        let own_name = filled(season.name.clone()).filter(|name| !is_generic_name(name, season.number));
        ScrapedSeason {
            number: season.number,
            metadata: SeasonMetadata {
                title: own_name.filter(|_| season.number != 0).unwrap_or_default(),
                ids: vec![tvdb_id(season.id)],
                ..SeasonMetadata::default()
            },
            artwork,
        }
    });
    seasons.collect()
}

fn episode(episode: Episode) -> ScrapedEpisode {
    let aired = episode.season_number.zip(episode.number).map(|(season, episode)| EpisodeNumber { season, episode });
    ScrapedEpisode {
        numbers: EpisodeNumbers {
            aired,
            absolute: episode.absolute_number.filter(|number| *number > 0),
            ..EpisodeNumbers::default()
        },
        metadata: EpisodeMetadata {
            title: filled(episode.name).unwrap_or_default(),
            plot: filled(episode.overview),
            first_aired: date(episode.aired.as_deref()),
            runtime_minutes: episode.runtime.filter(|minutes| *minutes > 0),
            ids: vec![tvdb_id(episode.id)],
            ..EpisodeMetadata::default()
        },
        artwork: still(episode.image),
    }
}

pub fn still(image: Option<String>) -> Vec<ArtworkCandidate> {
    single_image(ArtworkKind::Thumb, image).into_iter().collect()
}

struct Texts {
    title: String,
    original_title: Option<String>,
    tagline: Option<String>,
    plot: Option<String>,
}

impl Texts {
    fn of(details: &Details, locale: &ScrapeLocale) -> Self {
        let languages = languages(locale);
        let find = |list: &[Translation], text: fn(&Translation) -> &Option<String>| {
            let in_language = |language: &String| {
                let mut entries = list.iter().filter(|entry| entry.language.as_ref() == Some(language));
                entries.find_map(|entry| filled(text(entry).clone()).filter(|_| entry.is_alias != Some(true)))
            };
            languages.iter().find_map(in_language)
        };
        let original_title = filled(details.name.clone());
        let names = &details.translations.name_translations;
        Self {
            title: find(names, |entry| &entry.name).or_else(|| original_title.clone()).unwrap_or_default(),
            original_title,
            tagline: find(names, |entry| &entry.tagline),
            plot: find(&details.translations.overview_translations, |entry| &entry.overview),
        }
    }
}

/// The images of the show or movie, or those of one season, in order of preference per kind.
fn artwork(details: &Details, season: Option<u64>, locale: &ScrapeLocale) -> Vec<ArtworkCandidate> {
    let mut images: Vec<(f64, ArtworkCandidate)> = details
        .artworks
        .iter()
        .filter_map(|image| {
            let (is_season, kind) = kind_of(image.kind?)?;
            let is_wanted = if is_season { season.is_some() && image.season_id == season } else { season.is_none() };
            Some((image.score.unwrap_or(0.0), new_image(kind, image).filter(|_| is_wanted)?))
        })
        .collect();
    let rank = |image: &ArtworkCandidate| locale.rank(image.language.as_deref());
    images.retain(|(_, image)| rank(image) < 3);
    images.sort_by(|(score_a, a), (score_b, b)| rank(a).cmp(&rank(b)).then(score_b.total_cmp(score_a)));
    let mut images: Vec<ArtworkCandidate> = images.into_iter().map(|(_, image)| image).collect();
    // The main image is named without any details.
    if season.is_none() && !images.iter().any(|image| image.kind == ArtworkKind::Poster) {
        images.extend(single_image(ArtworkKind::Poster, details.image.clone()));
    }
    images
}

/// The numbers of `/artwork/types`: whether it is of a season, and the kind.
fn kind_of(number: u32) -> Option<(bool, ArtworkKind)> {
    Some(match number {
        1 | 16 => (false, ArtworkKind::Banner),
        2 | 14 => (false, ArtworkKind::Poster),
        3 | 15 => (false, ArtworkKind::Fanart),
        22 | 24 => (false, ArtworkKind::Clearart),
        23 | 25 => (false, ArtworkKind::Clearlogo),
        7 => (true, ArtworkKind::Poster),
        _ => return None,
    })
}

fn new_image(kind: ArtworkKind, image: &Artwork) -> Option<ArtworkCandidate> {
    Some(ArtworkCandidate {
        preview_url: image_url(image.thumbnail.clone()),
        width: image.width,
        height: image.height,
        language: filled(image.language.clone()).map(|language| to_two_letters(&language)),
        ..single_image(kind, image.image.clone())?
    })
}

fn single_image(kind: ArtworkKind, url: Option<String>) -> Option<ArtworkCandidate> {
    Some(ArtworkCandidate {
        kind,
        provider: Provider::Tvdb,
        url: image_url(url)?,
        preview_url: None,
        width: None,
        height: None,
        language: None,
        votes: 0,
    })
}

/// Some addresses lack the host, others the file.
fn image_url(url: Option<String>) -> Option<String> {
    let url = filled(url).filter(|url| !url.ends_with('/'))?;
    Some(if url.starts_with('/') { format!("{IMAGE_URL}{url}") } else { url }).filter(|url| url.starts_with("https://"))
}

fn ids(id: u64, others: Vec<RemoteId>) -> Vec<ExternalId> {
    let mut ids = vec![tvdb_id(id)];
    for other in others {
        let provider = match other.source_name.as_deref() {
            Some("IMDB") => Provider::Imdb,
            Some("TheMovieDB.com") => Provider::Tmdb,
            _ => continue,
        };
        if !other.id.trim().is_empty() && ids.iter().all(|known| known.provider != provider) {
            ids.push(ExternalId { provider, value: other.id.trim().to_owned() });
        }
    }
    ids
}

fn names(names: impl IntoIterator<Item = Name>) -> Vec<String> {
    names.into_iter().filter_map(|name| filled(name.name)).collect()
}

fn age_rating(ratings: Vec<ContentRating>, country: &str) -> Option<Certification> {
    let (_, long) = COUNTRIES.iter().find(|(short, _)| *short == country)?;
    let mut ratings = ratings.into_iter().filter(|rating| rating.country.as_deref() == Some(long));
    Some(certification(country, &ratings.find_map(|rating| filled(rating.name))?))
}

/// Trailers in the requested language first.
fn trailers(mut trailers: Vec<super::answers::Trailer>, locale: &ScrapeLocale) -> Vec<Trailer> {
    let wanted = languages(locale);
    trailers.sort_by_key(|trailer| trailer.language.as_ref() != wanted.first());
    let trailers = trailers.into_iter().filter_map(|trailer| {
        let url = filled(trailer.url).filter(|url| url.starts_with("https://"))?;
        Some(Trailer { name: filled(trailer.name).unwrap_or_default(), url })
    });
    trailers.collect()
}

fn cast(mut characters: Vec<Character>) -> Vec<Person> {
    characters.retain(|character| character.people_type.as_deref() == Some("Actor"));
    characters.sort_by_key(|character| character.sort.unwrap_or(i64::MAX));
    let actors = characters.into_iter().filter_map(|character| {
        let role = filled(character.name.clone());
        Some(Person { character: role, ..person(&character, PersonRole::Actor)? })
    });
    actors.take(MAX_CAST).collect()
}

fn crew(characters: &[Character]) -> Vec<Person> {
    let crew = characters.iter().filter_map(|character| {
        let role = match character.people_type.as_deref()? {
            "Director" => PersonRole::Director,
            "Writer" => PersonRole::Writer,
            "Creator" => PersonRole::Creator,
            "Producer" | "Executive Producer" => PersonRole::Producer,
            _ => return None,
        };
        person(character, role)
    });
    crew.collect()
}

fn person(character: &Character, role: PersonRole) -> Option<Person> {
    Some(Person {
        name: filled(character.person_name.clone())?,
        role,
        character: None,
        image_url: image_url(character.person_image.clone()),
        ids: Vec::new(),
    })
}
