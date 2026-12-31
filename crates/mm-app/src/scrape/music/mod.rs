//! Finds out which album or artist something is. The services answer so slowly that a large library takes hours: what
//! still waits is in the database, so that a job goes on after a restart.

mod apply;
mod sources;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use mm_domain::ids::{AlbumId, ArtistId, ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::Album;
use mm_domain::scraped::{MusicFacts, SearchResult};
use mm_providers::{ProviderError, SearchQuery, SearchStep, base_title, report};
use mm_scan::music::artist_key;
use rayon::prelude::*;

use super::outages::{is_passing, name};
use super::{ScrapeOptions, Title, identify};
use crate::app::Core;
use crate::items::{Scope, label_of, problem};
use crate::jobs::{Connection, JobContext, Stop};
use crate::retry::Task;
use crate::{App, AppEvent, Error, Reply, Result};
pub use sources::MusicSources;
use sources::{AlbumFacts, ArtistFacts, Match, is_nobody};

/// `MusicBrainz` answers one request at a time; the others can be asked meanwhile.
const THREADS: usize = 3;
/// Seconds until the first items are done, from the requests an item needs and the limits of the services.
const FIRST_GUESS: f64 = 3.0;
/// How many items the first guess counts for.
const GUESS_WEIGHT: f64 = 5.0;

/// After resting as often for one album or artist, that one waits for another job.
const MOST_PAUSES: usize = 10;

pub fn is_music(items: &[ItemRef]) -> bool {
    items.iter().any(|item| matches!(item, ItemRef::Artist(_) | ItemRef::Album(_)))
}

/// How long a job for `count` albums or artists takes, as far as that is known beforehand.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "a guess")]
pub fn music_match_seconds(count: usize) -> u32 {
    (count as f64 * FIRST_GUESS) as u32
}

impl App {
    /// Goes on with the matches of albums and artists that the last run of the app did not get to.
    pub fn resume_matches(&self) -> Reply<()> {
        let shared = Arc::clone(&self.core);
        self.run(move |core| {
            let mut jobs: Vec<(LibraryId, String, Vec<ItemRef>)> = Vec::new();
            for (library, item, options) in core.store.waiting_matches()? {
                match jobs.iter_mut().find(|job| job.0 == library && job.1 == options) {
                    Some(job) => job.2.push(item),
                    None => jobs.push((library, options, vec![item])),
                }
            }
            for (library, options, items) in jobs {
                if MusicSources::new(core, &Scope::load(&core.store, library)?).is_empty() {
                    // They wait until the user turns a source on again.
                    continue;
                }
                start(&shared, library, items, serde_json::from_str(&options).unwrap_or_default());
            }
            Ok(())
        })
    }
}

/// Changes only the database. The parts of an artist without a match are looked up before it, because they tell who it
/// is.
pub fn start(core: &Arc<Core>, library: LibraryId, items: Vec<ItemRef>, options: ScrapeOptions) -> JobId {
    let task = Task::Music(library, items.clone(), options.clone());
    let mut waiting = Waiting::new(core, items, &options);
    waiting.remember_soon();
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::MatchMusic, Some(library), move |job| {
        waiting.begin(&shared, library)?;
        let result = run(&shared, library, &waiting.items, &options, job);
        waiting.end(job.is_cancelled());
        result
    });
    core.jobs.keep_task(id, task);
    id
}

/// Those of a job that it did not get to, e.g. without a connection.
pub fn still_waiting(core: &Core, items: &[ItemRef]) -> Vec<ItemRef> {
    let items: HashSet<&ItemRef> = items.iter().collect();
    let waiting = core.store.waiting_matches().unwrap_or_default().into_iter().map(|(_, item, _)| item);
    waiting.filter(|item| items.contains(item)).collect()
}

/// The items of a job in the database: they stay there when the app ends, and go when the user cancels the job.
struct Waiting {
    core: Arc<Core>,
    items: Vec<ItemRef>,
    options: String,
    /// The job has begun, or it never will.
    is_taken: Arc<Mutex<bool>>,
    has_begun: bool,
    /// The user does not want the rest.
    is_dropped: bool,
}

