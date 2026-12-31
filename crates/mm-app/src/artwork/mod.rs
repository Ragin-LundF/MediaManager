//! Images of items: candidates of the providers, downloads and the user's own files.

mod actors;
mod embedded;
mod fetch;
mod place;

pub(crate) use place::rehearse;

use std::path::PathBuf;
use std::sync::Arc;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::ExternalId;
use mm_domain::movies::{Movie, MovieLayout, MovieSet};
use mm_domain::music::{Album, Artist};
use mm_domain::profile::{MediaServer, Profile};
use mm_domain::scraped::ScrapedShow;
use mm_domain::tv::{Episode, Season};
use mm_files::{DownloadedImage, ImageError, ImageKind, ThumbnailSource, ThumbnailWidth};
use rayon::prelude::*;

use crate::app::Core;
use crate::items::{Picked, Scope, label_of, problem, targets, videos};
use crate::jobs::{Connection, JobContext, Stop};
use crate::preview::with_files;
use crate::retry::{self, Task};
use crate::scrape::{JobSources, find_episode, is_other_title};
use crate::series::Series;
use crate::sets::{self, SetFolder};
use crate::{App, AppEvent, Error, Files, Reply, Result};
use actors::{Actor, Place};

const THREADS: usize = 4;
/// How many images are tried when one cannot be downloaded.
const TRIES: usize = 3;

/// Images to download.
#[derive(Debug)]
pub(crate) struct Order {
    item: ItemRef,
    /// The match the images are for. Seasons and episodes have that of their show.
    ids: Vec<ExternalId>,
    what: What,
}

#[derive(Debug)]
enum What {
    Images {
        kind: ArtworkKind,
        /// Best first. None at all takes away the images of another title.
        urls: Vec<String>,
        /// How many of them are wanted: more than one only of extra backgrounds.
        count: usize,
        /// The images of this kind that were there.
        before: Vec<Image>,
    },
    Actors(Vec<Actor>),
}

type Image = (MediaFileId, u64, Timestamp);

fn images(files: &[MediaFile], kind: ArtworkKind) -> Vec<Image> {
    let images = files.iter().filter(|file| file.role == FileRole::Artwork(kind) && !file.missing);
    let mut images: Vec<_> = images.map(|file| (file.id, file.size, file.modified)).collect();
    images.sort_unstable();
    images
}

impl Order {
    fn kind(&self) -> Option<ArtworkKind> {
        if let What::Images { kind, .. } = self.what { Some(kind) } else { None }
    }

    pub fn item(&self) -> ItemRef {
        self.item
    }

    /// Whether images of another title go to the trash.
    pub fn replaces(&self) -> bool {
        matches!(&self.what, What::Images { before, .. } if !before.is_empty())
    }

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
                if let Some((Ok(place), kind)) = SetFolder::of(store, &set)?.zip(self.kind())
                    && place::has_unknown_image(&place, kind)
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
            ItemRef::Album(id) => {
                let album = store.album(id)?.ok_or(Error::NotFound)?;
                (album.metadata.ids, album.locked, album.files)
            }
            ItemRef::Artist(id) => {
                let artist = store.artist(id)?.ok_or(Error::NotFound)?;
                (artist.metadata.ids, artist.locked, artist.files)
            }
            ItemRef::Track(_) => return Err(Error::NotFound),
        };
        let is_same_title =
            ids == self.ids || !is_other_title(&self.ids, &ids) && ids.iter().any(|id| self.ids.contains(id));
        let has_other_images =
            matches!(&self.what, What::Images { kind, before, .. } if images(&files, *kind) != *before);
        Ok(!is_same_title || locked.contains(LockableField::Artwork) || has_other_images)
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
    /// All images the providers have for an item, in order of preference per kind, after those in the files of an album. Fails with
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
        let load = || Ok(core.jobs.runtime().block_on(embedded::load(core, url))?.bytes);
        let image = core.thumbnails.get_or_create(&ThumbnailSource::Url(url), width, load);
        image.inspect_err(|error| tracing::debug!(%error, "no preview")).ok()
    }

    /// Saves an image under all names the servers of the profile read. The one it replaces goes to the trash; an extra
    /// background is one more. It gets the size and format the profile wants. Fails with
    /// [`crate::Error::UnusedArtwork`] when no server reads this kind.
    pub fn set_artwork(&self, item: ItemRef, kind: ArtworkKind, image: ImageChoice, files: Files) -> Reply<()> {
        self.run(move |core| {
            let image = files.answer(|| {
                let scope = Scope::load(&core.store, place::library_of(core, item)?)?;
                let image = match image {
                    ImageChoice::Url(url) => core.jobs.runtime().block_on(embedded::load(core, &url))?,
                    ImageChoice::File(path) => DownloadedImage::read(&path)?,
                };
                Ok(fitted(scope.profile(), image, false)?)
            })?;
            change(core, &files, item, kind, Some(&image))
        })
    }

    /// Moves the images of this kind to the trash.
    pub fn remove_artwork(&self, item: ItemRef, kind: ArtworkKind, files: Files) -> Reply<()> {
        self.run(move |core| change(core, &files, item, kind, None))
    }

    /// Downloads the best images for items that lack them: of `kinds`, or of those the profile wants, also of actors. A
    /// show includes its seasons and episodes. Items with locked artwork are left alone.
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
        let core = &shared.for_job(job);
        let scope = Scope::load(&core.store, library)?;
        let targets = targets(&core.store, &retry::only(&core.store, items, failed)?)?;
        let (connection, sources) = (Connection::new(job), JobSources::new(core, &scope, &targets));
        let result = in_parallel(&targets, job, |target| {
            let label = label_of(&core.store, target.item());
            let work = || match fetch::orders(core, &scope, &sources, target, kinds.as_deref(), &connection)? {
                Ok(orders) => orders.iter().try_for_each(|order| download(core, library, order, job)),
                Err(reason) => {
                    job.report(problem(target.item(), &label, reason));
                    Ok(())
                }
            };
            job.guard(&label, work).transpose()?;
            job.advance(|| label);
            Ok(())
        });
        sources.problems().into_iter().for_each(|problem| job.report(problem));
        result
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
        let shared = shared.for_job(job);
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
    let saved = match &order.what {
        What::Images { kind, urls, count, .. } => {
            let scope = Scope::load(&core.store, library)?;
            match images_of(core, scope.profile(), *kind, urls, *count, job)? {
                Ok(images) => save(core, order, |core| place::fill(core, order.item, *kind, &images)),
                Err(error) => Err(error.into()),
            }
        }
        What::Actors(actors) => images_of_actors(core, order, actors, job)?,
    };
    match saved {
        Ok(false) => {}
        Ok(true) => job.items_changed(library),
        Err(error) => job.report(failure(core, order.item, &error)),
    }
    Ok(())
}

