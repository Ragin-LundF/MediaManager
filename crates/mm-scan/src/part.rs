//! A scan of some folders only.
//!
//! How files are grouped depends on what lies beside them, so the library stands in for all that is not read: its files
//! are in the tree as if nothing had changed. Titles outside of the wanted folders are left out of the result again. A
//! title that lies on both sides makes the scan read more, until each one is read as a whole or not at all.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;

use crate::folders::{Disc, File, Folder};
use crate::names::{self, Marker};
use crate::result::{FileChange, RootScan, ScannedFile, all_files};
use crate::snapshot::{Snapshot, collect_ids};
use crate::walk::{complete, is_disc_folder};
use crate::{ScanRequest, show_folder_of};

/// What a scan is about. All paths are relative to the root.
#[derive(Debug, Clone, Copy)]
pub struct Only<'a> {
    /// With everything below them. An empty path stands for the files directly in the root.
    pub folders: &'a [PathBuf],
    /// The videos the last scan found no item for.
    pub unassigned: &'a [PathBuf],
}

pub struct Part {
    folders: Vec<PathBuf>,
    /// The same as [`key`]s, without the root.
    keys: HashSet<String>,
    /// Whether the files directly in the root belong to it.
    has_root_files: bool,
    /// All folders above the others: only their files are read, to know what lies around.
    above: HashSet<String>,
    /// Whether the files in folders above belong to it as well. In a music library, what comes or goes below them decides
    /// whether they are an album.
    has_files_above: bool,
    /// `Heat` for `Heat CD1`, with the folder it lies in: the other parts are read as well.
    stacks: HashSet<(String, String)>,
}

impl Part {
    /// The folders and those of the titles in them.
    pub fn new(folders: Vec<PathBuf>, snapshot: &Snapshot<'_>, request: &ScanRequest<'_>) -> Self {
        let is_inside_root = |folder: &PathBuf| folder.components().all(|part| matches!(part, Component::Normal(_)));
        let folders = folders.into_iter().filter(is_inside_root);
        let shows = request.folders.iter().filter(|show| show.is_show && show.root_id == request.root.id);
        let shows: HashMap<String, &Path> = shows.map(|show| (key(&show.folder), show.folder.as_path())).collect();
        let mut part =
            Self::of(folders.map(|folder| whole_title(&folder, &shows, request.kind)).collect(), request.kind);

        let movies = |owners: &[ItemRef]| -> Vec<ItemRef> {
            owners.iter().filter(|owner| matches!(owner, ItemRef::Movie(_))).copied().collect()
        };
        let inside: HashSet<ItemRef> =
            snapshot.known().filter(|file| part.holds(&file.path)).flat_map(|file| movies(&file.owners)).collect();
        let others = snapshot.known().filter(|file| {
            !file.missing && !part.holds(&file.path) && file.owners.iter().any(|owner| inside.contains(owner))
        });
        let others: HashSet<PathBuf> = others.map(|file| folder_of(&file.path).to_owned()).collect();
        if !others.is_empty() {
            let folders = std::mem::take(&mut part.folders);
            part = Self::of(folders.into_iter().chain(others).collect(), request.kind);
        }
        part
    }

    fn of(folders: Vec<PathBuf>, kind: LibraryKind) -> Self {
        let has_root_files = folders.iter().any(|folder| folder.as_os_str().is_empty());
        let (mut keys, mut above, mut stacks) = (HashSet::new(), HashSet::from([String::new()]), HashSet::new());
        for folder in folders.iter().filter(|folder| !folder.as_os_str().is_empty()) {
            keys.insert(key(folder));
            above.extend(folder.ancestors().skip(1).map(key));
            stacks.extend(folder.ancestors().filter_map(stack_of));
        }
        Self { folders, keys, has_root_files, above, has_files_above: kind == LibraryKind::Music, stacks }
    }

    /// Whether the scan is about a file or folder. All others stay as they are.
    pub fn holds(&self, path: &Path) -> bool {
        let folder = folder_of(path);
        let is_in_root = folder.as_os_str().is_empty();
        path.ancestors().any(|folder| self.keys.contains(&key(folder)))
            || is_in_root && self.has_root_files
            || !is_in_root && self.has_files_above && self.is_above(folder)
    }

    pub fn is_above(&self, folder: &Path) -> bool {
        self.above.contains(&key(folder))
    }

    /// Whether the walk goes into a folder. In one of those above, everything new counts as well: it can decide what the
    /// folder is. Not in the root, where each folder stands for itself.
    pub fn reads(&self, folder: &Path, snapshot: &Snapshot<'_>) -> bool {
        self.is_above(folder)
            || folder.ancestors().filter(|folder| !folder.as_os_str().is_empty()).any(|folder| {
                let parent = folder.parent().unwrap_or(Path::new(""));
                self.keys.contains(&key(folder))
                    || self.is_above(parent)
                        && (stack_of(folder).is_some_and(|stack| self.stacks.contains(&stack))
                            || !parent.as_os_str().is_empty() && !snapshot.has_others_in(folder, &HashSet::new()))
            })
    }

    /// Adds what the library knows of the folders that were not read.
    pub fn fill(&self, tree: &mut Folder, snapshot: &Snapshot<'_>) {
        let mut seen = HashSet::new();
        collect_ids(tree, &mut seen);
        let mut was_read: HashMap<&Path, bool> = HashMap::new();
        for known in snapshot.known().filter(|file| !file.missing && !seen.contains(&file.id)) {
            let folder = folder_of(&known.path);
            if *was_read.entry(folder).or_insert_with(|| self.reads(folder, snapshot)) {
                continue;
            }
            let Some(name) = known.path.file_name().and_then(|name| name.to_str()) else { continue };
            folder_at(tree, folder).files.push(File {
                path: known.path.clone(),
                name: name.to_owned(),
                size: known.size,
                modified: known.modified,
                change: FileChange::Unchanged(known.id),
                disc: if is_disc_folder(name) { Disc::Main } else { Disc::No },
            });
        }
        complete_all(tree);
    }

