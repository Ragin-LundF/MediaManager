use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use mm_domain::ids::ItemRef;
use mm_domain::metadata::ExternalId;
use mm_domain::scraped::SearchResult;
use mm_nfo::NfoError;
use mm_providers::{ProviderError, ScrapeLocale, SearchListener, SearchQuery, SearchStep, listen, report};

use super::identify::{self, Source};
use super::{best, music};
use crate::app::Core;
use crate::items::Scope;
use crate::{App, Error, Reply, Result};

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
    /// The likeliest titles for a movie, show, album or artist, best first.
    pub fn suggestions(&self, item: ItemRef) -> Reply<Vec<SearchResult>> {
        self.suggestions_with(item, Arc::new(|_| ()))
    }

    /// Like [`Self::suggestions`], and tells `listener` how far it is.
    pub fn suggestions_with(&self, item: ItemRef, listener: SearchListener) -> Reply<Vec<SearchResult>> {
        self.run(move |core| listen(listener, || suggest(core, item)))
    }

    /// Searches the provider for an item. The title can also be a link or an id: `tt0113277`, `tmdb-949`, or a link to
    /// IMDb, TMDB, TVDB or `TVmaze`; for music one to `MusicBrainz`, `TheAudioDB` or Discogs.
    pub fn search(&self, item: ItemRef, query: SearchQuery) -> Reply<Vec<SearchResult>> {
        self.search_with(item, query, Arc::new(|_| ()))
    }

    /// Like [`Self::search`], and tells `listener` how far it is.
    pub fn search_with(&self, item: ItemRef, query: SearchQuery, listener: SearchListener) -> Reply<Vec<SearchResult>> {
        self.run(move |core| {
            listen(listener, || {
                let mut results = search(core, item, &query)?;
                if let ItemRef::Artist(artist) = item {
                    music::add_pictures(core, artist, &mut results)?;
                }
                Ok(results)
            })
        })
    }
}

fn suggest(core: &Core, item: ItemRef) -> Result<Vec<SearchResult>> {
    let query = match item {
        ItemRef::Album(_) | ItemRef::Artist(_) => music::query_of(core, item)?,
        ItemRef::Movie(id) => core.store.movie(id)?.map(|movie| identify::movie_query(&movie)),
        ItemRef::Show(id) => core.store.show(id)?.map(|show| identify::show_query(&show)),
        _ => None,
    };
    let query = query.ok_or(Error::NotFound)?;
    let known = core.suggestions.of(item, &query);
    let mut results = match known {
        Some(results) => results,
        None if music::is_music(&[item]) => music::suggest(core, item)?,
        None => search(core, item, &query)?,
    };
    if let ItemRef::Artist(artist) = item {
        music::add_pictures(core, artist, &mut results)?;
    }
    core.suggestions.keep(item, query, results.clone());
    Ok(results)
}

fn search(core: &Core, item: ItemRef, query: &SearchQuery) -> Result<Vec<SearchResult>> {
    if music::is_music(&[item]) {
        return music::search(core, item, query);
    }
    let (library, _) = identify::place(core, item)?;
    let scope = Scope::load(&core.store, library)?;
    let locale = ScrapeLocale::new(&scope.library.metadata_language, &scope.settings.scrape);
    let is_show = item.is_of_show();
    let source = if is_show {
        Source::Shows(core.show_provider(&scope.settings)?)
    } else {
        Source::Movies(core.movie_provider(&scope.settings)?)
    };
    let ids = ids_in(&query.title, is_show);
    report(SearchStep::Searching(source.provider()));
    let results = core.jobs.runtime().block_on(async {
        for id in &ids {
            match source.lookup(id, &locale).await {
                Err(ProviderError::NotFound | ProviderError::UnsupportedId) => {}
                result => return result.map(|result| vec![result]),
            }
        }
        if ids.is_empty() { source.search(query, &locale).await.map(best) } else { Ok(Vec::new()) }
    });
    report(results.as_ref().map_or(SearchStep::Failed, |results| SearchStep::Found(results.len())));
    Ok(results?)
}

fn ids_in(text: &str, is_show: bool) -> Vec<ExternalId> {
    let link = |result: std::result::Result<Vec<ExternalId>, NfoError>| result.unwrap_or_default();
    let ids = if is_show {
        link(mm_nfo::tv::shows::read(text.as_bytes(), crate::scan::offset_at).map(|read| read.nfo.metadata.ids))
    } else {
        link(mm_nfo::movies::read(text.as_bytes(), crate::scan::offset_at).map(|read| read.nfo.metadata.ids))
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
        let ids = |text, is_show| {
            let ids = ids_in(text, is_show).into_iter();
            ids.map(|id| (id.provider, id.value)).collect::<Vec<_>>()
        };
        assert_eq!(ids("https://www.imdb.com/title/tt0113277/", false), [(Provider::Imdb, "tt0113277".to_owned())]);
        assert_eq!(ids(" tt0113277 ", false), [(Provider::Imdb, "tt0113277".to_owned())]);
        assert_eq!(ids("tmdb-949", false), [(Provider::Tmdb, "949".to_owned())]);
        assert_eq!(ids("https://www.tvmaze.com/shows/82/x", true), [(Provider::Tvmaze, "82".to_owned())]);
        assert_eq!(ids("2012", false), []);
        assert_eq!(ids("Heat", false), []);
    }
}
