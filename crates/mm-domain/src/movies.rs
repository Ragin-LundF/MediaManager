//! Movies and movie sets.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::Date;

use crate::files::MediaFile;
use crate::ids::{LibraryId, MovieId, MovieSetId, RootId, Timestamp};
use crate::locks::{LockableField, LockedFields};
use crate::metadata::{Certification, ExternalId, Person, Rating, Trailer, UserState};
use crate::release::{Edition, MediaSource};

/// The set a movie says it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SetReference {
    pub name: String,
    pub plot: Option<String>,
    pub ids: Vec<ExternalId>,
}

/// Everything a provider or an NFO file can say about a movie.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MovieMetadata {
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub tagline: Option<String>,
    pub plot: Option<String>,
    /// A short plot.
    pub outline: Option<String>,
    pub year: Option<u16>,
    pub release_date: Option<Date>,
    pub runtime_minutes: Option<u32>,
    pub certification: Option<Certification>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub spoken_languages: Vec<String>,
    pub ratings: Vec<Rating>,
    /// Place in the IMDb top 250.
    pub top250: Option<u16>,
    pub ids: Vec<ExternalId>,
    pub cast: Vec<Person>,
    pub crew: Vec<Person>,
    pub trailers: Vec<Trailer>,
    pub set: Option<SetReference>,
}

impl MovieMetadata {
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
        merge.value(F::ReleaseDate, &mut self.release_date, scraped.release_date);
        merge.value(F::Runtime, &mut self.runtime_minutes, scraped.runtime_minutes);
        merge.value(F::Certification, &mut self.certification, scraped.certification);
        merge.list(F::Genres, &mut self.genres, scraped.genres);
        merge.tags(&mut self.tags, scraped.tags);
        merge.list(F::Studios, &mut self.studios, scraped.studios);
        merge.list(F::Countries, &mut self.countries, scraped.countries);
        merge.list(F::Languages, &mut self.spoken_languages, scraped.spoken_languages);
        merge.ratings(&mut self.ratings, scraped.ratings);
        merge.value(F::Ratings, &mut self.top250, scraped.top250);
        merge.ids(&mut self.ids, scraped.ids);
        merge.list(F::Cast, &mut self.cast, scraped.cast);
        merge.list(F::Crew, &mut self.crew, scraped.crew);
        merge.list(F::Trailers, &mut self.trailers, scraped.trailers);
        merge.value(F::MovieSet, &mut self.set, scraped.set);
    }
}

/// How a movie lies on disk. It decides which file names are possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovieLayout {
    OwnFolder,
    /// Several movies in one folder: every file name must start with the video name.
    SharedFolder,
    /// `VIDEO_TS`
    DvdFolder,
    /// `BDMV`
    BlurayFolder,
    /// `HVDVD_TS`
    HdDvdFolder,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Movie {
    pub id: MovieId,
    pub library_id: LibraryId,
    pub root_id: RootId,
    /// Relative to the root; empty when the video lies directly in it.
    pub folder: PathBuf,
    pub layout: MovieLayout,
    pub metadata: MovieMetadata,
    pub locked: LockedFields,
    pub user: UserState,
    pub edition: Option<Edition>,
    pub source: Option<MediaSource>,
    pub set_id: Option<MovieSetId>,
    pub added: Timestamp,
    /// Name of the video before the first rename.
    pub original_filename: Option<String>,
    /// Several videos are versions of the movie, or parts when `MediaFile::part` is set.
    pub files: Vec<MediaFile>,
}