impl Waiting {
    fn new(core: &Arc<Core>, items: Vec<ItemRef>, options: &ScrapeOptions) -> Self {
        let options = serde_json::to_string(options).unwrap_or_default();
        Self { core: Arc::clone(core), items, options, is_taken: Arc::default(), has_begun: false, is_dropped: true }
    }

    /// Jobs before this one can take hours, and the app may not end properly. The caller does not wait for the disk.
    fn remember_soon(&self) {
        let (core, items) = (Arc::clone(&self.core), self.items.clone());
        let (options, is_taken) = (self.options.clone(), Arc::clone(&self.is_taken));
        self.core.jobs.runtime().spawn_blocking(move || {
            let is_taken = is_taken.lock().unwrap_or_else(PoisonError::into_inner);
            if !*is_taken && let Err(error) = core.store.add_waiting_matches(&items, &options) {
                tracing::warn!(%error, "the list of waiting matches could not be stored");
            }
        });
    }

    /// From now on [`Self::remember_soon`] adds nothing any more.
    fn take(&self) {
        *self.is_taken.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    fn begin(&mut self, core: &Core, library: LibraryId) -> mm_store::Result<()> {
        self.take();
        let mut seen = HashSet::new();
        self.items.retain(|item| seen.insert(*item));
        let mut of_artist: HashMap<ArtistId, Vec<AlbumId>> = HashMap::new();
        for album in core.store.stored_albums(library)? {
            of_artist.entry(album.artist_id).or_default().push(album.id);
        }
        let mut albums = Vec::new();
        for item in &self.items {
            let ItemRef::Artist(id) = item else { continue };
            if core.store.artist(*id)?.is_none_or(|artist| !artist.metadata.ids.is_empty()) {
                continue;
            }
            for album in of_artist.remove(id).unwrap_or_default() {
                let item = ItemRef::Album(album);
                let is_unknown = core.store.album(album)?.is_some_and(|album| !has_album_id(&album));
                // The user knows already that nothing certain was found.
                if is_unknown && !seen.contains(&item) && !core.store.needs_review(item)? {
                    albums.push(item);
                }
            }
        }
        self.items.splice(..0, albums);
        self.items.sort_by_key(|item| matches!(item, ItemRef::Artist(_)));
        core.store.add_waiting_matches(&self.items, &self.options)?;
        (self.has_begun, self.is_dropped) = (true, false);
        Ok(())
    }

    fn end(&mut self, is_cancelled: bool) {
        self.is_dropped = is_cancelled;
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.take();
        let store = &self.core.store;
        let done = if self.core.jobs.is_closed() {
            // Also a job that has not begun yet goes on with the next start.
            if self.has_begun { Ok(()) } else { store.add_waiting_matches(&self.items, &self.options) }
        } else if self.is_dropped {
            store.remove_waiting_matches(&self.items)
        } else {
            Ok(())
        };
        if let Err(error) = done {
            tracing::warn!(%error, "the list of waiting matches could not be stored");
        }
    }
}

fn has_album_id(album: &Album) -> bool {
    !album.metadata.ids.iter().all(|id| id.provider.is_artist())
}

fn run(
    core: &Arc<Core>,
    library: LibraryId,
    items: &[ItemRef],
    options: &ScrapeOptions,
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let sources = MusicSources::new(core, &scope);
    if sources.is_empty() {
        return Err(Stop::failed("", ErrorCode::Unauthorized));
    }
    let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
    let pace = Pace { start: Instant::now(), count, done: Mutex::new(0) };
    job.set_seconds_left(pace.seconds_left(0));
    job.set_progress(0, Some(count), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for matching");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let work = Music { core, library, options, job, connection: Connection::new(job), sources };
    // The albums first: they tell who their artists are.
    let begin = items.iter().position(|item| matches!(item, ItemRef::Artist(_))).unwrap_or(items.len());
    let (albums, artists) = items.split_at(begin);
    pool.install(|| {
        let result = [albums, artists].into_iter().try_for_each(|items| {
            items.par_iter().try_for_each(|item| {
                job.check()?;
                let label = label_of(&core.store, *item);
                let is_answered = job.guard(&label, || work.item(*item, &label)).transpose()?;
                // After a panic too, or it would come again with each start.
                if is_answered.unwrap_or(!core.jobs.is_closed()) {
                    core.store.remove_waiting_matches(&[*item])?;
                }
                job.set_seconds_left(pace.one_more());
                job.advance(|| label);
                Ok(())
            })
        });
        // The others are reported with the albums they are missing for.
        let problems = work.sources.outages.problems().into_iter();
        let is_final = |problem: &ItemError| !matches!(problem.code, ErrorCode::Network | ErrorCode::RateLimited);
        problems.filter(is_final).for_each(|problem| job.report(problem));
        result
    })
}

/// Tells how long a job still takes from how long it took so far.
struct Pace {
    start: Instant,
    count: u32,
    done: Mutex<u32>,
}

impl Pace {
    fn one_more(&self) -> u32 {
        let mut done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        *done += 1;
        self.seconds_left(*done)
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "positive, and nobody waits for years")]
    fn seconds_left(&self, done: u32) -> u32 {
        let spent = self.start.elapsed().as_secs_f64() + GUESS_WEIGHT * FIRST_GUESS;
        let each = spent / (f64::from(done) + GUESS_WEIGHT);
        (each * f64::from(self.count.saturating_sub(done))).round() as u32
    }
}

struct Music<'a> {
    core: &'a Core,
    library: LibraryId,
    options: &'a ScrapeOptions,
    job: &'a JobContext,
    connection: Connection<'a>,
    sources: MusicSources,
}

