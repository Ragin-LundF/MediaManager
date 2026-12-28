//! Images of items: candidates of the providers, downloads and the user's own files.

mod fetch;
mod place;

use std::path::PathBuf;
use std::sync::Arc;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::ExternalId;
use mm_domain::movies::{Movie, MovieSet};
use mm_domain::scraped::ScrapedShow;
use mm_domain::tv::Season;
use mm_files::{DownloadedImage, ThumbnailSource, ThumbnailWidth};
use rayon::prelude::*;

use crate::app::Core;
use crate::items::{Picked, Scope, label_of, problem, targets, videos};
use crate::jobs::{Connection, JobContext, Stop};
use crate::retry::{self, Task};
use crate::scrape::{find_episode, is_other_title};
use crate::series::Series;
use crate::sets::{self, SetFolder};
use crate::{App, AppEvent, Error, Reply, Result};

const THREADS: usize = 4;
/// How many images are tried when one cannot be downloaded.
const TRIES: usize = 3;

/// An image to download.
#[derive(Debug)]
pub(crate) struct Order {
    item: ItemRef,
    kind: ArtworkKind,
    /// Best first. None at all takes away the image of another title.
    urls: Vec<String>,
    /// The match the image is for. Seasons and episodes have that of their show.
    ids: Vec<ExternalId>,
    /// The images of this kind that were there.
    images: Vec<Image>,
}

type Image = (MediaFileId, u64, Timestamp);

fn images(files: &[MediaFile], kind: ArtworkKind) -> Vec<Image> {
    let images = files.iter().filter(|file| file.role == FileRole::Artwork(kind) && !file.missing);
    let mut images: Vec<_> = images.map(|file| (file.id, file.size, file.modified)).collect();
    images.sort_unstable();
    images
}

impl Order {
    /// Whether the user picked an image, corrected the match or locked the artwork since the order. The caller holds
    /// `Core::change_items`.
    fn is_outdated(&self, core: &Core) -> Result<bool> {
        let store = &core.store;
        let (ids, locked, files) = match self.item {
            ItemRef::Movie(id) => {
                let movie = store.movie(id)?.ok_or(Error::NotFound)?;
                (movie.metadata.ids, movie.locked, movie.files)
            }
            ItemRef::MovieSet(id) => {
                let set = sets::find(store, id)?.ok_or(Error::NotFound)?;
                if let Some(Ok(place)) = SetFolder::of(store, &set)?
                    && place::has_unknown_image(&place, self.kind)
                {
                    return Ok(true);
                }
                (set.ids, set.locked, set.files)
            }
            ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
                let show = store.show_of(self.item)?.ok_or(Error::NotFound)?;
                let show = store.show(show)?.ok_or(Error::NotFound)?;
                let (locked, files) = match self.item {
                    ItemRef::Season(id) => {
                        let season = store.seasons(show.id)?.into_iter().find(|season| season.id == id);
                        season.map(|season| (season.locked, season.files)).ok_or(Error::NotFound)?
                    }
                    ItemRef::Episode(id) => {
                        store.episode(id)?.map(|episode| (episode.locked, episode.files)).ok_or(Error::NotFound)?
                    }
                    _ => (show.locked, show.files),
                };
                (show.metadata.ids, locked, files)
            }
        };
        let is_same_title =
            ids == self.ids || !is_other_title(&self.ids, &ids) && ids.iter().any(|id| self.ids.contains(id));
        Ok(!is_same_title || locked.contains(LockableField::Artwork) || images(&files, self.kind) != self.images)
    }
}

/// Where an image comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageChoice {
    /// Of a candidate, or typed by the user.
    Url(String),
    /// Any image file; it is copied.
    File(PathBuf),
}

impl App {
    /// All images the providers have for an item, in order of preference per kind. Fails with
    /// [`crate::Error::NoMatch`] when the item is not identified yet.
    pub fn artwork_candidates(&self, item: ItemRef) -> Reply<Vec<ArtworkCandidate>> {
        self.run(move |core| fetch::candidates(core, item))
    }

    /// A small copy of an image from the internet, at most `width` wide; for candidates use
    /// `ArtworkCandidate::preview_url`. `None` when it cannot be loaded.
    ///
    /// **Blocks** while it downloads, so call it on a worker thread.
    #[must_use]
    pub fn preview_image(&self, url: &str, width: ThumbnailWidth) -> Option<PathBuf> {
        let core = &self.core;
        let load = || Ok(core.jobs.runtime().block_on(core.services.download(url))?.bytes);
        let image = core.thumbnails.get_or_create(&ThumbnailSource::Url(url), width, load);
        image.inspect_err(|error| tracing::debug!(%error, "no preview")).ok()
    }

