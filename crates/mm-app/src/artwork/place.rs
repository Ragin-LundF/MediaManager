//! Saves images next to the videos.

use std::path::{Path, PathBuf};

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, RootId};
use mm_domain::movies::Movie;
use mm_domain::tv::Episode;
use mm_files::{DownloadedImage, FileError, LibraryRoot};
use mm_naming::names::{
    Image, MoviePlace, episode_artwork, movie_artwork, season_artwork, set_artwork, show_artwork, video_bases,
};

use crate::app::Core;
use crate::items::{Scope, videos, write_file};
use crate::series::Series;
use crate::sets::{self, SetFolder};
use crate::{Error, Result};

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

/// Saves the image of an item, or takes it away without one. The caller holds `Core::change_items`.
pub fn change(core: &Core, item: ItemRef, kind: ArtworkKind, image: Option<&DownloadedImage>) -> Result<LibraryId> {
    let store = &core.store;
    let extension = image.map_or("jpg", |image| image.kind.extension());
    let swap = Swap { core, kind, image };
    match item {
        ItemRef::Movie(id) => {
            let mut movie = store.movie(id)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, movie.library_id)?;
            let names = movie_names(&scope, &movie, kind, extension, next_number(&movie.files));
            let root = scope.open_root(movie.root_id)?;
            let result = swap.run((&root, movie.root_id), &movie.folder, &names, &mut movie.files);
            store.save_movies(std::slice::from_ref(&movie))?;
            result.map(|()| movie.library_id)
        }
        ItemRef::MovieSet(id) => {
            let mut set = sets::find(store, id)?.ok_or(Error::NotFound)?;
            // Without a folder for sets there is no place for its images.
            let place = SetFolder::of(store, &set)?.ok_or(Error::UnusedArtwork)??;
            let names = set_names(&place.scope, kind, extension);
            let root_id = place.root_id.unwrap_or(RootId::NEW);
            if image.is_some() && !names.is_empty() {
                place.root.create_folders(&place.folder)?;
            }
            let result = swap.run((&place.root, root_id), &place.folder, &names, &mut set.files);
            if place.root_id.is_some() {
                store.save_movie_sets(std::slice::from_ref(&set))?;
            }
            result.map(|()| place.scope.library.id)
        }
        ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
            let show = store.show_of(item)?.ok_or(Error::NotFound)?;
            let mut series = Series::load(store, show)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, series.show.library_id)?;
            let root = scope.open_root(series.show.root_id)?;
            let result = swap.in_series(&scope, (&root, series.show.root_id), &mut series, item, extension)?;
            result.map(|()| series.show.library_id)
        }
    }
}

/// Whether an image of a set is on the disk that the library cannot remember, because its folder is outside of it.
pub fn has_unknown_image(place: &SetFolder, kind: ArtworkKind) -> bool {
    let mut names = ["jpg", "png", "webp"].into_iter().flat_map(|extension| set_names(&place.scope, kind, extension));
    place.root_id.is_none()
        && names.any(|name| place.root.resolve(&place.folder.join(name)).is_ok_and(|path| path.exists()))
}

struct Swap<'a> {
    core: &'a Core,
    kind: ArtworkKind,
    image: Option<&'a DownloadedImage>,
}

impl Swap<'_> {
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
                let result = self.run(root, &folder, &names, &mut season.files);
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
                let result = self.run(root, &folder.unwrap_or_default(), &names, &mut files);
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
                let names = show_names(scope, self.kind, extension, next_number(&show.files));
                let result = self.run(root, &folder, &names, &mut show.files);
                store.save_shows(std::slice::from_ref(show))?;
                result
            }
        })
    }

    /// Whatever happens, `files` is what is on the disk afterwards.
    fn run(
        &self,
        root: (&LibraryRoot, RootId),
        folder: &Path,
        names: &[String],
        files: &mut Vec<MediaFile>,
    ) -> Result<()> {
        let role = FileRole::Artwork(self.kind);
        let mut current: Vec<PathBuf> = Vec::new();
        if let Some(image) = self.image {
            if names.is_empty() {
                return Err(Error::UnusedArtwork);
            }
            for name in names {
                write_file(self.core, root, folder, name, role.clone(), &image.bytes, files)?;
                current.push(folder.join(name));
            }
            if self.kind == ArtworkKind::Extrafanart {
                // One more, not another one.
                return Ok(());
            }
        }
        let old = files.iter().filter(|file| file.role == role && !file.missing && !current.contains(&file.path));
        for path in old.map(|file| file.path.clone()).collect::<Vec<_>>() {
            match self.core.services.move_to_trash(root.0, &path) {
                Ok(()) | Err(FileError::NotFound) => files.retain(|file| file.path != path),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

fn next_number(files: &[MediaFile]) -> u32 {
    let numbers = files.iter().filter(|file| file.role == FileRole::Artwork(ArtworkKind::Extrafanart));
    u32::try_from(numbers.count()).map_or(u32::MAX, |count| count.saturating_add(1))
}
