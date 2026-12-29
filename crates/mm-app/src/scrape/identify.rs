use std::sync::Arc;

use mm_domain::artwork::ArtworkCandidate;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::Movie;
use mm_domain::scraped::SearchResult;
use mm_domain::tv::{AlternativeOrder, Show};
use mm_naming::names::video_bases;
use mm_providers::{ArtworkTarget, MovieProvider, ProviderError, ScrapeLocale, SearchQuery, ShowProvider, clear_match};

use super::{Fetched, best};
use crate::app::Core;
use crate::nfo::media_info;
use crate::{Error, Result};

pub(super) enum Match {
    Found(Fetched),
    /// The user has to pick one, best first.
    Unclear(Vec<SearchResult>),
}

/// Where the titles of a kind of library come from.
pub(crate) enum Source {
    Movies(Arc<dyn MovieProvider>),
    Shows(Arc<dyn ShowProvider>),
}

type Answer<T> = std::result::Result<T, ProviderError>;

impl Source {
    pub async fn search(&self, query: &SearchQuery, locale: &ScrapeLocale) -> Answer<Vec<SearchResult>> {
        match self {
            Self::Movies(provider) => provider.search_movies(query, locale).await,
            Self::Shows(provider) => provider.search_shows(query, locale).await,
        }
    }

    pub async fn lookup(&self, id: &ExternalId, locale: &ScrapeLocale) -> Answer<SearchResult> {
        match self {
            Self::Movies(provider) => provider.lookup_movie(id, locale).await,
            Self::Shows(provider) => provider.lookup_show(id, locale).await,
        }
    }

    pub async fn fetch(&self, id: &ExternalId, locale: &ScrapeLocale) -> Answer<Fetched> {
        Ok(match self {
            Self::Movies(provider) => Fetched::Movie(Box::new(provider.movie(id, locale).await?)),
            Self::Shows(provider) => Fetched::Show(Box::new(provider.show(id, locale).await?)),
        })
    }

    pub fn provider(&self) -> Provider {
        match self {
            Self::Movies(provider) => provider.provider(),
            Self::Shows(provider) => provider.provider(),
        }
    }

    /// The title with the first of `ids` that this provider knows; its own comes first.
    pub async fn by_ids(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<Fetched> {
        first_known(&self.provider(), ids, async |id| self.fetch(id, locale).await).await
    }

    /// The further orders of the episodes of a show.
    pub async fn orders(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<Vec<AlternativeOrder>> {
        let id = self.own_id(ids, locale).await?;
        match self {
            Self::Movies(_) => Ok(Vec::new()),
            Self::Shows(provider) => provider.orders(&id).await,
        }
    }

    /// `target` is for shows only.
    pub async fn images(
        &self,
        ids: &[ExternalId],
        target: ArtworkTarget,
        locale: &ScrapeLocale,
    ) -> Answer<Vec<ArtworkCandidate>> {
        let id = self.own_id(ids, locale).await?;
        match self {
            Self::Movies(provider) => provider.movie_artwork(&id, locale).await,
            Self::Shows(provider) => provider.show_artwork(&id, target, locale).await,
        }
    }

    /// The id this provider has for one of `ids`; its own comes first.
    async fn own_id(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<ExternalId> {
        let own = self.provider();
        if let Some(id) = ids.iter().find(|id| id.provider == own) {
            return Ok(id.clone());
        }
        first_known(&own, ids, async |id| Ok(self.lookup(id, locale).await?.id)).await
    }

    pub(super) async fn find(&self, ids: &[ExternalId], query: &SearchQuery, locale: &ScrapeLocale) -> Answer<Match> {
        let known = match self.own_id(ids, locale).await {
            Ok(id) => self.fetch(&id, locale).await,
            Err(error) => Err(error),
        };
        match known {
            // The provider merged or removed it, or there is no id: the title still helps.
            Err(ProviderError::NotFound | ProviderError::UnsupportedId) => {}
            fetched => return fetched.map(Match::Found),
        }
        let results = self.search(query, locale).await?;
        match clear_match(&results) {
            Some(result) => self.fetch(&result.id.clone(), locale).await.map(Match::Found),
            None => Ok(Match::Unclear(best(results))),
        }
    }
}

/// What `ask` says about the first id that is known, those of `own` before the others. Without any it is `NotFound`, or
/// `UnsupportedId` when nothing could be asked.
async fn first_known<T>(own: &Provider, ids: &[ExternalId], ask: impl AsyncFn(&ExternalId) -> Answer<T>) -> Answer<T> {
    let mut ids: Vec<&ExternalId> = ids.iter().collect();
    ids.sort_by_key(|id| id.provider != *own);
    let mut reason = ProviderError::UnsupportedId;
    for id in ids {
        match ask(id).await {
            Err(ProviderError::UnsupportedId) => {}
            Err(ProviderError::NotFound) => reason = ProviderError::NotFound,
            answer => return answer,
        }
    }
    Err(reason)
}

pub(super) fn movie_query(movie: &Movie) -> SearchQuery {
    // The file is a better witness than metadata of a wrong match.
    let length = video_bases(&movie.files).first().and_then(|base| media_info(&movie.files, Some(base)));
    let length = length.and_then(|info| info.duration_secs).filter(|seconds| *seconds > 0);
    SearchQuery {
        title: movie.metadata.title.clone(),
        year: movie.metadata.year,
        runtime_minutes: length.map(|seconds| seconds / 60).or(movie.metadata.runtime_minutes),
        ..SearchQuery::default()
    }
}

pub(super) fn show_query(show: &Show) -> SearchQuery {
    SearchQuery {
        title: show.metadata.title.clone(),
        year: show.metadata.year,
        runtime_minutes: None,
        ..SearchQuery::default()
    }
}

/// The library of an item, and whether the item is locked as a whole.
pub(super) fn place(core: &Core, item: ItemRef) -> Result<(LibraryId, bool)> {
    let store = &core.store;
    match item {
        ItemRef::Movie(id) => store.movie(id)?.map(|movie| (movie.library_id, movie.locked.all)),
        ItemRef::MovieSet(id) => match crate::sets::find(store, id)? {
            Some(set) => {
                let movie = set.movies.first().ok_or(Error::NotFound)?;
                store.movie(*movie)?.map(|movie| (movie.library_id, set.locked.all))
            }
            None => None,
        },
        ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
            let show = store.show_of(item)?.map(|id| store.show(id)).transpose()?.flatten();
            show.map(|show| (show.library_id, show.locked.all))
        }
        ItemRef::Artist(id) => store.artist(id)?.map(|artist| (artist.library_id, artist.locked.all)),
        ItemRef::Album(id) => store.album(id)?.map(|album| (album.library_id, album.locked.all)),
        ItemRef::Track(_) => None,
    }
    .ok_or(Error::NotFound)
}

pub(super) fn set_review(core: &Core, item: ItemRef, needs_review: bool) -> mm_store::Result<()> {
    match item {
        ItemRef::Movie(id) => core.store.set_movies_need_review(&[id], needs_review),
        ItemRef::Show(id) => core.store.set_shows_need_review(&[id], needs_review),
        ItemRef::Album(_) | ItemRef::Artist(_) => core.store.set_music_needs_review(item, needs_review),
        _ => Ok(()),
    }
}
