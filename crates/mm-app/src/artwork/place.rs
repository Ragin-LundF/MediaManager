//! Saves images next to the videos.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, RootId};
use mm_domain::jobs::ErrorCode;
use mm_domain::movies::Movie;
use mm_domain::profile::Profile;
use mm_domain::tv::Episode;
use mm_files::{DownloadedImage, FileError, ImageKind, LibraryRoot};
use mm_naming::names::{
    Image, MoviePlace, album_artwork, artist_artwork, episode_artwork, movie_artwork, season_artwork, set_artwork,
    show_artwork, video_bases,
};

use super::actors::Place;
use super::{Order, What, becomes_jpeg};
use crate::app::Core;
use crate::items::{Scope, videos, write_file};
use crate::series::Series;
use crate::sets::{self, SetFolder};
use crate::{Error, Result};

const EXTENSIONS: [&str; 3] = ["jpg", "png", "webp"];

pub fn movie_names(scope: &Scope, movie: &Movie, kind: ArtworkKind, extension: &str, number: u32) -> Vec<String> {
    movie_artwork(scope.profile(), &MoviePlace::of(movie), Image { kind, extension, number })
}

pub fn show_names(scope: &Scope, kind: ArtworkKind, extension: &str, number: u32) -> Vec<String> {
    show_artwork(scope.profile(), Image { kind, extension, number })
}

pub fn season_names(scope: &Scope, series: &Series, season: u32, kind: ArtworkKind, extension: &str) -> Vec<String> {
    let folder = series.season_folder(season);
    season_artwork(scope.profile(), season, folder.as_deref(), Image { kind, extension, number: 1 })
}

pub fn episode_names(scope: &Scope, episode: &Episode, kind: ArtworkKind, extension: &str) -> Vec<String> {
    let bases = video_bases(&episode.files).into_iter();
    bases.flat_map(|base| episode_artwork(scope.profile(), &base, Image { kind, extension, number: 1 })).collect()
}

pub fn set_names(scope: &Scope, kind: ArtworkKind, extension: &str) -> Vec<String> {
    set_artwork(scope.profile(), Image { kind, extension, number: 1 })
}

pub fn album_names(scope: &Scope, kind: ArtworkKind, extension: &str) -> Vec<String> {
    album_artwork(scope.profile(), Image { kind, extension, number: 1 }).into_iter().collect()
}

pub fn artist_names(scope: &Scope, kind: ArtworkKind, extension: &str) -> Vec<String> {
    artist_artwork(scope.profile(), Image { kind, extension, number: 1 }).into_iter().collect()
}

/// The library whose rules count for the images of an item.
pub fn library_of(core: &Core, item: ItemRef) -> Result<LibraryId> {
    let store = &core.store;
    Ok(match item {
        ItemRef::Movie(id) => store.movie(id)?.ok_or(Error::NotFound)?.library_id,
        ItemRef::MovieSet(id) => {
            let set = sets::find(store, id)?.ok_or(Error::NotFound)?;
            SetFolder::of(store, &set)?.ok_or(Error::UnusedArtwork)??.scope.library.id
        }
        ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
            let show = store.show_of(item)?.ok_or(Error::NotFound)?;
            store.show(show)?.ok_or(Error::NotFound)?.library_id
        }
        ItemRef::Album(id) => store.album(id)?.ok_or(Error::NotFound)?.library_id,
        ItemRef::Artist(id) => store.artist(id)?.ok_or(Error::NotFound)?.library_id,
        ItemRef::Track(_) => return Err(Error::NotFound),
    })
}

/// Saves the image of an item, or takes it away without one, as the user said. The caller holds `Core::change_items`.
pub fn change(core: &Core, item: ItemRef, kind: ArtworkKind, image: Option<&DownloadedImage>) -> Result<LibraryId> {
    Swap { core, kind, image, is_automatic: false }.of(item)
}

/// Gives an item exactly these images of a kind, for which it has none or those of another title. Extra backgrounds stay
/// when there are no new ones, or when their names are not of the app. The caller holds `Core::change_items`.
pub fn fill(core: &Core, item: ItemRef, kind: ArtworkKind, images: &[DownloadedImage]) -> Result<()> {
    let swap = |image| Swap { core, kind, image, is_automatic: true }.of(item).map(drop);
    if images.is_empty() != (kind == ArtworkKind::Extrafanart) {
        swap(None)?;
    }
    images.iter().try_for_each(|image| swap(Some(image)))
}