    /// Saves an image under all names the servers of the profile read. The one it replaces goes to the trash. Fails with
    /// [`crate::Error::UnusedArtwork`] when no server reads this kind.
    pub fn set_artwork(&self, item: ItemRef, kind: ArtworkKind, image: ImageChoice) -> Reply<()> {
        self.run(move |core| {
            let image = match image {
                ImageChoice::Url(url) => core.jobs.runtime().block_on(core.services.download(&url))?,
                ImageChoice::File(path) => DownloadedImage::read(&path)?,
            };
            change(core, item, kind, Some(&image))
        })
    }

    /// Moves the images of this kind to the trash.
    pub fn remove_artwork(&self, item: ItemRef, kind: ArtworkKind) -> Reply<()> {
        self.run(move |core| change(core, item, kind, None))
    }

    /// Downloads the best images for items that lack them: of `kinds`, or of those the profile wants. A show includes
    /// its seasons and episodes. Items with locked artwork are left alone.
    pub fn start_artwork(&self, library: LibraryId, items: Vec<ItemRef>, kinds: Option<Vec<ArtworkKind>>) -> JobId {
        start(&self.core, library, items, kinds, None)
    }
}

/// `failed`: only those of `items` that had problems.
pub(crate) fn start(
    core: &Arc<Core>,
    library: LibraryId,
    items: Vec<ItemRef>,
    kinds: Option<Vec<ArtworkKind>>,
    failed: Option<Vec<ItemRef>>,
) -> JobId {
    let task = Task::Artwork(library, items.clone(), kinds.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Artwork, Some(library), move |job| {
        let core = &shared;
        let scope = Scope::load(&core.store, library)?;
        let targets = targets(&core.store, &retry::only(&core.store, items, failed)?)?;
        let connection = Connection::new(job);
        in_parallel(&targets, job, |target| {
            let label = label_of(&core.store, target.item());
            let work = || match fetch::orders(core, &scope, target, kinds.as_deref(), &connection)? {
                Ok(orders) => orders.iter().try_for_each(|order| download(core, library, order, job)),
                Err(reason) => {
                    job.report(problem(target.item(), &label, reason));
                    Ok(())
                }
            };
            job.guard(&label, work).transpose()?;
            job.advance(|| label);
            Ok(())
        })
    });
    core.jobs.keep_task(id, task);
    id
}

/// Starts the download of what a scrape found, if there is any.
pub(crate) fn start_found(core: &Arc<Core>, library: LibraryId, orders: Vec<Order>) {
    if !orders.is_empty() {
        start_orders(core, library, orders.into(), None);
    }
}

/// `failed`: only the images of items that had problems.
pub(crate) fn start_orders(
    core: &Arc<Core>,
    library: LibraryId,
    orders: Arc<[Order]>,
    failed: Option<Vec<ItemRef>>,
) -> JobId {
    let task = Task::Orders(library, Arc::clone(&orders));
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Artwork, Some(library), move |job| {
        let is_wanted = |order: &&Order| failed.as_ref().is_none_or(|failed| failed.contains(&order.item));
        let orders: Vec<&Order> = orders.iter().filter(is_wanted).collect();
        in_parallel(&orders, job, |order| {
            let label = label_of(&shared.store, order.item);
            job.guard(&label, || download(&shared, library, order, job)).transpose()?;
            job.advance(|| label);
            Ok(())
        })
    });
    core.jobs.keep_task(id, task);
    id
}

fn in_parallel<T: Sync>(
    work: &[T],
    job: &JobContext,
    each: impl Fn(&T) -> std::result::Result<(), Stop> + Sync,
) -> std::result::Result<(), Stop> {
    job.set_progress(0, u32::try_from(work.len()).ok(), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for downloads");
        Stop::failed("", ErrorCode::Internal)
    })?;
    pool.install(|| {
        work.par_iter().try_for_each(|item| {
            job.check()?;
            each(item)
        })
    })
}

fn download(core: &Core, library: LibraryId, order: &Order, job: &JobContext) -> std::result::Result<(), Stop> {
    let mut result = Ok(None);
    for url in &order.urls {
        result = job.wait(core.services.download(url))?.map(Some);
        if result.is_ok() {
            break;
        }
    }
    let saved = result.map_err(crate::Error::from).and_then(|image| {
        let _changes = core.change_items();
        // It may have waited for a long time.
        if order.is_outdated(core)? {
            return Ok(None);
        }
        place::change(core, order.item, order.kind, image.as_ref()).map(Some)
    });
    match saved {
        Ok(None) => {}
        Ok(Some(_)) => job.items_changed(library),
        Err(error) => job.report(failure(core, order.item, &error)),
    }
    Ok(())
}

fn failure(core: &Core, item: ItemRef, error: &crate::Error) -> ItemError {
    let reason = match error {
        crate::Error::File(reason) => *reason,
        crate::Error::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::Internal,
    };
    problem(item, &label_of(&core.store, item), reason)
}

