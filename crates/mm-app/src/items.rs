//! What several use cases need to know about items.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{
    AlbumId, ArtistId, EpisodeId, ItemRef, LibraryId, MovieId, MovieSetId, RootId, SeasonId, ShowId, Timestamp,
};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::library::Library;
use mm_domain::profile::Profile;
use mm_domain::settings::Settings;
use mm_files::{FileError, LibraryRoot};
use mm_store::Store;

use crate::app::Core;

/// A library with the settings that count for it.
#[derive(Clone)]
pub(crate) struct Scope {
    pub library: Library,
    pub settings: Settings,
}

impl Scope {
    pub fn load(store: &Store, id: LibraryId) -> mm_store::Result<Self> {
        let library = store.libraries()?.into_iter().find(|library| library.id == id);
        let library = library.ok_or(mm_store::Error::LibraryNotFound(id))?;
        Ok(Self { library, settings: store.settings()? })
    }

    pub fn profile(&self) -> &Profile {
        self.library.effective_profile(&self.settings.default_profile)
    }

    /// Fails while the folder is offline.
    pub fn open_root(&self, id: RootId) -> Result<LibraryRoot, FileError> {
        let root = self.library.roots.iter().find(|root| root.id == id).ok_or(FileError::NotFound)?;
        LibraryRoot::open(&root.path)
    }
}

/// What a job works on: the picked parts of a show count as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Movie(MovieId),
    Set(MovieSetId),
    Show(ShowId, Picked),
    Album(AlbumId),
    Artist(ArtistId),
}

impl Target {
    pub fn item(&self) -> ItemRef {
        match self {
            Self::Movie(id) => ItemRef::Movie(*id),
            Self::Set(id) => ItemRef::MovieSet(*id),
            Self::Show(id, _) => ItemRef::Show(*id),
            Self::Album(id) => ItemRef::Album(*id),
            Self::Artist(id) => ItemRef::Artist(*id),
        }
    }

    pub fn is_music(&self) -> bool {
        matches!(self, Self::Album(_) | Self::Artist(_))
    }
}

/// The parts of a show the user picked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Picked {
    pub show: bool,
    pub seasons: HashSet<SeasonId>,
    pub episodes: HashSet<EpisodeId>,
}

/// Items that are gone are left out.
pub(crate) fn targets(store: &Store, items: &[ItemRef]) -> mm_store::Result<Vec<Target>> {
    let mut targets = Vec::new();
    let mut shows: HashMap<ShowId, usize> = HashMap::new();
    let mut seen = HashSet::new();
    for item in items.iter().filter(|item| seen.insert(**item)) {
        match *item {
            ItemRef::Movie(id) => targets.push(Target::Movie(id)),
            ItemRef::MovieSet(id) => targets.push(Target::Set(id)),
            ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
                let Some(show) = store.show_of(*item)? else { continue };
                let index = *shows.entry(show).or_insert_with(|| {
                    targets.push(Target::Show(show, Picked::default()));
                    targets.len() - 1
                });
                let Target::Show(_, picked) = &mut targets[index] else { continue };
                match *item {
                    ItemRef::Season(id) => _ = picked.seasons.insert(id),
                    ItemRef::Episode(id) => _ = picked.episodes.insert(id),
                    _ => picked.show = true,
                }
            }
            ItemRef::Album(id) => targets.push(Target::Album(id)),
            ItemRef::Artist(id) => targets.push(Target::Artist(id)),
            // No job works on a single one.
            ItemRef::Track(_) => {}
        }
    }
    Ok(targets)
}

/// Title of an item for messages.
pub(crate) fn label_of(store: &Store, item: ItemRef) -> String {
    let title = match item {
        ItemRef::Movie(id) => store.movie(id).ok().flatten().map(|movie| movie.metadata.title),
        ItemRef::MovieSet(id) => {
            store.movie_sets().ok().and_then(|sets| sets.into_iter().find(|set| set.id == id)).map(|set| set.name)
        }
        ItemRef::Episode(id) => store.episode(id).ok().flatten().map(|episode| episode.metadata.title),
        ItemRef::Show(_) | ItemRef::Season(_) => {
            let show = store.show_of(item).ok().flatten().and_then(|id| store.show(id).ok().flatten());
            show.map(|show| show.metadata.title)
        }
        ItemRef::Artist(id) => store.artist(id).ok().flatten().map(|artist| artist.metadata.name),
        ItemRef::Album(id) => store.album(id).ok().flatten().map(|album| album.metadata.title),
        ItemRef::Track(id) => store.track(id).ok().flatten().map(|track| track.title),
    };
    title.unwrap_or_default()
}

pub(crate) fn problem(item: ItemRef, label: &str, code: ErrorCode) -> ItemError {
    ItemError { item: Some(item), label: label.to_owned(), code }
}

pub(crate) fn videos(files: &[MediaFile]) -> impl Iterator<Item = &MediaFile> {
    files.iter().filter(|file| file.role == FileRole::Video && !file.missing)
}

/// The files in a folder that are not among `own`, as they are on the disk now. What a scan ignores does not count.
pub(crate) fn others_in(
    root: &LibraryRoot,
    folder: &Path,
    own: &[MediaFile],
) -> Result<Vec<std::path::PathBuf>, FileError> {
    root.others_in(folder, own.iter().map(|file| file.path.as_path()), is_ignored)
}

/// Whether a scan does not look at a file or folder with this name.
pub(crate) fn is_ignored(name: &str, is_folder: bool) -> bool {
    if is_folder { mm_scan::is_ignored_folder(name) } else { mm_scan::is_ignored(name) }
}

/// Writes a file of an item and lists it in `files`. The folder of the item must exist, or a movie that was moved away
/// would get a new, empty folder.
pub(crate) fn write_file(
    core: &Core,
    root: (&LibraryRoot, RootId),
    folder: &Path,
    name: impl AsRef<Path>,
    role: FileRole,
    content: &[u8],
    files: &mut Vec<MediaFile>,
) -> Result<(), FileError> {
    let path = folder.join(name);
    core.check_folder(root.0, folder)?;
    if let Some(folder) = path.parent() {
        core.create_folders(root.0, folder)?;
    }
    let written = core.write_file(root.0, &path, content)?;
    list(files, root.1, path, role, written);
    Ok(())
}

/// Like [`write_file`], with the content of another file.
pub(crate) fn place_file(
    core: &Core,
    root: (&LibraryRoot, RootId),
    path: &Path,
    role: FileRole,
    source: &Path,
    files: &mut Vec<MediaFile>,
) -> Result<(), FileError> {
    core.check_folder(root.0, path.parent().unwrap_or(Path::new("")))?;
    let written = core.place_file(root.0, path, source)?;
    list(files, root.1, path.to_owned(), role, written);
    Ok(())
}

fn list(
    files: &mut Vec<MediaFile>,
    root_id: RootId,
    path: std::path::PathBuf,
    role: FileRole,
    (size, modified): (u64, Timestamp),
) {
    match files.iter_mut().find(|file| file.path == path) {
        Some(file) => {
            (file.size, file.modified, file.missing) = (size, modified, false);
            file.role = role;
        }
        None => files.push(new_file(root_id, path, role, size, modified)),
    }
}

fn new_file(root_id: RootId, path: std::path::PathBuf, role: FileRole, size: u64, modified: Timestamp) -> MediaFile {
    MediaFile {
        id: mm_domain::ids::MediaFileId::NEW,
        root_id,
        path,
        role,
        size,
        modified,
        part: None,
        version: None,
        missing: false,
        info: None,
    }
}
