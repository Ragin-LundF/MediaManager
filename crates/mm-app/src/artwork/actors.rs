//! Images of actors in the `.actors` folder of a movie or show. Scans leave that folder out, so the library does not
//! know its files: the disk tells which are there.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, RootId};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{ExternalId, Person};
use mm_domain::profile::Profile;
use mm_files::{DownloadedImage, FileError, LibraryRoot};
use mm_naming::names::{ACTORS_FOLDER, actor_image};
use mm_naming::sanitize;

use super::{Order, What};
use crate::app::Core;
use crate::items::{Scope, write_file};
use crate::{Error, Result};

/// Someone with an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub name: String,
    pub url: String,
}

/// `None` when the profile wants no images of actors, or nobody has one.
pub fn order<'a>(
    profile: &Profile,
    item: ItemRef,
    ids: &[ExternalId],
    locked: &LockedFields,
    cast: impl IntoIterator<Item = &'a Person>,
) -> Option<Order> {
    if !profile.actor_images || locked.contains(LockableField::Artwork) {
        return None;
    }
    let mut seen = HashSet::new();
    let actors = cast.into_iter().filter_map(|person| {
        let url = person.image_url.as_ref().filter(|url| url.starts_with("http"))?;
        // Two actors with the same file name: the first one is more important.
        seen.insert(actor_image(profile, &person.name, "jpg")?.to_lowercase())
            .then(|| Actor { name: person.name.clone(), url: url.clone() })
    });
    let actors: Vec<_> = actors.collect();
    (!actors.is_empty()).then(|| Order { item, ids: ids.to_vec(), what: What::Actors(actors) })
}

/// Where the images of a title belong now.
pub struct Place {
    pub scope: Scope,
    root_id: RootId,
    root: LibraryRoot,
    folder: PathBuf,
}

impl Place {
    pub fn of(core: &Core, item: ItemRef) -> Result<Self> {
        let store = &core.store;
        let (library, root_id, folder, title) = if let ItemRef::Movie(id) = item {
            let movie = store.movie(id)?.ok_or(Error::NotFound)?;
            (movie.library_id, movie.root_id, movie.folder, movie.metadata.title)
        } else {
            let show = store.show_of(item)?.ok_or(Error::NotFound)?;
            let show = store.show(show)?.ok_or(Error::NotFound)?;
            (show.library_id, show.root_id, show.folder, show.metadata.title)
        };
        core.note_title(&title);
        let scope = Scope::load(store, library)?;
        Ok(Self { root: scope.open_root(root_id)?, root_id, folder, scope })
    }

    /// Those that have no image yet, also none of another program.
    pub fn missing<'a>(&self, actors: &'a [Actor]) -> Result<Vec<&'a Actor>> {
        let known = match self.root.others_in(&self.folder.join(ACTORS_FOLDER), [], |_, is_folder| is_folder) {
            Err(FileError::NotFound) => Vec::new(),
            known => known?,
        };
        // Kodi does not read WebP here.
        let known = known.iter().filter(|path| path.extension().is_none_or(|ending| ending != "webp"));
        let known: HashSet<String> = known.filter_map(|path| key(path)).collect();
        let is_missing = |actor: &&Actor| {
            let name = actor_image(self.scope.profile(), &actor.name, "jpg");
            name.and_then(|name| key(Path::new(&name))).is_some_and(|name| !known.contains(&name))
        };
        Ok(actors.iter().filter(is_missing).collect())
    }

    /// Writes the image, unless there is one by now. The caller holds `Core::change_items`.
    pub fn save(&self, core: &Core, actor: &Actor, image: &DownloadedImage) -> Result<()> {
        let Some(name) = actor_image(self.scope.profile(), &actor.name, image.kind.extension()) else { return Ok(()) };
        if core.has_file(&self.root, &self.folder.join(&name)) {
            return Ok(());
        }
        let root = (&self.root, self.root_id);
        write_file(core, root, &self.folder, &name, FileRole::Other, &image.bytes, &mut Vec::new())?;
        Ok(())
    }
}

/// The name without its ending, for comparing: some volumes spell accents in another way.
fn key(path: &Path) -> Option<String> {
    Some(sanitize(path.file_stem()?.to_str()?).to_lowercase())
}