impl Music<'_> {
    /// Asks until the service has time. Only without a connection the job ends.
    fn ask<T>(
        &self,
        ask: impl AsyncFn() -> std::result::Result<T, ProviderError>,
    ) -> std::result::Result<std::result::Result<T, ProviderError>, Stop> {
        let is_lost = |error: &ProviderError| matches!(error, ProviderError::Offline | ProviderError::Unavailable);
        for _ in 0..MOST_PAUSES {
            let answer = self.connection.ask(&ask, is_lost)?;
            if !matches!(answer, Err(ProviderError::Busy | ProviderError::RateLimited)) {
                return Ok(answer);
            }
            let _pause = self.job.pause();
            self.job.wait(async { tokio::time::sleep(self.core.services.busy_pause()).await })?;
        }
        self.connection.ask(ask, is_lost)
    }

    /// `false` when the services gave no answer, so that the item waits for another try.
    fn item(&self, item: ItemRef, label: &str) -> std::result::Result<bool, Stop> {
        let core = self.core;
        let asked = Title::load(&core.store, item)?.filter(|title| title.library() == self.library);
        let Some(asked) = asked.filter(|title| !title.locked().all) else { return Ok(true) };
        match &asked {
            Title::Album(album) => {
                let facts = AlbumFacts::load(core, album)?;
                let answer = self.ask(async || self.sources.find_album(&facts).await)?;
                self.take(&asked, label, facts.query, answer, |found| {
                    apply::album(core, album, found, self.options, false)
                })
            }
            Title::Artist(artist) if !is_nobody(artist) => {
                let facts = ArtistFacts::load(core, artist)?;
                let answer = self.ask(async || self.sources.find_artist(&facts).await)?;
                self.take(&asked, label, facts.query, answer, |found| {
                    apply::artist(core, artist, found, self.options, false)
                })
            }
            _ => Ok(true),
        }
    }

    fn take<T>(
        &self,
        asked: &Title,
        label: &str,
        query: SearchQuery,
        answer: std::result::Result<Match<T>, ProviderError>,
        apply: impl FnOnce(T) -> mm_store::Result<std::result::Result<(), ErrorCode>>,
    ) -> std::result::Result<bool, Stop> {
        let (core, item) = (self.core, asked.item());
        let _changes = core.change_items();
        self.job.check()?;
        let mut missing = Vec::new();
        let refused = match answer {
            Ok(Match::Found(found, missed)) => {
                missing = missed;
                apply(*found)?.err()
            }
            Ok(Match::Unclear(candidates)) => {
                if Title::load(&core.store, item)?.is_none_or(|now| asked.is_outdated(&now)) {
                    Some(ErrorCode::ChangedMeanwhile)
                } else {
                    core.suggestions.keep(item, query, candidates);
                    identify::set_review(core, item, true)?;
                    Some(ErrorCode::NoMatch)
                }
            }
            Err(error) => {
                self.job.report(problem(item, label, error.code()));
                return Ok(!is_passing(error));
            }
        };
        self.job.items_changed(self.library);
        if let Some(code) = refused {
            self.job.report(problem(item, label, code));
        } else {
            for (source, code) in missing {
                self.job.report(problem(item, &format!("{label} ({})", name(&source)), code));
            }
        }
        Ok(true)
    }
}

