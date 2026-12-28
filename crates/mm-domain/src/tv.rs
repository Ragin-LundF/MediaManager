//! TV shows, seasons and episodes.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::Date;

use crate::files::MediaFile;
use crate::ids::{EpisodeId, LibraryId, RootId, SeasonId, ShowId, Timestamp};
use crate::locks::{LockableField, LockedFields};
use crate::metadata::{Certification, ExternalId, Person, Provider, Rating, Trailer, UserState};
use crate::release::MediaSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowStatus {
    Planned,
    Continuing,
    Ended,
    Canceled,
}

/// Which numbering a show uses for display and file names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeOrder {
    #[default]
    Aired,
    Dvd,
    Absolute,
    /// The [`AlternativeOrder`] of the show.
    Alternative,
}

/// What an order a provider offers is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderKind {
    Aired,
    Absolute,
    Dvd,
    Digital,
    StoryArc,
    Production,
    Tv,
    Alternate,
    Regional,
}

/// An order of the episodes besides the usual one, e.g. an episode group at TMDB or a season type at TheTVDB.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AlternativeOrder {
    pub provider: Provider,
    /// Of the order, at the provider.
    pub id: String,
    pub name: String,
    pub kind: OrderKind,
}

/// Season 0 holds the specials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EpisodeNumber {
    pub season: u32,
    pub episode: u32,
}

/// The numbers of one episode in every order. All are empty for a file whose name has no number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpisodeNumbers {
    pub aired: Option<EpisodeNumber>,
    pub dvd: Option<EpisodeNumber>,
    pub absolute: Option<u32>,
    /// In the alternative order of the show, if it has one.
    pub alternative: Option<EpisodeNumber>,
    /// Where a special is shown among the regular episodes.
    pub display: Option<EpisodeNumber>,
}

impl EpisodeNumbers {
    /// The number in `order`, or the next best one when it is unknown. Absolute numbers count as season 1. There is no
    /// next best one for an alternative order: it would be the number of another episode there.
    #[must_use]
    pub fn in_order(&self, order: EpisodeOrder) -> Option<EpisodeNumber> {
        let absolute = self.absolute.map(|episode| EpisodeNumber { season: 1, episode });
        match order {
            EpisodeOrder::Aired => self.aired.or(absolute),
            EpisodeOrder::Dvd => self.dvd.or(self.aired).or(absolute),
            EpisodeOrder::Absolute => absolute.or(self.aired),
            EpisodeOrder::Alternative => self.alternative,
        }
    }

    /// Makes `number` the one in `order`.
    pub fn set(&mut self, order: EpisodeOrder, number: EpisodeNumber) {
        match order {
            EpisodeOrder::Aired => self.aired = Some(number),
            EpisodeOrder::Dvd => self.dvd = Some(number),
            EpisodeOrder::Absolute if number.season == 1 => self.absolute = Some(number.episode),
            EpisodeOrder::Absolute => (self.absolute, self.aired) = (None, Some(number)),
            EpisodeOrder::Alternative => self.alternative = Some(number),
        }
    }
}

/// Everything a provider or an NFO file can say about a show.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShowMetadata {
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub tagline: Option<String>,
    pub plot: Option<String>,
    /// A short plot.
    pub outline: Option<String>,
    pub year: Option<u16>,
    pub first_aired: Option<Date>,
    /// Air date of the last episode of an ended show.
    pub ended: Option<Date>,
    pub status: Option<ShowStatus>,
    pub runtime_minutes: Option<u32>,
    pub certification: Option<Certification>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    /// Networks and production companies.
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub ratings: Vec<Rating>,
    pub ids: Vec<ExternalId>,
    pub cast: Vec<Person>,
    pub crew: Vec<Person>,
    pub trailers: Vec<Trailer>,
}

