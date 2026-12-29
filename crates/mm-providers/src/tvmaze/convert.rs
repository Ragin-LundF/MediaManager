//! Turns `TVmaze`'s answers into domain types.

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Person, PersonRole, Provider, Rating};
use mm_domain::scraped::{ScrapedEpisode, ScrapedSeason, ScrapedShow, SearchResult};
use mm_domain::tv::{EpisodeMetadata, EpisodeNumber, EpisodeNumbers, SeasonMetadata, ShowMetadata, ShowStatus};

use super::answers::{self, Aka, Episode, Image, ImageUrls, Season, Show};
use crate::matching::Candidate;
use crate::provider::ScrapeLocale;
use crate::text::{date, filled, plain_text, year};

pub fn candidate(show: Show) -> Candidate {
    Candidate {
        runtime_minutes: show.runtime.or(show.average_runtime),
        alternative_titles: Vec::new(),
        result: SearchResult {
            id: id(show.id),
            title: show.name,
            original_title: None,
            year: year(date(show.premiered.as_deref())),
            overview: summary(show.summary),
            poster_url: show.image.and_then(|image| image.medium.or(image.original)),
            score: 0.0,
            reasons: Vec::new(),
            music: None,
        },
    }
}

pub fn show(show: Show, episodes: Vec<Episode>, locale: &ScrapeLocale) -> ScrapedShow {
    let first_aired = date(show.premiered.as_deref());
    let channel = show.network.or(show.web_channel);
    let translated_title = title_in(&show.embedded.akas, &locale.language);
    let mut ids = vec![id(show.id)];
    ids.extend(show.externals.imdb.map(|value| ExternalId { provider: Provider::Imdb, value }));
    ids.extend(show.externals.thetvdb.map(|id| ExternalId { provider: Provider::Tvdb, value: id.to_string() }));
    let mut artwork = artwork(show.embedded.images);
    if !artwork.iter().any(|image| image.kind == ArtworkKind::Poster) {
        artwork.extend(single_image(ArtworkKind::Poster, show.image));
    }
    ScrapedShow {
        metadata: ShowMetadata {
            title: translated_title.unwrap_or_else(|| show.name.clone()),
            original_title: Some(show.name),
            plot: summary(show.summary),
            year: year(first_aired),
            first_aired,
            ended: date(show.ended.as_deref()),
            status: show.status.as_deref().and_then(status),
            runtime_minutes: show.runtime.or(show.average_runtime),
            genres: show.genres,
            countries: channel.iter().filter_map(|channel| Some(channel.country.as_ref()?.code.clone())).collect(),
            studios: channel.into_iter().map(|channel| channel.name).collect(),
            ratings: ratings(&show.rating),
            ids,
            cast: show.embedded.cast.into_iter().map(cast_member).collect(),
            crew: show.embedded.crew.into_iter().filter_map(crew_member).collect(),
            ..Default::default()
        },
        artwork,
        seasons: show.embedded.seasons.into_iter().map(season).collect(),
        episodes: episodes.into_iter().map(episode).collect(),
    }
}

/// `TVmaze` knows countries, not languages. Taking the country with the code of the language is right for most
/// languages of Europe ("de", "fr", "es", "it", ...) and finds nothing for the others.
fn title_in(akas: &[Aka], language: &str) -> Option<String> {
    let is_country =
        |aka: &&Aka| aka.country.as_ref().is_some_and(|country| country.code.eq_ignore_ascii_case(language));
    akas.iter().find(is_country).map(|aka| aka.name.clone())
}

fn status(status: &str) -> Option<ShowStatus> {
    match status {
        "Running" | "To Be Determined" => Some(ShowStatus::Continuing),
        "In Development" => Some(ShowStatus::Planned),
        "Ended" => Some(ShowStatus::Ended),
        _ => None,
    }
}

fn cast_member(member: answers::CastMember) -> Person {
    Person { character: filled(member.character.name), ..person(member.person, PersonRole::Actor) }
}

fn crew_member(member: answers::CrewMember) -> Option<Person> {
    let role = match member.job.as_str() {
        "Creator" | "Developer" => PersonRole::Creator,
        "Executive Producer" | "Producer" => PersonRole::Producer,
        "Music" => PersonRole::Composer,
        _ => return None,
    };
    Some(person(member.person, role))
}

fn person(person: answers::Person, role: PersonRole) -> Person {
    Person {
        name: person.name,
        role,
        character: None,
        image_url: person.image.and_then(|image| image.original),
        ids: vec![id(person.id)],
    }
}

fn season(season: Season) -> ScrapedSeason {
    ScrapedSeason {
        number: season.number,
        metadata: SeasonMetadata {
            title: filled(season.name).unwrap_or_default(),
            plot: summary(season.summary),
            first_aired: date(season.premiere_date.as_deref()),
            ids: vec![id(season.id)],
        },
        artwork: single_image(ArtworkKind::Poster, season.image),
    }
}

/// `TVmaze` does not number specials. They stay without a number, so a file can only match them by air date;
/// counting them here would give other numbers than the usual ones.
fn episode(episode: Episode) -> ScrapedEpisode {
    let aired = episode.number.map(|number| EpisodeNumber { season: episode.season, episode: number });
    ScrapedEpisode {
        numbers: EpisodeNumbers { aired, ..Default::default() },
        metadata: EpisodeMetadata {
            title: filled(episode.name).unwrap_or_default(),
            plot: summary(episode.summary),
            first_aired: date(episode.airdate.as_deref()),
            runtime_minutes: episode.runtime,
            ratings: ratings(&episode.rating),
            ids: vec![id(episode.id)],
            ..Default::default()
        },
        artwork: single_image(ArtworkKind::Thumb, episode.image),
    }
}

/// The main image of the show comes first.
pub fn artwork(mut images: Vec<Image>) -> Vec<ArtworkCandidate> {
    images.sort_by_key(|image| !image.main);
    images.into_iter().filter_map(artwork_image).collect()
}

fn artwork_image(image: Image) -> Option<ArtworkCandidate> {
    let kind = match image.kind.as_deref()? {
        "poster" => ArtworkKind::Poster,
        "banner" => ArtworkKind::Banner,
        "background" => ArtworkKind::Fanart,
        "typography" => ArtworkKind::Clearlogo,
        _ => return None,
    };
    let original = image.resolutions.original;
    Some(ArtworkCandidate {
        width: original.width,
        height: original.height,
        ..new_image(kind, original.url, image.resolutions.medium.map(|medium| medium.url))
    })
}

pub fn single_image(kind: ArtworkKind, image: Option<ImageUrls>) -> Vec<ArtworkCandidate> {
    let candidate = image.and_then(|image| Some(new_image(kind, image.original?, image.medium)));
    candidate.into_iter().collect()
}

fn new_image(kind: ArtworkKind, url: String, preview_url: Option<String>) -> ArtworkCandidate {
    ArtworkCandidate {
        kind,
        provider: Provider::Tvmaze,
        url,
        preview_url,
        width: None,
        height: None,
        language: None,
        votes: 0,
    }
}

/// `TVmaze` does not tell the number of votes.
fn ratings(rating: &answers::Rating) -> Vec<Rating> {
    let average = rating.average.into_iter();
    average.map(|value| Rating { provider: Provider::Tvmaze, value, max: 10.0, votes: 0 }).collect()
}

fn summary(html: Option<String>) -> Option<String> {
    filled(html.map(|html| plain_text(&html)))
}

fn id(id: u64) -> ExternalId {
    ExternalId { provider: Provider::Tvmaze, value: id.to_string() }
}
