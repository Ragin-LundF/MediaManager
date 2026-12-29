//! Several sources for one title.
//!
//! The first metadata source of the settings that can be used is the main one: it says which title an item is. The others
//! are asked with the ids known by then, one after the other, and fill what is still empty. Nothing but the main source can
//! make a title fail.

use std::sync::{Arc, OnceLock};

use mm_domain::artwork::ArtworkCandidate;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ItemError;
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{ExternalId, Provider, Rating};
use mm_domain::scraped::{ScrapedMovie, ScrapedMovieSet, ScrapedSeason, ScrapedShow};
use mm_domain::settings::ScrapeSettings;
use mm_domain::tv::{AlternativeOrder, SeasonMetadata};
use mm_providers::{ArtworkProvider, ArtworkTarget, ProviderError, RatingProvider, ScrapeLocale};

use super::fill::{self, Use};
use super::identify::Source;
use super::outages::{Answers, Outages};
use super::{Fetched, MusicSources, is_other_title};
use crate::app::Core;
use crate::items::{Scope, Target};
use crate::{Error, Result};

/// The sources for one title, or for all of a job that are of its kind.
pub(crate) struct Sources {
    for_shows: bool,
    /// The main one first.
    all: Vec<Named>,
    omdb: Option<Arc<dyn RatingProvider>>,
    locale: ScrapeLocale,
    settings: ScrapeSettings,
    outages: Outages,
}

struct Named {
    provider: Provider,
    source: Kind,
    /// One of the metadata sources, not only for images or texts.
    has_metadata: bool,
}

enum Kind {
    Titles(Source),
    Images(Arc<dyn ArtworkProvider>),
}

/// What the further sources are asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    All { with_artwork: bool },
    Artwork,
    Ratings,
}

/// The sources for a job: it can have movies and shows.
pub(crate) struct JobSources<'a> {
    core: &'a Core,
    scope: &'a Scope,
    movies: OnceLock<Sources>,
    shows: OnceLock<Sources>,
    music: OnceLock<MusicSources>,
    has_both_kinds: bool,
}

impl<'a> JobSources<'a> {
    pub fn new(core: &'a Core, scope: &'a Scope, targets: &[Target]) -> Self {
        let shows = targets.iter().filter(|target| target.item().is_of_show()).count();
        let has_both_kinds = (1..targets.len()).contains(&shows);
        Self { core, scope, movies: OnceLock::new(), shows: OnceLock::new(), music: OnceLock::new(), has_both_kinds }
    }

    pub fn of(&self, item: ItemRef) -> &Sources {
        let sources = if item.is_of_show() { &self.shows } else { &self.movies };
        sources.get_or_init(|| Sources::new(self.core, self.scope, item))
    }

    pub fn music(&self) -> &MusicSources {
        self.music.get_or_init(|| MusicSources::new(self.core, self.scope))
    }

    /// Whether titles of the other kind can still get an answer after the main source of one refused its key.
    pub fn has_other_main(&self) -> bool {
        let scrape = &self.scope.settings.scrape;
        self.has_both_kinds && scrape.movie_providers.first() != scrape.tv_providers.first()
    }

    /// One problem for each source that failed.
    pub fn problems(&self) -> Vec<ItemError> {
        let all = [&self.movies, &self.shows].into_iter().filter_map(OnceLock::get);
        let mut problems: Vec<ItemError> = Vec::new();
        let music = self.music.get().map(|sources| &sources.outages);
        for problem in all.map(|sources| &sources.outages).chain(music).flat_map(Outages::problems) {
            if !problems.contains(&problem) {
                problems.push(problem);
            }
        }
        problems
    }
}

impl Sources {
    pub fn new(core: &Core, scope: &Scope, item: ItemRef) -> Self {
        let settings = scope.settings.scrape.clone();
        let for_shows = item.is_of_show();
        let metadata = if for_shows { &settings.tv_providers } else { &settings.movie_providers };
        let mut all: Vec<Named> = Vec::new();
        for provider in metadata.iter().chain(&settings.text_provider).chain(&settings.artwork_providers) {
            if all.iter().any(|known| known.provider == *provider) {
                continue;
            }
            let key = core.key_of(provider);
            let titles = if for_shows {
                core.services.shows(provider, key.as_deref()).map(Source::Shows)
            } else {
                core.services.movies(provider, key.as_deref()).map(Source::Movies)
            };
            let images = || core.services.artwork(provider, key.as_deref()).map(Kind::Images);
            if let Some(source) = titles.map(Kind::Titles).or_else(images) {
                all.push(Named { provider: provider.clone(), source, has_metadata: metadata.contains(provider) });
            }
        }
        Self {
            for_shows,
            all,
            omdb: core.services.ratings(&Provider::Omdb, core.key_of(&Provider::Omdb).as_deref()),
            locale: ScrapeLocale::new(&scope.library.metadata_language, &settings),
            settings,
            outages: Outages::default(),
        }
    }

