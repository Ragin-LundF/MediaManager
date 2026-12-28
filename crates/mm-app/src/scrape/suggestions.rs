use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::ExternalId;
use mm_domain::scraped::SearchResult;
use mm_nfo::NfoError;
use mm_providers::{ProviderError, ScrapeLocale, SearchQuery};

use super::best;
use super::identify::{self, Source};
use crate::app::Core;
use crate::items::Scope;
use crate::{App, AppEvent, Error, Reply, Result};

/// The candidates of items that wait for the user, so that opening them needs no network. Gone after a restart; then the
/// search runs again.
#[derive(Default)]
pub(crate) struct Suggestions(Mutex<HashMap<ItemRef, (SearchQuery, Vec<SearchResult>)>>);

impl Suggestions {
    pub fn keep(&self, item: ItemRef, query: SearchQuery, results: Vec<SearchResult>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(item, (query, results));
    }

    pub fn forget(&self, item: ItemRef) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&item);
    }

    fn of(&self, item: ItemRef, query: &SearchQuery) -> Option<Vec<SearchResult>> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.get(&item).filter(|(known, _)| known == query).map(|(_, results)| results.clone())
    }
}

impl App {
    /// The likeliest titles for a movie or show, best first.
    pub fn suggestions(&self, item: ItemRef) -> Reply<Vec<SearchResult>> {
        self.run(move |core| {
            let query = match item {
                ItemRef::Movie(id) => core.store.movie(id)?.map(|movie| identify::movie_query(&movie)),
                ItemRef::Show(id) => core.store.show(id)?.map(|show| identify::show_query(&show)),
                _ => None,
            };
            let query = query.ok_or(Error::NotFound)?;
            if let Some(known) = core.suggestions.of(item, &query) {
                return Ok(known);
            }
            let (library, _) = identify::place(core, item)?;
            let results = search(core, library, &query)?;
            core.suggestions.keep(item, query, results.clone());
            Ok(results)
        })
    }

    /// Searches the provider of a library. The title can also be a link or an id: `tt0113277`, `tmdb-949`, or a link to
    /// IMDb, TMDB, TVDB or `TVmaze`.
    pub fn search(&self, library: LibraryId, query: SearchQuery) -> Reply<Vec<SearchResult>> {
        self.run(move |core| search(core, library, &query))
    }

    /// Takes the "needs review" mark off movies and shows without picking a match.
    pub fn dismiss_review(&self, items: Vec<ItemRef>) -> Reply<()> {
        self.run(move |core| {
            for item in items {
                identify::set_review(core, item, false)?;
                core.suggestions.forget(item);
                if let Ok((library, _)) = identify::place(core, item) {
                    core.events.send(AppEvent::ItemsChanged(library));
                }
            }
            Ok(())
        })
    }
}

fn search(core: &Core, library: LibraryId, query: &SearchQuery) -> Result<Vec<SearchResult>> {
    let scope = Scope::load(&core.store, library)?;
    let locale = ScrapeLocale::new(&scope.library.metadata_language, &scope.settings.scrape);
    let source = match scope.library.kind {
        LibraryKind::Movies => Source::Movies(core.movie_provider(&scope.settings)?),
        LibraryKind::Tv => Source::Shows(core.show_provider(&scope.settings)?),
    };
    let ids = ids_in(&query.title, scope.library.kind);
    let results = core.jobs.runtime().block_on(async {
        for id in &ids {
            match source.lookup(id, &locale).await {
                Err(ProviderError::NotFound | ProviderError::UnsupportedId) => {}
                result => return result.map(|result| vec![result]),
            }
        }
        if ids.is_empty() { source.search(query, &locale).await.map(best) } else { Ok(Vec::new()) }
    });
    Ok(results?)
}

fn ids_in(text: &str, kind: LibraryKind) -> Vec<ExternalId> {
    let link = |result: std::result::Result<Vec<ExternalId>, NfoError>| result.unwrap_or_default();
    let ids = match kind {
        LibraryKind::Movies => {
            link(mm_nfo::movies::read(text.as_bytes(), crate::scan::offset_at).map(|read| read.nfo.metadata.ids))
        }
        LibraryKind::Tv => {
            link(mm_nfo::tv::shows::read(text.as_bytes(), crate::scan::offset_at).map(|read| read.nfo.metadata.ids))
        }
    };
    if !ids.is_empty() {
        return ids;
    }
    // `tmdb-949` is known from folder names in brackets.
    mm_parser::parse_movie(None, &format!("x [{}]", text.trim()), &[]).ids
}

#[cfg(test)]
mod tests {
    use mm_domain::metadata::Provider;

    use super::*;

    #[test]
    fn links_and_ids_are_told_from_titles() {
        let ids = |text, kind| {
            let ids = ids_in(text, kind).into_iter();
            ids.map(|id| (id.provider, id.value)).collect::<Vec<_>>()
        };
        let movies = LibraryKind::Movies;
        assert_eq!(ids("https://www.imdb.com/title/tt0113277/", movies), [(Provider::Imdb, "tt0113277".to_owned())]);
        assert_eq!(ids(" tt0113277 ", movies), [(Provider::Imdb, "tt0113277".to_owned())]);
        assert_eq!(ids("tmdb-949", movies), [(Provider::Tmdb, "949".to_owned())]);
        assert_eq!(ids("https://www.tvmaze.com/shows/82/x", LibraryKind::Tv), [(Provider::Tvmaze, "82".to_owned())]);
        assert_eq!(ids("2012", movies), []);
        assert_eq!(ids("Heat", movies), []);
    }
}
