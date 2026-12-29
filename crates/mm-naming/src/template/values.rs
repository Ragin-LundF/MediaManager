//! Values of the tokens for movies, seasons, episodes and music.

use std::path::Path;

use mm_domain::files::MediaFile;
use mm_domain::metadata::{ExternalId, Person, PersonRole, Provider, Rating};
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::music::{Album, Track};
use mm_domain::release::{Edition, MediaSource};
use mm_domain::tv::{Episode, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Season, Show, ShowStatus};

use super::{Token, Value, Values, media};
use crate::paths::{slashed, stem};

pub struct MovieValues<'a> {
    pub movie: &'a Movie,
    /// Name of the set and place in it, counted from 1.
    pub set: Option<(&'a str, Option<u32>)>,
    pub video: Option<&'a MediaFile>,
    pub edition: Option<&'a Edition>,
}

impl Values for MovieValues<'_> {
    fn value(&self, token: Token) -> Value {
        let (movie, data) = (self.movie, &self.movie.metadata);
        let set = self.set.map(|(name, _)| name).or(data.set.as_ref().map(|set| set.name.as_str()));
        let index = self.set.and_then(|(_, index)| index);
        let text = match token {
            Token::Genres => return Value::List(data.genres.clone()),
            Token::Tags => return Value::List(data.tags.clone()),
            Token::ProductionCompany => return Value::List(data.studios.clone()),
            Token::Directors => return names(&data.crew, PersonRole::Director),
            Token::Writers => return names(&data.crew, PersonRole::Writer),
            Token::Actors => return names(&data.cast, PersonRole::Actor),
            Token::Title => Some(data.title.clone()),
            Token::OriginalTitle => data.original_title.clone(),
            Token::OriginalFilename => movie.original_filename.as_deref().map(stem).map(str::to_owned),
            Token::SortTitle => data.sort_title.clone(),
            Token::TitleSortable => Some(sortable(&data.title)),
            Token::Year => data.year.map(|year| year.to_string()),
            Token::ReleaseDate => data.release_date.map(|date| date.to_string()),
            Token::Rating => rating(&data.ratings),
            Token::Certification => data.certification.as_ref().map(|certification| certification.value.clone()),
            Token::Language => data.spoken_languages.first().cloned(),
            Token::Edition => self.edition.map(Edition::as_str).map(str::to_owned),
            // A folder with several movies groups them.
            Token::Parent if movie.layout == MovieLayout::SharedFolder => Some(slashed(&movie.folder)),
            Token::Parent => movie.folder.parent().map(slashed),
            Token::Note => movie.user.note.clone(),
            Token::DecadeLong => data.year.map(|year| format!("{}-{}", year / 10 * 10, year / 10 * 10 + 9)),
            Token::DecadeShort => data.year.map(|year| format!("{}s", year / 10 * 10)),
            Token::MovieSet => set.map(str::to_owned),
            Token::MovieSetIndex => index.map(|index| index.to_string()),
            Token::MovieSetIndex2 => index.map(|index| format!("{index:02}")),
            Token::Imdb => id(&data.ids, &Provider::Imdb),
            Token::Tmdb => id(&data.ids, &Provider::Tmdb),
            _ => return media::value(token, self.video, &movie.files, movie.source),
        };
        Value::Text(text.unwrap_or_default())
    }
}

/// Values of a show, and of one of its seasons where that is known.
pub struct SeasonValues<'a> {
    pub show: &'a Show,
    pub season: Option<u32>,
    pub seasons: &'a [Season],
}

impl Values for SeasonValues<'_> {
    fn value(&self, token: Token) -> Value {
        let show = &self.show.metadata;
        let text = match token {
            Token::Parent => self.show.folder.parent().map(slashed),
            Token::ShowTitle => Some(show.title.clone()),
            Token::ShowOriginalTitle => show.original_title.clone(),
            Token::ShowTitleSortable => Some(sortable(&show.title)),
            Token::ShowYear => show.year.map(|year| year.to_string()),
            Token::ShowStatus => show.status.map(status_name).map(str::to_owned),
            Token::ShowImdb => id(&show.ids, &Provider::Imdb),
            Token::ShowTmdb => id(&show.ids, &Provider::Tmdb),
            Token::ShowTvdb => id(&show.ids, &Provider::Tvdb),
            Token::SeasonNr => self.season.map(|season| season.to_string()),
            Token::SeasonNr2 => self.season.map(|season| format!("{season:02}")),
            Token::SeasonName => {
                let season = self.seasons.iter().find(|season| Some(season.number) == self.season);
                season.map(|season| season.metadata.title.clone())
            }
            _ => None,
        };
        Value::Text(text.unwrap_or_default())
    }
}

/// Values of all episodes in one file.
pub struct EpisodeValues<'a> {
    pub season: SeasonValues<'a>,
    /// At least one, sorted by number.
    pub episodes: &'a [&'a Episode],
    pub video: Option<&'a MediaFile>,
}

impl EpisodeValues<'_> {
    fn numbers(&self, number: impl Fn(&EpisodeNumbers) -> Option<u32>) -> Vec<u32> {
        self.episodes.iter().filter_map(|episode| number(&episode.numbers)).collect()
    }

    fn joined(&self, text: impl Fn(&Episode) -> Option<String>) -> String {
        let mut texts: Vec<String> = self.episodes.iter().filter_map(|episode| text(episode)).collect();
        texts.retain(|text| !text.trim().is_empty());
        texts.dedup();
        texts.join(" - ")
    }

    fn source(&self) -> Option<MediaSource> {
        self.episodes.first().and_then(|episode| episode.source)
    }
}