    pub fn locale(&self) -> &ScrapeLocale {
        &self.locale
    }

    pub fn main(&self) -> std::result::Result<&Source, ProviderError> {
        let main = self.all.iter().filter(|named| named.has_metadata).find_map(|named| match &named.source {
            Kind::Titles(source) => Some(source),
            Kind::Images(_) => None,
        });
        main.ok_or(ProviderError::MissingKey)
    }

    /// Whether a title can still get an answer after one of the sources refused its key.
    pub fn has_several(&self) -> bool {
        self.all.len() + usize::from(self.omdb.is_some()) > 1
    }

    /// Adds to what the main source said about a title with these ids.
    pub async fn complete(&self, mut found: Fetched, known: &[ExternalId], with_artwork: bool) -> Fetched {
        let main = self.main().ok().map(Source::provider);
        let wanted = Wanted::All { with_artwork };
        let _ = self.add(&mut found, known, main.as_ref(), wanted).await;
        found
    }

    /// Numbers a show in `order`, too, and gives it the seasons of that order. An episode that is not in it gets no
    /// number.
    pub async fn renumber(
        &self,
        show: &mut ScrapedShow,
        order: &AlternativeOrder,
    ) -> std::result::Result<(), ProviderError> {
        let source = self.all.iter().find_map(|named| match &named.source {
            Kind::Titles(Source::Shows(source)) if named.provider == order.provider => Some(source),
            _ => None,
        });
        let own = |ids: &[ExternalId]| ids.iter().find(|id| id.provider == order.provider).cloned();
        let id = own(&show.metadata.ids).ok_or(ProviderError::NotFound)?;
        let found = source.ok_or(ProviderError::MissingKey)?.numbering(&id, &order.id).await?;
        for episode in &mut show.episodes {
            let number = own(&episode.metadata.ids).and_then(|id| found.episodes.get(&id.value).copied());
            episode.numbers.alternative = number;
        }
        // Nothing would be left of the show.
        if show.episodes.iter().all(|episode| episode.numbers.alternative.is_none()) {
            return Err(ProviderError::NotFound);
        }
        let season = |(number, title)| ScrapedSeason {
            number,
            metadata: SeasonMetadata { title, ..SeasonMetadata::default() },
            // Images are only known for the seasons of the usual order.
            artwork: Vec::new(),
        };
        show.seasons = found.seasons.into_iter().map(season).collect();
        Ok(())
    }

    /// Asks all sources for a title that is identified. Fails when none of them knows it.
    pub async fn all_of(&self, known: &[ExternalId], wanted: Wanted) -> Result<Fetched> {
        let mut empty = if self.for_shows { Fetched::Show(Box::default()) } else { Fetched::Movie(Box::default()) };
        self.add(&mut empty, known, None, wanted).await?;
        Ok(empty)
    }

    /// `main`: the source that `found` is from, if any.
    async fn add(
        &self,
        found: &mut Fetched,
        known: &[ExternalId],
        main: Option<&Provider>,
        wanted: Wanted,
    ) -> Result<()> {
        // The ids of a title that was wrong say nothing about this one.
        let known = if is_other_title(known, found.ids()) { &[] } else { known };
        let imdb = |found: &Fetched| joined(found.ids(), known).into_iter().find(|id| id.provider == Provider::Imdb);
        let mut has_answer = main.is_some();
        let mut answers = Answers::new(&self.outages, has_answer);
        let mut sources: Vec<&Named> = self.all.iter().filter(|named| Some(&named.provider) != main).collect();
        if wanted == Wanted::Ratings {
            // The others only help with an id.
            sources.sort_by_key(|named| !named.has_ratings());
        }
        for named in sources {
            let how = Use {
                metadata: named.has_metadata,
                texts: self.settings.text_provider.as_ref() == Some(&named.provider),
                images: self.gives_images(named),
            };
            let is_wanted = match wanted {
                Wanted::All { with_artwork } => how.metadata || how.texts || with_artwork && how.images,
                Wanted::Artwork => how.images,
                Wanted::Ratings => {
                    named.has_ratings() || named.has_metadata && self.omdb.is_some() && imdb(found).is_none()
                }
            };
            if !is_wanted {
                continue;
            }
            let ids = joined(found.ids(), known);
            let Some(more) = answers.ask(&named.provider, self.fetch(named, &ids, how.texts)).await else { continue };
            if is_other_title(&ids, more.ids()) {
                tracing::info!(source = named.provider.as_str(), "the ids are of another title; not used");
                continue;
            }
            has_answer |= wanted != Wanted::Ratings || named.has_ratings();
            fill::merge(found, more, how);
        }
        if let (true, Some(omdb), Some(imdb)) = (wanted != Wanted::Artwork, &self.omdb, imdb(found))
            && let Some(ratings) = answers.ask(&Provider::Omdb, omdb.ratings(&imdb.value)).await
        {
            has_answer = true;
            fill::ratings(found.ratings(), ratings);
        }
        fill::sort_images(found, |provider| self.rank(provider));
        let can_answer = |named: &Named| wanted != Wanted::Ratings || named.has_ratings();
        match answers.first_error() {
            _ if has_answer => Ok(()),
            Some(error) => Err(error.into()),
            None if self.omdb.is_none() && !self.all.iter().any(can_answer) => Err(ProviderError::MissingKey.into()),
            None => Err(Error::NoMatch),
        }
    }