impl ShowMetadata {
    /// Takes over scraped data. Locked fields and fields the provider does not know stay as they are. When an id shows
    /// that this is another title, unlocked fields of the old one are cleared, except for the tags.
    pub fn merge(&mut self, scraped: Self, locked: &LockedFields) {
        use LockableField as F;
        let merge = locked.merging(&self.ids, &scraped.ids);
        merge.title(&mut self.title, scraped.title);
        merge.value(F::OriginalTitle, &mut self.original_title, scraped.original_title);
        merge.value(F::SortTitle, &mut self.sort_title, scraped.sort_title);
        merge.value(F::Tagline, &mut self.tagline, scraped.tagline);
        merge.value(F::Plot, &mut self.plot, scraped.plot);
        merge.value(F::Plot, &mut self.outline, scraped.outline);
        merge.value(F::ReleaseDate, &mut self.year, scraped.year);
        merge.value(F::ReleaseDate, &mut self.first_aired, scraped.first_aired);
        merge.value(F::ReleaseDate, &mut self.ended, scraped.ended);
        merge.value(F::Status, &mut self.status, scraped.status);
        merge.value(F::Runtime, &mut self.runtime_minutes, scraped.runtime_minutes);
        merge.value(F::Certification, &mut self.certification, scraped.certification);
        merge.list(F::Genres, &mut self.genres, scraped.genres);
        merge.tags(&mut self.tags, scraped.tags);
        merge.list(F::Studios, &mut self.studios, scraped.studios);
        merge.list(F::Countries, &mut self.countries, scraped.countries);
        merge.ratings(&mut self.ratings, scraped.ratings);
        merge.ids(&mut self.ids, scraped.ids);
        merge.list(F::Cast, &mut self.cast, scraped.cast);
        merge.list(F::Crew, &mut self.crew, scraped.crew);
        merge.list(F::Trailers, &mut self.trailers, scraped.trailers);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SeasonMetadata {
    /// Empty when the season has no name of its own.
    pub title: String,
    pub plot: Option<String>,
    pub first_aired: Option<Date>,
    pub ids: Vec<ExternalId>,
}

impl SeasonMetadata {
    /// Takes over scraped data. Locked fields and fields the provider does not know stay as they are. When an id shows
    /// that this is another title, unlocked fields of the old one are cleared, except for the tags.
    pub fn merge(&mut self, scraped: Self, locked: &LockedFields) {
        use LockableField as F;
        let merge = locked.merging(&self.ids, &scraped.ids);
        merge.title(&mut self.title, scraped.title);
        merge.value(F::Plot, &mut self.plot, scraped.plot);
        merge.value(F::ReleaseDate, &mut self.first_aired, scraped.first_aired);
        merge.ids(&mut self.ids, scraped.ids);
    }
}

/// Everything a provider or an NFO file can say about an episode, except its numbers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpisodeMetadata {
    pub title: String,
    pub original_title: Option<String>,
    pub plot: Option<String>,
    /// A short plot.
    pub outline: Option<String>,
    pub first_aired: Option<Date>,
    pub runtime_minutes: Option<u32>,
    pub tags: Vec<String>,
    pub ratings: Vec<Rating>,
    pub ids: Vec<ExternalId>,
    /// Guest stars; the regular cast belongs to the show.
    pub cast: Vec<Person>,
    pub crew: Vec<Person>,
}

impl EpisodeMetadata {
    /// Takes over scraped data. Locked fields and fields the provider does not know stay as they are. When an id shows
    /// that this is another title, unlocked fields of the old one are cleared, except for the tags.
    pub fn merge(&mut self, scraped: Self, locked: &LockedFields) {
        use LockableField as F;
        let merge = locked.merging(&self.ids, &scraped.ids);
        merge.title(&mut self.title, scraped.title);
        merge.value(F::OriginalTitle, &mut self.original_title, scraped.original_title);
        merge.value(F::Plot, &mut self.plot, scraped.plot);
        merge.value(F::Plot, &mut self.outline, scraped.outline);
        merge.value(F::ReleaseDate, &mut self.first_aired, scraped.first_aired);
        merge.value(F::Runtime, &mut self.runtime_minutes, scraped.runtime_minutes);
        merge.tags(&mut self.tags, scraped.tags);
        merge.ratings(&mut self.ratings, scraped.ratings);
        merge.ids(&mut self.ids, scraped.ids);
        merge.list(F::Cast, &mut self.cast, scraped.cast);
        merge.list(F::Crew, &mut self.crew, scraped.crew);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Show {
    pub id: ShowId,
    pub library_id: LibraryId,
    pub root_id: RootId,
    /// Relative to the root.
    pub folder: PathBuf,
    pub metadata: ShowMetadata,
    pub locked: LockedFields,
    pub order: EpisodeOrder,
    /// Which one `order` means when it is [`EpisodeOrder::Alternative`]; else `None`.
    pub alternative: Option<AlternativeOrder>,
    /// 0 to 10.
    pub user_rating: Option<f32>,
    pub note: Option<String>,
    pub added: Timestamp,
    /// Files of the show itself, e.g. `tvshow.nfo` and `poster.jpg`.
    pub files: Vec<MediaFile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Season {
    pub id: SeasonId,
    pub show_id: ShowId,
    /// 0 for the specials.
    pub number: u32,
    pub metadata: SeasonMetadata,
    pub locked: LockedFields,
    pub files: Vec<MediaFile>,
}

/// One episode. A file with several episodes (`S01E01E02`) is listed, with the same id, in each of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub id: EpisodeId,
    pub show_id: ShowId,
    pub numbers: EpisodeNumbers,
    pub metadata: EpisodeMetadata,
    pub locked: LockedFields,
    pub user: UserState,
    pub source: Option<MediaSource>,
    pub added: Timestamp,
    /// Name of the video before the first rename.
    pub original_filename: Option<String>,
    /// Empty for an episode the provider knows but the library lacks.
    pub files: Vec<MediaFile>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_number_falls_back_to_another_order() {
        let aired = EpisodeNumber { season: 2, episode: 3 };
        let numbers = EpisodeNumbers { aired: Some(aired), absolute: Some(27), ..Default::default() };
        assert_eq!(numbers.in_order(EpisodeOrder::Dvd), Some(aired));
        assert_eq!(numbers.in_order(EpisodeOrder::Absolute), Some(EpisodeNumber { season: 1, episode: 27 }));

        let only_absolute = EpisodeNumbers { absolute: Some(27), ..Default::default() };
        assert_eq!(only_absolute.in_order(EpisodeOrder::Aired), Some(EpisodeNumber { season: 1, episode: 27 }));
        assert_eq!(numbers.in_order(EpisodeOrder::Alternative), None);
    }

    #[test]
    fn a_number_is_read_in_the_order_it_was_set_in() {
        use EpisodeOrder::{Absolute, Aired, Alternative, Dvd};
        for order in [Aired, Dvd, Absolute, Alternative] {
            for number in [EpisodeNumber { season: 1, episode: 4 }, EpisodeNumber { season: 0, episode: 2 }] {
                let mut numbers = EpisodeNumbers { absolute: Some(9), ..Default::default() };
                numbers.set(order, number);
                assert_eq!(numbers.in_order(order), Some(number), "{order:?}");
            }
        }
    }

    #[test]
    fn show_and_episode_merges_respect_locks() {
        let locked = LockedFields { all: false, fields: [LockableField::Status, LockableField::Plot].into() };
        let mut show = ShowMetadata { status: Some(ShowStatus::Ended), ..Default::default() };
        show.merge(
            ShowMetadata { title: "New".to_owned(), status: Some(ShowStatus::Continuing), ..Default::default() },
            &locked,
        );
        assert_eq!((show.title.as_str(), show.status), ("New", Some(ShowStatus::Ended)));

        let mut episode = EpisodeMetadata { plot: Some("Mine".to_owned()), ..Default::default() };
        episode.merge(
            EpisodeMetadata { title: "Pilot".to_owned(), plot: Some("Theirs".to_owned()), ..Default::default() },
            &locked,
        );
        assert_eq!((episode.title.as_str(), episode.plot.as_deref()), ("Pilot", Some("Mine")));
    }

    #[test]
    fn a_corrected_match_clears_shows_seasons_and_episodes() {
        let ids = |value: &str| vec![ExternalId { provider: Provider::Tmdb, value: value.to_owned() }];
        let plot = || Some("Wrong".to_owned());
        let locked = LockedFields::default();
        let mut show = ShowMetadata { plot: plot(), ids: ids("1"), ..Default::default() };
        show.merge(ShowMetadata { ids: ids("2"), ..Default::default() }, &locked);
        assert_eq!(show, ShowMetadata { ids: ids("2"), ..Default::default() });
        let mut season = SeasonMetadata { plot: plot(), ids: ids("1"), ..Default::default() };
        season.merge(SeasonMetadata { ids: ids("2"), ..Default::default() }, &locked);
        assert_eq!(season, SeasonMetadata { ids: ids("2"), ..Default::default() });
        let mut episode = EpisodeMetadata { plot: plot(), ids: ids("1"), ..Default::default() };
        episode.merge(EpisodeMetadata { ids: ids("2"), ..Default::default() }, &locked);
        assert_eq!(episode, EpisodeMetadata { ids: ids("2"), ..Default::default() });
    }
}