/// Notes in a rehearsal what the job that downloads these images will do. The link tells what kind of file it will be;
/// if the image is of another kind after all, only the end of its name is different, and it replaces no other file.
pub fn rehearse(core: &Core, orders: &[Order]) {
    core.note_later(true);
    for order in orders {
        let noted = match &order.what {
            What::Images { kind, urls, count, .. } => library_of(core, order.item).and_then(|library| {
                let scope = Scope::load(&core.store, library)?;
                let images = urls.iter().take(*count).map(|url| expected(scope.profile(), url, Some(*kind)));
                fill(core, order.item, *kind, &images.collect::<Vec<_>>())
            }),
            What::Actors(actors) => Place::of(core, order.item).and_then(|place| {
                let mut missing = place.missing(actors)?.into_iter();
                missing
                    .try_for_each(|actor| place.save(core, actor, &expected(place.scope.profile(), &actor.url, None)))
            }),
        };
        if let Err(error) = noted {
            tracing::debug!(%error, "no preview of an image");
        }
    }
    core.note_later(false);
}

/// What the image behind a link will be, as far as the link tells. `None` as kind stands for an actor.
fn expected(profile: &Profile, url: &str, artwork: Option<ArtworkKind>) -> DownloadedImage {
    let is = |extension| url.to_lowercase().ends_with(extension);
    let kind = if is(".png") {
        ImageKind::Png
    } else if is(".webp") {
        ImageKind::WebP
    } else {
        ImageKind::Jpeg
    };
    let is_see_through = matches!(
        artwork,
        Some(ArtworkKind::Clearlogo | ArtworkKind::Clearart | ArtworkKind::Disc | ArtworkKind::Characterart)
    );
    let kind = match becomes_jpeg(profile, kind, artwork.is_none()) {
        true if is_see_through => ImageKind::Png,
        true => ImageKind::Jpeg,
        false => kind,
    };
    DownloadedImage { bytes: Vec::new(), kind, width: 0, height: 0 }
}

/// Whether an image of a set is on the disk that the library cannot remember, because its folder is outside of it.
pub fn has_unknown_image(place: &SetFolder, kind: ArtworkKind) -> bool {
    let mut names = EXTENSIONS.into_iter().flat_map(|extension| set_names(&place.scope, kind, extension));
    place.root_id.is_none()
        && names.any(|name| place.root.resolve(&place.folder.join(name)).is_ok_and(|path| path.exists()))
}

struct Swap<'a> {
    core: &'a Core,
    kind: ArtworkKind,
    image: Option<&'a DownloadedImage>,
    /// A job does it, and nobody was shown each file: what the library does not know stays.
    is_automatic: bool,
}