impl Movie {
    /// Whether a video lies where the movie does. Versions can lie in other folders. Everything is below the folder of
    /// the library, so for a movie directly in there only its direct files count.
    #[must_use]
    pub fn is_home(&self, video: &Path) -> bool {
        if self.folder.as_os_str().is_empty() {
            let is_disc = !matches!(self.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder);
            return is_disc || video.parent() == Some(Path::new(""));
        }
        video.starts_with(&self.folder)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MovieSet {
    pub id: MovieSetId,
    pub name: String,
    pub sort_name: Option<String>,
    pub plot: Option<String>,
    pub ids: Vec<ExternalId>,
    pub locked: LockedFields,
    /// In display order.
    pub movies: Vec<MovieId>,
    pub files: Vec<MediaFile>,
}

/// A movie of a collection, as the provider lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetMovie {
    pub id: ExternalId,
    pub title: String,
    pub release_date: Option<Date>,
}

/// A movie the provider lists for a set, and who it is in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedMovie {
    pub movie: SetMovie,
    /// In any library, whatever set they are in.
    pub owners: Vec<MovieId>,
}

impl ListedMovie {
    /// Released, and nobody owns it.
    #[must_use]
    pub fn is_missing(&self, today: Date) -> bool {
        self.owners.is_empty() && self.movie.release_date.is_some_and(|date| date <= today)
    }
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::metadata::Provider;

    fn id(provider: Provider, value: &str) -> ExternalId {
        ExternalId { provider, value: value.to_owned() }
    }

    fn edited() -> MovieMetadata {
        MovieMetadata {
            title: "My Title".to_owned(),
            plot: Some("My plot".to_owned()),
            year: Some(1999),
            genres: vec!["Drama".to_owned()],
            ids: vec![id(Provider::Imdb, "tt1"), id(Provider::Tmdb, "1")],
            ..Default::default()
        }
    }

    fn scraped() -> MovieMetadata {
        MovieMetadata {
            title: "Scraped Title".to_owned(),
            plot: None,
            year: Some(2001),
            release_date: Some(date!(2001 - 05 - 04)),
            genres: vec!["Comedy".to_owned()],
            ids: vec![id(Provider::Tmdb, "2")],
            ..Default::default()
        }
    }

    #[test]
    fn a_merge_never_overwrites_locked_fields() {
        let fields =
            [LockableField::Title, LockableField::ReleaseDate, LockableField::Genres, LockableField::ExternalIds];
        let mut movie = edited();
        movie.merge(scraped(), &LockedFields { all: false, fields: fields.into() });
        assert_eq!(movie, edited());

        movie.merge(
            MovieMetadata { tagline: Some("New".to_owned()), ..scraped() },
            &LockedFields { all: true, ..Default::default() },
        );
        assert_eq!(movie, edited(), "a locked item takes nothing at all");
    }

    #[test]
    fn a_merge_takes_new_values_and_keeps_what_the_provider_does_not_know() {
        let mut movie = MovieMetadata { ids: vec![id(Provider::Imdb, "tt1"), id(Provider::Tmdb, "2")], ..edited() };
        movie.merge(scraped(), &LockedFields::default());
        let expected = MovieMetadata {
            plot: Some("My plot".to_owned()),
            ids: vec![id(Provider::Imdb, "tt1"), id(Provider::Tmdb, "2")],
            ..scraped()
        };
        assert_eq!(movie, expected);
    }

    #[test]
    fn a_corrected_match_leaves_nothing_of_the_wrong_title() {
        let wrong = MovieMetadata {
            tags: vec!["favourite".to_owned()],
            top250: Some(7),
            set: Some(SetReference::default()),
            tagline: Some("Mine".to_owned()),
            ..edited()
        };
        let mut movie = wrong.clone();
        movie.merge(scraped(), &LockedFields { all: false, fields: [LockableField::Tagline].into() });
        assert_eq!(movie, MovieMetadata { tags: wrong.tags, tagline: wrong.tagline, ..scraped() });
    }

    #[test]
    fn stored_metadata_survives_a_round_trip_and_missing_fields() {
        let json = serde_json::to_string(&scraped()).unwrap();
        assert!(json.contains(r#""release_date":"2001-05-04""#), "{json}");
        assert_eq!(serde_json::from_str::<MovieMetadata>(&json).unwrap(), scraped());

        let old: MovieMetadata = serde_json::from_str(r#"{"title":"Old"}"#).unwrap();
        assert_eq!(old, MovieMetadata { title: "Old".to_owned(), ..Default::default() });
    }
}