/// Makes the album or artist the one with this id, whatever it was before.
pub fn pick(core: &Core, item: ItemRef, id: &ExternalId, options: &ScrapeOptions) -> Result<()> {
    let runtime = core.jobs.runtime();
    let title = Title::load(&core.store, item)?.ok_or(Error::NotFound)?;
    let library = title.library();
    let sources = MusicSources::new(core, &Scope::load(&core.store, library)?);
    let applied = match &title {
        Title::Album(album) => {
            let facts = AlbumFacts::load(core, album)?;
            let found = runtime.block_on(sources.album(id, &facts.query))?;
            let _changes = core.change_items();
            apply::album(core, album, found, options, true)?
        }
        Title::Artist(artist) => {
            let found = runtime.block_on(sources.artist(id))?;
            let _changes = core.change_items();
            apply::artist(core, artist, found, options, true)?
        }
        _ => return Err(Error::NoMatch),
    };
    applied.map_err(|code| if code == ErrorCode::ChangedMeanwhile { Error::Locked } else { Error::NotFound })?;
    core.store.remove_waiting_matches(&[item])?;
    core.events.send(AppEvent::ItemsChanged(library));
    Ok(())
}

/// What is searched for an album or artist.
pub fn query_of(core: &Core, item: ItemRef) -> Result<Option<SearchQuery>> {
    Ok(match Title::load(&core.store, item)? {
        Some(Title::Album(album)) => Some(AlbumFacts::load(core, &album)?.query),
        Some(Title::Artist(artist)) => Some(ArtistFacts::load(core, &artist)?.query),
        _ => None,
    })
}

/// What the user can choose from.
pub fn suggest(core: &Core, item: ItemRef) -> Result<Vec<SearchResult>> {
    let title = Title::load(&core.store, item)?.ok_or(Error::NotFound)?;
    let sources = MusicSources::new(core, &Scope::load(&core.store, title.library())?);
    let runtime = core.jobs.runtime();
    Ok(match &title {
        Title::Album(album) => runtime.block_on(sources.suggest_albums(&AlbumFacts::load(core, album)?))?,
        Title::Artist(artist) => runtime.block_on(sources.suggest_artists(&ArtistFacts::load(core, artist)?))?,
        _ => Vec::new(),
    })
}

/// The pictures of the artists it can be, which the job leaves out to be done sooner.
pub fn add_pictures(core: &Core, artist: ArtistId, results: &mut [SearchResult]) -> Result<()> {
    if results.iter().all(|result| result.poster_url.is_none()) {
        report(SearchStep::Pictures);
        let (library, _) = identify::place(core, ItemRef::Artist(artist))?;
        let sources = MusicSources::new(core, &Scope::load(&core.store, library)?);
        let images = core.services.artwork(&Provider::FanartTv, core.key_of(&Provider::FanartTv).as_deref());
        core.jobs.runtime().block_on(sources.add_pictures(images.as_deref(), results));
    }
    Ok(())
}