/// Saves what was downloaded, unless the order is outdated: it may have waited for a long time.
fn save(core: &Core, order: &Order, save: impl FnOnce(&Core) -> Result<()>) -> Result<bool> {
    let _changes = core.change_items();
    if order.is_outdated(core)? {
        return Ok(false);
    }
    save(core).map(|()| true)
}

/// The first `count` images that can be used. An error only if there is none because of it.
fn images_of(
    core: &Core,
    profile: &Profile,
    kind: ArtworkKind,
    urls: &[String],
    count: usize,
    job: &JobContext,
) -> std::result::Result<std::result::Result<Vec<DownloadedImage>, ImageError>, Stop> {
    let mut images = Vec::new();
    let mut failure = None;
    for url in urls {
        if images.len() == count {
            break;
        }
        match job.wait(embedded::load(core, url))? {
            Ok(image) if kind == ArtworkKind::Extrafanart && image.width < profile.extra_fanart_min_width => {}
            Ok(image) => match fitted(profile, image, false) {
                Ok(image) => images.push(image),
                Err(error) => failure = Some(error),
            },
            Err(error) => failure = Some(error),
        }
    }
    Ok(failure.filter(|_| images.is_empty()).map_or(Ok(images), Err))
}

/// Each image is saved at once, because there can be hundreds.
fn images_of_actors(
    core: &Core,
    order: &Order,
    actors: &[Actor],
    job: &JobContext,
) -> std::result::Result<Result<bool>, Stop> {
    let missing = match Place::of(core, order.item).and_then(|place| place.missing(actors)) {
        Ok(missing) => missing,
        Err(error) => return Ok(Err(error)),
    };
    let mut result = Ok(());
    for actor in missing {
        let image = job.wait(core.services.download(&actor.url))?;
        let saved = image.map_err(Error::from).and_then(|image| {
            let place = Place::of(core, order.item)?;
            let image = fitted(place.scope.profile(), image, true)?;
            // The folder may have another name by now.
            save(core, order, |core| Place::of(core, order.item)?.save(core, actor, &image))
        });
        match saved {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => result = Err(error),
        }
    }
    // Nothing the library knows of has changed.
    Ok(result.map(|()| false))
}

/// The image as it is saved: not larger than the profile wants, and in a format its servers read.
fn fitted(
    profile: &Profile,
    image: DownloadedImage,
    is_actor: bool,
) -> std::result::Result<DownloadedImage, ImageError> {
    let to_jpeg = becomes_jpeg(profile, image.kind, is_actor);
    image.fitted(profile.max_image_side, to_jpeg)
}

/// Whether an image of this kind is saved as JPEG, unless it is see-through. Plex reads no WebP at all, and Kodi none of
/// actors. With a limit for the size every WebP is, so that its name is known before its size.
fn becomes_jpeg(profile: &Profile, kind: ImageKind, is_actor: bool) -> bool {
    match kind {
        ImageKind::Jpeg => false,
        ImageKind::Png => profile.converts_to_jpeg,
        ImageKind::WebP => {
            let is_unread = is_actor || profile.servers.contains(&MediaServer::Plex);
            profile.converts_to_jpeg || profile.max_image_side.is_some() || is_unread
        }
    }
}