    /// Folders that have to be read as well: those of titles that lie only partly in this part, and those that files in it
    /// came from.
    pub fn lacks(&self, scan: &RootScan, snapshot: &Snapshot<'_>, root: &Path) -> Vec<PathBuf> {
        let is_divided = |files: &[&ScannedFile]| {
            let inside = files.iter().filter(|file| self.holds(&file.path)).count();
            inside > 0 && inside < files.len()
        };
        let mut folders = Vec::new();
        for movie in &scan.movies {
            let files: Vec<_> = movie.files.iter().collect();
            if is_divided(&files) {
                folders.extend(files.iter().map(|file| folder_of(&file.path).to_owned()));
            }
        }
        let shows = scan.shows.iter().filter(|show| is_divided(&show.all_files().collect::<Vec<_>>()));
        folders.extend(shows.map(|show| show.folder.clone()));
        // Also one that is another album now because of its neighbours. Loose tracks elsewhere are always given.
        let is_other =
            |files: &[&ScannedFile]| files.iter().all(|file| file.change != FileChange::New && !self.holds(&file.path));
        let albums = scan.albums.iter().filter(|album| {
            let files: Vec<_> = album.all_files().collect();
            is_divided(&files) || !album.is_loose && is_other(&files)
        });
        folders.extend(albums.map(|album| album.folder.clone()));

        let new: HashSet<_> = all_files(scan)
            .filter(|file| file.change == FileChange::New && file.size > 0 && self.holds(&file.path))
            .map(|file| (file.size, file.modified))
            .collect();
        let moved = snapshot.known().filter(|file| {
            new.contains(&(file.size, file.modified))
                && !file.missing
                && !self.holds(&file.path)
                && matches!(root.join(&file.path).try_exists(), Ok(false))
        });
        folders.extend(moved.map(|file| folder_of(&file.path).to_owned()));
        folders
    }

    pub fn with(self, more: Vec<PathBuf>, snapshot: &Snapshot<'_>, request: &ScanRequest<'_>) -> Self {
        Self::new(self.folders.into_iter().chain(more).collect(), snapshot, request)
    }

    /// Leaves out what the scan is not about.
    pub fn limit(&self, scan: &mut RootScan, unassigned: &[PathBuf]) {
        scan.movies.retain(|movie| movie.files.iter().any(|file| self.holds(&file.path)));
        scan.shows.retain(|show| show.all_files().any(|file| self.holds(&file.path)));
        scan.albums.retain(|album| album.all_files().any(|file| self.holds(&file.path)));
        scan.folders.retain(|group| self.holds(&group.folder) || self.is_above(&group.folder));
        scan.unassigned.retain(|file| self.holds(&file.path));
        scan.still_unassigned = unassigned.iter().filter(|video| !self.holds(video)).cloned().collect();
    }
}

/// The folder of the show that `folder` belongs to, or of the disc.
fn whole_title(folder: &Path, shows: &HashMap<String, &Path>, kind: LibraryKind) -> PathBuf {
    let folder = folder.ancestors().filter(|folder| is_disc(folder)).last().and_then(Path::parent).unwrap_or(folder);
    let mut above = folder.ancestors().filter(|folder| !folder.as_os_str().is_empty());
    let show = above.find_map(|folder| shows.get(&key(folder)).copied());
    let by_name = || if kind.has_shows() { show_folder_of(folder, kind == LibraryKind::Tv) } else { folder };
    show.unwrap_or_else(by_name).to_owned()
}

/// The folder that a file lies in for a scan, which takes a disc folder for a file.
fn folder_of(file: &Path) -> &Path {
    let disc = file.ancestors().filter(|folder| is_disc(folder)).last();
    disc.unwrap_or(file).parent().unwrap_or(Path::new(""))
}

fn is_disc(folder: &Path) -> bool {
    folder.file_name().and_then(|name| name.to_str()).is_some_and(is_disc_folder)
}

fn key(path: &Path) -> String {
    names::folded(&path.to_string_lossy())
}

fn stack_of(folder: &Path) -> Option<(String, String)> {
    // As for the parser: there has to be something before the marker.
    let name = format!(" {}", folder.file_name()?.to_str()?);
    let title = names::before_marker(&name).filter(|_| names::marker_kind(&name) == Marker::Disc)?;
    Some((key(folder.parent()?), names::folded(title.trim())))
}

/// Makes the folders that are not in the tree yet.
fn folder_at<'a>(tree: &'a mut Folder, path: &Path) -> &'a mut Folder {
    let mut folder = tree;
    for name in path {
        let name = name.to_string_lossy();
        // The files of a folder come one after another.
        let place = match folder.folders.last() {
            Some(last) if last.name == name => folder.folders.len() - 1,
            _ => folder.folders.iter().position(|child| child.name == name).unwrap_or(folder.folders.len()),
        };
        if place == folder.folders.len() {
            let path = folder.path.join(&*name);
            folder.folders.push(Folder { path, name: name.into_owned(), ..Folder::default() });
        }
        folder = &mut folder.folders[place];
    }
    folder
}

fn complete_all(folder: &mut Folder) {
    folder.folders.iter_mut().for_each(complete_all);
    complete(folder);
}