/// The title of `query` can also be a link to the album or artist.
pub fn search(core: &Core, item: ItemRef, query: &SearchQuery) -> Result<Vec<SearchResult>> {
    let (library, _) = identify::place(core, item)?;
    let sources = MusicSources::new(core, &Scope::load(&core.store, library)?);
    let is_album = matches!(item, ItemRef::Album(_));
    let mut query = query.clone();
    let mut own_title = String::new();
    if is_album {
        let known = query_of(core, item)?.unwrap_or_default();
        own_title = known.title;
        if query.tracks.is_empty() {
            query.tracks = known.tracks;
        }
    }
    let ids = ids_in(&query.title, is_album);
    let runtime = core.jobs.runtime();
    let results = runtime.block_on(async {
        for id in &ids {
            report(SearchStep::Searching(id.provider.clone()));
            let found = if is_album {
                by_album_id(&sources, id, &query, &own_title).await
            } else {
                by_artist_id(&sources, id).await
            };
            match found {
                Err(ProviderError::NotFound | ProviderError::UnsupportedId) => {}
                found => return found.map(|found| vec![found]),
            }
        }
        if !ids.is_empty() {
            report(SearchStep::Found(0));
            Ok(Vec::new())
        } else if is_album {
            sources.search_albums(&query).await
        } else {
            sources.search_artists(&query).await
        }
    });
    Ok(results?)
}

async fn by_album_id(
    sources: &MusicSources,
    id: &ExternalId,
    query: &SearchQuery,
    own_title: &str,
) -> std::result::Result<SearchResult, ProviderError> {
    // Its title is not a link.
    let query = SearchQuery { title: String::new(), ..query.clone() };
    let found = sources.album(id, &query).await?;
    let cover = found.artwork.into_iter().find_map(|image| image.preview_url.or(Some(image.url)));
    let edition_title = found.edition.as_deref().and_then(|text| edition_title(&found.metadata.title, text, own_title));
    let music = MusicFacts { note: found.edition, edition_title, ..MusicFacts::default() };
    Ok(SearchResult { music: Some(music), ..by_id(id, found.metadata.title, found.metadata.year, cover) })
}

/// "Dawn (Limited Edition)" for "CD, Album, Limited Edition + DVD". An addition that the album already has stays.
fn edition_title(title: &str, edition: &str, own_title: &str) -> Option<String> {
    let edition = edition.split([',', '+']).map(str::trim).find(|part| part.ends_with("Edition"))?;
    let base = base_title(own_title);
    if base != own_title.trim() && artist_key(base) == artist_key(base_title(title)) {
        return Some(own_title.to_owned());
    }
    (base_title(title) == title).then(|| format!("{title} ({edition})"))
}

async fn by_artist_id(sources: &MusicSources, id: &ExternalId) -> std::result::Result<SearchResult, ProviderError> {
    let found = sources.artist(id).await?;
    let picture = found.artwork.into_iter().find_map(|image| image.preview_url.or(Some(image.url)));
    Ok(by_id(id, found.metadata.name, year_of(found.metadata.formed.as_deref()), picture))
}

/// Of a date as text.
fn year_of(date: Option<&str>) -> Option<u16> {
    date?.get(..4)?.parse().ok()
}

fn by_id(id: &ExternalId, title: String, year: Option<u16>, poster_url: Option<String>) -> SearchResult {
    SearchResult {
        id: id.clone(),
        title,
        original_title: None,
        year,
        overview: None,
        poster_url,
        score: 1.0,
        reasons: Vec::new(),
        music: Some(MusicFacts::default()),
    }
}