impl Swap<'_> {
    fn of(&self, item: ItemRef) -> Result<LibraryId> {
        let Self { core, kind, image, .. } = *self;
        let store = &core.store;
        let extension = image.map_or("jpg", |image| image.kind.extension());
        match item {
            ItemRef::Movie(id) => {
                let mut movie = store.movie(id)?.ok_or(Error::NotFound)?;
                core.note_title(&movie.metadata.title);
                let scope = Scope::load(store, movie.library_id)?;
                let root = scope.open_root(movie.root_id)?;
                let names = |extension: &str, number| movie_names(&scope, &movie, kind, extension, number);
                let new = names(extension, free_number(core, (&root, &movie.folder), kind, names));
                let old = self.replaced(&movie.folder, &movie.files, names);
                let result = self.run((&root, movie.root_id), &movie.folder, &new, &old, &mut movie.files);
                store.save_movies(std::slice::from_ref(&movie))?;
                result.map(|()| movie.library_id)
            }
            ItemRef::MovieSet(id) => {
                let mut set = sets::find(store, id)?.ok_or(Error::NotFound)?;
                core.note_title(&set.name);
                // Without a folder for sets there is no place for its images.
                let place = SetFolder::of(store, &set)?.ok_or(Error::UnusedArtwork)??;
                let names = set_names(&place.scope, kind, extension);
                let root_id = place.root_id.unwrap_or(RootId::NEW);
                // Files that cannot be moved are no reason to have no image; the log has them.
                sets::gather(core, &place, &mut set)?;
                if image.is_some() && !names.is_empty() {
                    core.create_folders(&place.root, &place.folder)?;
                }
                let old = self.replaced(&place.folder, &set.files, |_, _| Vec::new());
                let result = self.run((&place.root, root_id), &place.folder, &names, &old, &mut set.files);
                if place.root_id.is_some() {
                    store.save_movie_sets(std::slice::from_ref(&set))?;
                }
                result.map(|()| place.scope.library.id)
            }
            ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
                let show = store.show_of(item)?.ok_or(Error::NotFound)?;
                let mut series = Series::load(store, show)?.ok_or(Error::NotFound)?;
                core.note_title(&series.show.metadata.title);
                let scope = Scope::load(store, series.show.library_id)?;
                let root = scope.open_root(series.show.root_id)?;
                let result = self.in_series(&scope, (&root, series.show.root_id), &mut series, item, extension)?;
                result.map(|()| series.show.library_id)
            }
            ItemRef::Album(id) => {
                let mut album = store.album(id)?.ok_or(Error::NotFound)?;
                core.note_title(&album.metadata.title);
                if !store.album_has_own_folder(&album)? {
                    return Err(Error::File(ErrorCode::NoOwnFolder));
                }
                let scope = Scope::load(store, album.library_id)?;
                let root = scope.open_root(album.root_id)?;
                let names = album_names(&scope, kind, extension);
                let old = self.replaced(&album.folder, &album.files, |_, _| Vec::new());
                let result = self.run((&root, album.root_id), &album.folder, &names, &old, &mut album.files);
                let (library, tracks) = (album.library_id, store.tracks(id)?);
                store.save_albums(&[(album, tracks)])?;
                result.map(|()| library)
            }
            ItemRef::Artist(id) => {
                let mut artist = store.artist(id)?.ok_or(Error::NotFound)?;
                core.note_title(&artist.metadata.name);
                let is_own = store.artist_has_own_folder(&artist)?;
                let home = artist.home.clone().filter(|_| is_own);
                let (root_id, folder) = home.ok_or(Error::File(ErrorCode::NoOwnFolder))?;
                let scope = Scope::load(store, artist.library_id)?;
                let root = scope.open_root(root_id)?;
                let names = artist_names(&scope, kind, extension);
                let old = self.replaced(&folder, &artist.files, |_, _| Vec::new());
                let result = self.run((&root, root_id), &folder, &names, &old, &mut artist.files);
                store.save_artists(std::slice::from_ref(&artist))?;
                result.map(|()| artist.library_id)
            }
            ItemRef::Track(_) => Err(Error::NotFound),
        }
    }

    /// The outer result is about the database, the inner one about the files.
    fn in_series(
        &self,
        scope: &Scope,
        root: (&LibraryRoot, RootId),
        series: &mut Series,
        item: ItemRef,
        extension: &str,
    ) -> Result<Result<()>> {
        let store = &self.core.store;
        let folder = series.show.folder.clone();
        Ok(match item {
            ItemRef::Season(id) => {
                let index = series.seasons.iter().position(|season| season.id == id).ok_or(Error::NotFound)?;
                let names = season_names(scope, series, series.seasons[index].number, self.kind, extension);
                let season = &mut series.seasons[index];
                let old = self.replaced(&folder, &season.files, |_, _| Vec::new());
                let result = self.run(root, &folder, &names, &old, &mut season.files);
                store.save_seasons(std::slice::from_ref(season))?;
                result
            }
            ItemRef::Episode(id) => {
                let groups = series.groups();
                let is_wanted = |index: &usize| series.episodes[*index].id == id;
                let group = groups.iter().find(|group| group.iter().any(is_wanted)).ok_or(Error::UnusedArtwork)?;
                let episode = &series.episodes[group[0]];
                let names = episode_names(scope, episode, self.kind, extension);
                let folder = videos(&episode.files).next().and_then(|video| video.path.parent()).map(Path::to_owned);
                let mut files = episode.files.clone();
                let folder = folder.unwrap_or_default();
                let old = self.replaced(&folder, &files, |_, _| Vec::new());
                let result = self.run(root, &folder, &names, &old, &mut files);
                let is_image = |file: &MediaFile| file.role == FileRole::Artwork(self.kind);
                files.retain(is_image);
                for index in group {
                    let episode = &mut series.episodes[*index];
                    episode.files.retain(|file| !is_image(file));
                    episode.files.extend(files.iter().cloned());
                    store.save_episodes(std::slice::from_ref(episode))?;
                }
                result
            }
            _ => {
                let show = &mut series.show;
                let names = |extension: &str, number| show_names(scope, self.kind, extension, number);
                let new = names(extension, free_number(self.core, (root.0, &folder), self.kind, names));
                let old = self.replaced(&folder, &show.files, names);
                let result = self.run(root, &folder, &new, &old, &mut show.files);
                store.save_shows(std::slice::from_ref(show))?;
                result
            }
        })
    }

    /// The files that a new image takes the place of. `names` are those of the app for an extra background.
    fn replaced(&self, folder: &Path, files: &[MediaFile], names: impl Fn(&str, u32) -> Vec<String>) -> Vec<PathBuf> {
        let is_extra = self.kind == ArtworkKind::Extrafanart;
        if is_extra && self.image.is_some() {
            // One more, not another one.
            return Vec::new();
        }
        let old = files.iter().filter(|file| file.role == FileRole::Artwork(self.kind) && !file.missing);
        let old = old.filter(|file| !is_extra || !self.is_automatic || is_of_app(&file.path, folder, &names));
        old.map(|file| file.path.clone()).collect()
    }

    /// Whatever happens, `files` is what is on the disk afterwards.
    fn run(
        &self,
        root: (&LibraryRoot, RootId),
        folder: &Path,
        names: &[String],
        old: &[PathBuf],
        files: &mut Vec<MediaFile>,
    ) -> Result<()> {
        let role = FileRole::Artwork(self.kind);
        let new: Vec<PathBuf> = match self.image {
            Some(_) if names.is_empty() => return Err(Error::UnusedArtwork),
            Some(_) => names.iter().map(|name| on_disk(root.0, folder, name, old)).collect(),
            None => Vec::new(),
        };
        if self.is_automatic && new.iter().any(|path| !old.contains(path) && self.core.has_file(root.0, path)) {
            return Err(Error::FilesChanged);
        }
        for (image, path) in self.image.iter().flat_map(|image| new.iter().map(move |path| (image, path))) {
            let name = path.strip_prefix(folder).map_err(|_| FileError::InvalidPath)?;
            write_file(self.core, root, folder, name, role.clone(), &image.bytes, files)?;
        }
        for path in old.iter().filter(|path| !new.contains(path)) {
            match self.core.move_to_trash(root.0, path) {
                Ok(()) | Err(FileError::NotFound) => files.retain(|file| file.path != *path),
                Err(error) => return Err(error.into()),
            }
        }
        if self.kind == ArtworkKind::Extrafanart && self.image.is_none() && !self.is_automatic {
            let folders: HashSet<&Path> = old.iter().filter_map(|path| path.parent()).collect();
            folders.into_iter().filter(|parent| *parent != folder).for_each(|folder| {
                self.core.remove_empty_folder(root.0, folder);
            });
        }
        Ok(())
    }
}