fn change(core: &Core, item: ItemRef, kind: ArtworkKind, image: Option<&DownloadedImage>) -> Result<()> {
    let _changes = core.change_items();
    let library = place::change(core, item, kind, image)?;
    core.events.send(AppEvent::ItemsChanged(library));
    Ok(())
}

/// What an item lacks and the candidates have.
struct Wanted<'a> {
    scope: &'a Scope,
    kinds: Option<&'a [ArtworkKind]>,
    /// The present images are of another title.
    replaces: bool,
}

impl Wanted<'_> {
    fn orders(
        &self,
        item: ItemRef,
        ids: &[ExternalId],
        locked: &LockedFields,
        files: &[MediaFile],
        candidates: &[ArtworkCandidate],
        is_used: impl Fn(ArtworkKind) -> bool,
    ) -> Vec<Order> {
        if locked.contains(LockableField::Artwork) {
            return Vec::new();
        }
        let kinds: Vec<ArtworkKind> = match self.kinds {
            Some(kinds) => kinds.to_vec(),
            None => self.scope.profile().artwork.iter().copied().collect(),
        };
        let orders = kinds.into_iter().filter(|kind| *kind != ArtworkKind::Extrafanart && is_used(*kind));
        let orders = orders.filter_map(|kind| {
            let images = images(files, kind);
            let urls = candidates.iter().filter(|candidate| candidate.kind == kind).take(TRIES);
            let urls: Vec<String> = urls.map(|candidate| candidate.url.clone()).collect();
            let is_needed = if images.is_empty() { !urls.is_empty() } else { self.replaces };
            is_needed.then(|| Order { item, kind, urls, ids: ids.to_vec(), images })
        });
        orders.collect()
    }
}

pub(crate) fn for_movie(
    scope: &Scope,
    movie: &Movie,
    candidates: &[ArtworkCandidate],
    kinds: Option<&[ArtworkKind]>,
    replaces: bool,
) -> Vec<Order> {
    let wanted = Wanted { scope, kinds, replaces };
    wanted.orders(ItemRef::Movie(movie.id), &movie.metadata.ids, &movie.locked, &movie.files, candidates, |kind| {
        !place::movie_names(scope, movie, kind, "jpg", 1).is_empty()
    })
}

pub(crate) fn for_set(
    core: &Core,
    set: &MovieSet,
    candidates: &[ArtworkCandidate],
    kinds: Option<&[ArtworkKind]>,
) -> mm_store::Result<Vec<Order>> {
    let Some(Ok(folder)) = SetFolder::of(&core.store, set)? else { return Ok(Vec::new()) };
    let wanted = Wanted { scope: &folder.scope, kinds, replaces: false };
    Ok(wanted.orders(ItemRef::MovieSet(set.id), &set.ids, &set.locked, &set.files, candidates, |kind| {
        !place::set_names(&folder.scope, kind, "jpg").is_empty()
    }))
}

/// For the picked parts of a show.
pub(crate) fn for_series(
    scope: &Scope,
    series: &Series,
    picked: &Picked,
    scraped: &ScrapedShow,
    kinds: Option<&[ArtworkKind]>,
    replaces: bool,
) -> Vec<Order> {
    let wanted = Wanted { scope, kinds, replaces };
    let show = &series.show;
    let mut orders = Vec::new();
    if picked.show {
        orders.extend(wanted.orders(
            ItemRef::Show(show.id),
            &show.metadata.ids,
            &show.locked,
            &show.files,
            &scraped.artwork,
            |kind| !place::show_names(scope, kind, "jpg", 1).is_empty(),
        ));
    }
    let has_video = |season: &&Season| {
        let mut episodes = series.episodes.iter().filter(|episode| videos(&episode.files).next().is_some());
        episodes.any(|episode| series.number_of(episode).is_some_and(|number| number.season == season.number))
    };
    for season in series.seasons.iter().filter(|season| picked.seasons.contains(&season.id)).filter(has_video) {
        let found = scraped.seasons.iter().find(|found| found.number == season.number);
        let candidates = found.map_or(&[][..], |found| &found.artwork);
        orders.extend(wanted.orders(
            ItemRef::Season(season.id),
            &show.metadata.ids,
            &season.locked,
            &season.files,
            candidates,
            |kind| !place::season_names(scope, series, season.number, kind, "jpg").is_empty(),
        ));
    }
    // One image for all episodes of a file.
    for group in series.groups() {
        let episode = &series.episodes[group[0]];
        if !group.iter().any(|index| picked.episodes.contains(&series.episodes[*index].id)) {
            continue;
        }
        let found = find_episode(episode, show.order, &scraped.episodes);
        let candidates = found.map_or(&[][..], |position| &scraped.episodes[position].artwork);
        orders.extend(wanted.orders(
            ItemRef::Episode(episode.id),
            &show.metadata.ids,
            &episode.locked,
            &episode.files,
            candidates,
            |kind| !place::episode_names(scope, episode, kind, "jpg").is_empty(),
        ));
    }
    orders
}