/// The id in a link to one of the services, or an id of `MusicBrainz` alone.
fn ids_in(text: &str, is_album: bool) -> Vec<ExternalId> {
    let places: &[(&str, Provider)] = if is_album {
        &[
            ("musicbrainz.org/release/", Provider::MusicBrainzAlbum),
            ("musicbrainz.org/release-group/", Provider::MusicBrainzReleaseGroup),
            ("theaudiodb.com/album/", Provider::AudioDbAlbum),
            ("/master/", Provider::DiscogsMaster),
            ("/release/", Provider::DiscogsRelease),
        ]
    } else {
        &[
            ("musicbrainz.org/artist/", Provider::MusicBrainzArtist),
            ("theaudiodb.com/artist/", Provider::AudioDbArtist),
            ("/artist/", Provider::DiscogsArtist),
        ]
    };
    let text = text.trim();
    let of = |provider: &Provider, value: &str| ExternalId { provider: provider.clone(), value: value.to_owned() };
    for (place, provider) in places {
        // Discogs can have the language or the name before it: "discogs.com/de/release/1".
        let site =
            if place.starts_with('/') { text.split_once("discogs.com").map(|(_, rest)| rest) } else { Some(text) };
        let Some((_, rest)) = site.and_then(|site| site.split_once(place)) else { continue };
        // Discogs and TheAudioDB write the name behind the number.
        let is_end = |letter: char| {
            if place.starts_with("music") { matches!(letter, '/' | '?' | '#') } else { !letter.is_ascii_digit() }
        };
        let value = rest.split(is_end).next().unwrap_or_default();
        return if value.is_empty() { Vec::new() } else { vec![of(provider, value)] };
    }
    let is_id = text.len() == 36
        && text.bytes().filter(|byte| *byte == b'-').count() == 4
        && text.bytes().all(|byte| byte == b'-' || byte.is_ascii_hexdigit());
    let of_musicbrainz = places.iter().filter(|(place, _)| is_id && place.starts_with("music"));
    of_musicbrainz.map(|(_, provider)| of(provider, text)).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn an_edition_becomes_a_part_of_the_title() {
        let of = |title: &str, edition: &str, own: &str| edition_title(title, edition, own);
        let limited = "CD, Album, Limited Edition + DVD";
        assert_eq!(of("Dawn", limited, "Dawn").as_deref(), Some("Dawn (Limited Edition)"));
        assert_eq!(of("Dawn", limited, "Dawn (Tour Edition)").as_deref(), Some("Dawn (Tour Edition)"));
        assert_eq!(of("Dawn", limited, "Dusk (Tour Edition)").as_deref(), Some("Dawn (Limited Edition)"));
        assert_eq!(of("Dawn", "CD, Album", "Dawn"), None);
        assert_eq!(of("Dawn (Deluxe Edition)", limited, "Dawn"), None);
    }

    #[test]
    fn links_and_ids_are_told_from_names() {
        let ids = |text: &str, is_album| {
            let ids = ids_in(text, is_album).into_iter();
            ids.map(|id| (id.provider, id.value)).collect::<Vec<_>>()
        };
        let id = "1b022e01-4da6-387b-8658-8678046e4cef";
        let group = (Provider::MusicBrainzReleaseGroup, id.to_owned());
        assert_eq!(
            ids(&format!("https://musicbrainz.org/release-group/{id}?tab=x"), true),
            std::slice::from_ref(&group)
        );
        assert_eq!(ids(id, true), [(Provider::MusicBrainzAlbum, id.to_owned()), group]);
        assert_eq!(ids(id, false), [(Provider::MusicBrainzArtist, id.to_owned())]);
        let discogs = "https://www.discogs.com/de/master/13814-Nirvana-Nevermind";
        assert_eq!(ids(discogs, true), [(Provider::DiscogsMaster, "13814".to_owned())]);
        let discogs = "https://www.discogs.com/Foxes-Dawn/release/501?ev=rr";
        assert_eq!(ids(discogs, true), [(Provider::DiscogsRelease, "501".to_owned())]);
        let discogs = "https://www.discogs.com/de/artist/7-Foxes";
        assert_eq!(ids(discogs, false), [(Provider::DiscogsArtist, "7".to_owned())]);
        let discogs = "https://www.discogs.com/master/13814-Nirvana-Nevermind";
        assert_eq!(ids(discogs, true), [(Provider::DiscogsMaster, "13814".to_owned())]);
        assert_eq!(ids(discogs, false), []);
        assert_eq!(ids("Songs about www.musicbrainz.org", true), []);
    }

    #[test]
    fn the_time_left_comes_from_the_pace_so_far() {
        let Some(start) = Instant::now().checked_sub(Duration::from_secs(1000)) else { return };
        let pace = |start, count| Pace { start, count, done: Mutex::new(0) };
        assert_eq!(pace(Instant::now(), 2500).seconds_left(0), 7500, "two hours before anything is known");
        let slow = pace(start, 2500).seconds_left(100);
        assert!((23_100..23_300).contains(&slow), "{slow}");
        assert_eq!(pace(start, 100).seconds_left(100), 0);
    }
}