    fn gives_images(&self, named: &Named) -> bool {
        named.has_metadata || self.settings.artwork_providers.contains(&named.provider)
    }

    async fn fetch(
        &self,
        named: &Named,
        ids: &[ExternalId],
        gives_texts: bool,
    ) -> std::result::Result<Fetched, ProviderError> {
        let images = match &named.source {
            Kind::Images(images) => images,
            Kind::Titles(source) => {
                let mut locale = self.locale.clone();
                if gives_texts {
                    // Its text in another language must not replace one in the right language.
                    locale.fallback_language.clone_from(&locale.language);
                }
                return source.by_ids(ids, &locale).await;
            }
        };
        Ok(if self.for_shows {
            Fetched::Show(Box::new(images.show_artwork(ids, &self.locale).await?))
        } else {
            let artwork = images.movie_artwork(ids, &self.locale).await?;
            Fetched::Movie(Box::new(ScrapedMovie { artwork, ..ScrapedMovie::default() }))
        })
    }

    /// All images for one item, in order of preference per kind. `target` is for shows only.
    pub async fn images(&self, ids: &[ExternalId], target: ArtworkTarget) -> Result<Vec<ArtworkCandidate>> {
        let mut found: Option<Vec<ArtworkCandidate>> = None;
        let mut answers = Answers::new(&self.outages, false);
        for named in self.all.iter().filter(|named| self.gives_images(named)) {
            if matches!((&named.source, target), (Kind::Images(_), ArtworkTarget::Episode(_))) {
                continue;
            }
            let answer = answers.ask(&named.provider, async {
                match &named.source {
                    Kind::Titles(source) => source.images(ids, target, &self.locale).await,
                    Kind::Images(images) if self.for_shows => {
                        Ok(of_target(images.show_artwork(ids, &self.locale).await?, target))
                    }
                    Kind::Images(images) => images.movie_artwork(ids, &self.locale).await,
                }
            });
            if let Some(images) = answer.await {
                found.get_or_insert_default().extend(images);
            }
        }
        match (found, answers.first_error()) {
            (Some(mut found), _) => {
                found.sort_by_key(|image| self.rank(&image.provider));
                Ok(found)
            }
            (None, Some(error)) => Err(error.into()),
            (None, None) if self.all.is_empty() => Err(ProviderError::MissingKey.into()),
            (None, None) => Err(Error::NoMatch),
        }
    }

    /// Adds the images that others have for a movie set.
    pub async fn add_set_images(&self, set: &mut ScrapedMovieSet) {
        let mut answers = Answers::new(&self.outages, true);
        for named in &self.all {
            if let Kind::Images(images) = &named.source {
                let ask = images.set_artwork(&set.name, &set.ids, &self.locale);
                set.artwork.extend(answers.ask(&named.provider, ask).await.unwrap_or_default());
            }
        }
        answers.first_error();
        set.artwork.sort_by_key(|image| self.rank(&image.provider));
    }

    /// The place of the images of a source among those of the others.
    fn rank(&self, provider: &Provider) -> usize {
        let chosen = &self.settings.artwork_providers;
        chosen.iter().position(|known| known == provider).unwrap_or(chosen.len())
    }
}

impl Named {
    /// `TheTVDB` has none.
    fn has_ratings(&self) -> bool {
        self.has_metadata && self.provider != Provider::Tvdb
    }
}

/// `ids`, and those of `more` for further providers.
fn joined(ids: &[ExternalId], more: &[ExternalId]) -> Vec<ExternalId> {
    let mut all = ids.to_vec();
    all.extend(more.iter().filter(|new| ids.iter().all(|id| id.provider != new.provider)).cloned());
    all
}

fn of_target(show: ScrapedShow, target: ArtworkTarget) -> Vec<ArtworkCandidate> {
    match target {
        ArtworkTarget::Show => show.artwork,
        ArtworkTarget::Season(number) => {
            let season = show.seasons.into_iter().find(|season| season.number == number);
            season.map_or_default(|season| season.artwork)
        }
        // Nobody has only images and those of episodes.
        ArtworkTarget::Episode(_) => Vec::new(),
    }
}

/// The rating the user prefers becomes the first one, which counts as the main one.
pub(crate) fn put_main_first(ratings: &mut [Rating], settings: &ScrapeSettings, locks: &LockedFields) {
    let position = ratings.iter().position(|rating| Some(&rating.provider) == settings.main_rating.as_ref());
    if let Some(position) = position.filter(|_| !locks.contains(LockableField::Ratings)) {
        ratings[..=position].rotate_right(1);
    }
}