fn failure(core: &Core, item: ItemRef, error: &crate::Error) -> ItemError {
    let reason = match error {
        crate::Error::File(reason) => *reason,
        crate::Error::NotFound => ErrorCode::NotFound,
        crate::Error::FilesChanged => ErrorCode::Changed,
        _ => ErrorCode::Internal,
    };
    problem(item, &label_of(&core.store, item), reason)
}

fn change(core: &Core, files: &Files, item: ItemRef, kind: ArtworkKind, image: Option<&DownloadedImage>) -> Result<()> {
    let changed = with_files(core, files, item, |core| {
        let library = place::change(core, item, kind, image)?;
        core.events.send(AppEvent::ItemsChanged(library));
        Ok::<_, Error>(())
    });
    changed?.ok_or(Error::FilesChanged)
}

/// What an item lacks and the candidates have.
struct Wanted<'a> {
    scope: &'a Scope,
    kinds: Option<&'a [ArtworkKind]>,
    /// The present images are of another title.
    replaces: bool,
}

impl Wanted<'_> {
    fn kinds(&self) -> Vec<ArtworkKind> {
        match self.kinds {
            Some(kinds) => kinds.to_vec(),
            None => self.scope.profile().artwork.iter().copied().collect(),
        }
    }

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
        let profile = self.scope.profile();
        let orders = self.kinds().into_iter().filter(|kind| is_used(*kind)).filter_map(|kind| {
            let before = images(files, kind);
            let of_kind = |kind| candidates.iter().filter(move |candidate| candidate.kind == kind);
            let (urls, count): (Vec<_>, _) = if kind == ArtworkKind::Extrafanart {
                let is_wide = |candidate: &&ArtworkCandidate| {
                    candidate.width.is_none_or(|width| width >= profile.extra_fanart_min_width)
                };
                let count = usize::from(profile.extra_fanart_count);
                // The best one is the main background.
                (of_kind(ArtworkKind::Fanart).skip(1).filter(is_wide).take(count + TRIES - 1).collect(), count)
            } else {
                (of_kind(kind).take(TRIES).collect(), 1)
            };
            let urls: Vec<String> = urls.into_iter().map(|candidate| candidate.url.clone()).collect();
            let is_needed = if before.is_empty() { !urls.is_empty() } else { self.replaces };
            is_needed.then(|| Order { item, ids: ids.to_vec(), what: What::Images { kind, urls, count, before } })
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
    let (item, ids) = (ItemRef::Movie(movie.id), &movie.metadata.ids);
    let mut orders = wanted.orders(item, ids, &movie.locked, &movie.files, candidates, |kind| {
        !place::movie_names(scope, movie, kind, "jpg", 1).is_empty()
    });
    // Between other movies nobody knows whose actors they are.
    if kinds.is_none() && movie.layout != MovieLayout::SharedFolder {
        orders.extend(actors::order(scope.profile(), item, ids, &movie.locked, &movie.metadata.cast));
    }
    orders
}

/// The wanted kinds that an album has no image of.
fn lacking(scope: &Scope, album: &Album, kinds: Option<&[ArtworkKind]>) -> Vec<ArtworkKind> {
    let mut lacking = Wanted { scope, kinds, replaces: false }.kinds();
    lacking.retain(|kind| {
        !album.locked.contains(LockableField::Artwork)
            && images(&album.files, *kind).is_empty()
            && !place::album_names(scope, *kind, "jpg").is_empty()
    });
    lacking
}

pub(crate) fn for_album(
    scope: &Scope,
    album: &Album,
    candidates: &[ArtworkCandidate],
    kinds: Option<&[ArtworkKind]>,
) -> Vec<Order> {
    let wanted = Wanted { scope, kinds, replaces: false };
    let (item, ids) = (ItemRef::Album(album.id), &album.metadata.ids);
    wanted.orders(item, ids, &album.locked, &album.files, candidates, |kind| {
        !place::album_names(scope, kind, "jpg").is_empty()
    })
}

pub(crate) fn for_artist(
    scope: &Scope,
    artist: &Artist,
    candidates: &[ArtworkCandidate],
    kinds: Option<&[ArtworkKind]>,
) -> Vec<Order> {
    let wanted = Wanted { scope, kinds, replaces: false };
    let (item, ids) = (ItemRef::Artist(artist.id), &artist.metadata.ids);
    wanted.orders(item, ids, &artist.locked, &artist.files, candidates, |kind| {
        !place::artist_names(scope, kind, "jpg").is_empty()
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
    // The images of the providers are for the seasons of the usual order.
    let is_usual = show.alternative.is_none();
    let is_picked = |season: &&Season| is_usual && picked.seasons.contains(&season.id);
    for season in series.seasons.iter().filter(is_picked).filter(has_video) {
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
    if kinds.is_none() {
        let has_video = |episode: &&Episode| videos(&episode.files).next().is_some();
        let guests = series.episodes.iter().filter(|episode| picked.episodes.contains(&episode.id)).filter(has_video);
        let cast = show.metadata.cast.iter().filter(|_| picked.show);
        let cast = cast.chain(guests.flat_map(|episode| &episode.metadata.cast));
        orders.extend(actors::order(scope.profile(), ItemRef::Show(show.id), &show.metadata.ids, &show.locked, cast));
    }
    orders
}