impl Values for EpisodeValues<'_> {
    fn value(&self, token: Token) -> Value {
        let in_order =
            |order: EpisodeOrder| move |numbers: &EpisodeNumbers| numbers.in_order(order).map(|number| number.episode);
        let dvd = |numbers: &EpisodeNumbers| numbers.dvd.map(|EpisodeNumber { episode, .. }| episode);
        let order = self.season.show.order;
        let first = self.episodes.first();
        let text = match token {
            Token::EpisodeNr => return Value::Numbers(self.numbers(in_order(order)), 1),
            Token::EpisodeNr2 => return Value::Numbers(self.numbers(in_order(order)), 2),
            Token::EpisodeNrDvd => return Value::Numbers(self.numbers(dvd), 1),
            Token::EpisodeNrDvd2 => return Value::Numbers(self.numbers(dvd), 2),
            Token::AbsoluteNr => {
                let numbers = self.numbers(|numbers| numbers.absolute);
                Some(numbers.iter().map(u32::to_string).collect::<Vec<_>>().join("-"))
            }
            Token::Title => Some(self.joined(|episode| Some(episode.metadata.title.clone()))),
            Token::OriginalTitle => Some(self.joined(|episode| episode.metadata.original_title.clone())),
            Token::AiredDate => first.and_then(|episode| episode.metadata.first_aired).map(|date| date.to_string()),
            Token::OriginalFilename => {
                first.and_then(|episode| episode.original_filename.as_deref()).map(stem).map(str::to_owned)
            }
            _ => match self.season.value(token) {
                Value::Text(text) if text.is_empty() => {
                    let files = first.map_or_default(|episode| episode.files.as_slice());
                    return media::value(token, self.video, files, self.source());
                }
                value => return value,
            },
        };
        Value::Text(text.unwrap_or_default())
    }
}

pub struct ArtistValues<'a> {
    pub name: &'a str,
    /// The folders around that of the artist.
    pub parent: &'a Path,
}

impl Values for ArtistValues<'_> {
    fn value(&self, token: Token) -> Value {
        Value::Text(match token {
            Token::Parent => slashed(self.parent),
            Token::AlbumArtist => self.name.to_owned(),
            Token::AlbumArtistSortable => sortable(self.name),
            _ => String::new(),
        })
    }
}

pub struct AlbumValues<'a> {
    pub artist: &'a str,
    pub album: &'a Album,
}

impl Values for AlbumValues<'_> {
    fn value(&self, token: Token) -> Value {
        let data = &self.album.metadata;
        Value::Text(match token {
            Token::Genres => return Value::List(data.genres.clone()),
            Token::Album => data.title.clone(),
            Token::Year => data.year.map_or_default(|year| year.to_string()),
            _ => return ArtistValues { name: self.artist, parent: Path::new("") }.value(token),
        })
    }
}

pub struct TrackValues<'a> {
    pub album: AlbumValues<'a>,
    pub track: &'a Track,
    /// Only where nothing else tells the discs apart.
    pub disc: Option<u32>,
}

impl Values for TrackValues<'_> {
    fn value(&self, token: Token) -> Value {
        let (track, tags) = (self.track, &self.track.tags);
        let text = match token {
            Token::DiscNr => self.disc.map(|disc| disc.to_string()),
            Token::TrackNr => track.number.map(|number| number.to_string()),
            Token::TrackNr2 => track.number.map(|number| format!("{number:02}")),
            Token::Title => Some(track.title.clone()),
            Token::Artist => tags.artist.clone().or_else(|| Some(self.album.artist.to_owned())),
            _ => return self.album.value(token),
        };
        Value::Text(text.unwrap_or_default())
    }
}

/// Moves the article to the end: "Matrix, The".
fn sortable(title: &str) -> String {
    const ARTICLES: &[&str] = &["the", "a", "an", "der", "die", "das", "ein", "eine", "le", "la", "les"];
    match title.split_once(' ') {
        Some((article, rest)) if ARTICLES.iter().any(|known| article.eq_ignore_ascii_case(known)) => {
            format!("{}, {article}", rest.trim())
        }
        _ => title.to_owned(),
    }
}

/// On a scale of 10; IMDb first, else the first rating.
fn rating(ratings: &[Rating]) -> Option<String> {
    let rating = ratings.iter().find(|rating| rating.provider == Provider::Imdb).or(ratings.first())?;
    (rating.max > 0.0).then(|| format!("{:.1}", rating.value / rating.max * 10.0))
}

fn names(people: &[Person], role: PersonRole) -> Value {
    Value::List(people.iter().filter(|person| person.role == role).map(|person| person.name.clone()).collect())
}

fn id(ids: &[ExternalId], provider: &Provider) -> Option<String> {
    ids.iter().find(|id| id.provider == *provider).map(|id| id.value.clone())
}

fn status_name(status: ShowStatus) -> &'static str {
    match status {
        ShowStatus::Planned => "Planned",
        ShowStatus::Continuing => "Continuing",
        ShowStatus::Ended => "Ended",
        ShowStatus::Canceled => "Canceled",
    }
}