/// The path of the old file that a new one takes the place of on a volume where upper and lower case are the same.
fn on_disk(root: &LibraryRoot, folder: &Path, name: &str, old: &[PathBuf]) -> PathBuf {
    let new = folder.join(name);
    let is_same = |old: &&PathBuf| {
        let metadata = |path| root.resolve(path).ok()?.symlink_metadata().ok();
        metadata(old).is_some_and(|source| mm_files::is_same_entry(old, &new, &source, metadata(&new).as_ref()))
    };
    old.iter().filter(|old| old.starts_with(folder)).find(is_same).cloned().unwrap_or(new)
}

/// Whether the app gives an extra background this name, for the servers of the profile or another one.
fn is_of_app(path: &Path, folder: &Path, names: impl Fn(&str, u32) -> Vec<String>) -> bool {
    let Ok(path) = path.strip_prefix(folder) else { return false };
    let text = path.to_string_lossy();
    let mut numbers =
        text.split(|character: char| !character.is_ascii_digit()).filter_map(|number| number.parse().ok());
    numbers.any(|number: u32| {
        let of_servers =
            |extension| [format!("extrafanart/fanart{number}.{extension}"), format!("backdrop{number}.{extension}")];
        let mut known = EXTENSIONS
            .into_iter()
            .flat_map(|extension| names(extension, number).into_iter().chain(of_servers(extension)));
        known.any(|name| path == Path::new(&name))
    })
}

/// The first number no extra background has, so that none is replaced: also not one the library does not know.
fn free_number(
    core: &Core,
    (root, folder): (&LibraryRoot, &Path),
    kind: ArtworkKind,
    names: impl Fn(&str, u32) -> Vec<String>,
) -> u32 {
    let is_taken = |number: &u32| {
        let mut names = EXTENSIONS.into_iter().flat_map(|extension| names(extension, *number));
        names.any(|name| core.has_file(root, &folder.join(name)))
    };
    if kind == ArtworkKind::Extrafanart {
        (1..=u32::MAX).find(|number| !is_taken(number)).unwrap_or(u32::MAX)
    } else {
        1
    }
}
