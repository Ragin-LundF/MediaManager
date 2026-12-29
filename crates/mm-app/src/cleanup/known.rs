//! What must not be taken for a leftover, whatever it looks like: all that the libraries know, and the folders of the app.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Bound;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, KnownFile};
use mm_domain::ids::{ItemRef, MovieId, RootId, Timestamp};
use mm_domain::library::{Library, LibraryKind};
use mm_naming::path_key;

use crate::app::Core;
use crate::bulk::leads_to;

/// All paths are absolute and compared by their [`path_key`].
pub struct Known {
    pub libraries: Vec<Library>,
    files: Vec<Entry>,
    by_key: BTreeMap<String, Vec<usize>>,
    /// Files that a scan could take for each other, to find links.
    similar: HashMap<(u64, Timestamp), Vec<usize>>,
    /// Folders of the libraries and of movie sets, and the data of the app.
    fixed: HashSet<String>,
    set_folders: HashSet<String>,
    /// Folders of titles that have a video.
    title_folders: HashSet<String>,
    /// Titles by the folders of their own, also those that are gone.
    titles: HashMap<String, Vec<Title>>,
}

#[derive(Clone, Copy)]
pub struct Title {
    /// A movie or a show.
    pub item: ItemRef,
    /// It had videos, and none of them is there any more.
    pub is_gone: bool,
}

pub struct Entry {
    root: PathBuf,
    pub file: KnownFile,
    /// Its title had videos, and none of them is there any more.
    pub is_gone: bool,
}

impl Entry {
    pub fn place(&self) -> PathBuf {
        self.root.join(&self.file.path)
    }
}

impl Known {
    pub fn read(core: &Core) -> mm_store::Result<Self> {
        let libraries = core.store.libraries()?;
        let mut known = Self {
            files: Vec::new(),
            by_key: BTreeMap::new(),
            similar: HashMap::new(),
            fixed: HashSet::from([key_of(&core.folder)]),
            set_folders: HashSet::new(),
            title_folders: HashSet::new(),
            titles: HashMap::new(),
            libraries: Vec::new(),
        };
        for library in &libraries {
            known.fixed.extend(library.roots.iter().map(|root| key_of(&root.path)));
            known.set_folders.extend(library.set_info_folder.as_deref().map(key_of));
        }
        known.fixed.extend(known.set_folders.iter().cloned());
        for library in &libraries {
            known.add(core, library)?;
        }
        known.libraries = libraries;
        Ok(known)
    }

    fn add(&mut self, core: &Core, library: &Library) -> mm_store::Result<()> {
        let roots: HashMap<RootId, PathBuf> = library.roots.iter().map(|root| (root.id, real(&root.path))).collect();
        let place = |root: RootId, path: &Path| Some(path_key(&roots.get(&root)?.join(path)));
        let mut shows = BTreeSet::new();
        if library.kind != LibraryKind::Music {
            let movies = core.store.movie_rows(Some(library.id))?.into_iter();
            let movies = movies.map(|row| (row.home, Title { item: ItemRef::Movie(row.id), is_gone: row.gone }));
            let series = core.store.show_rows(Some(library.id))?.into_iter();
            let series = series.map(|row| (row.home, Title { item: ItemRef::Show(row.id), is_gone: row.gone }));
            for (home, title) in movies.chain(series) {
                if home.is_shared || home.folder.as_os_str().is_empty() {
                    continue;
                }
                if let Some(folder) = place(home.root, &home.folder) {
                    self.titles.entry(folder).or_default().push(title);
                }
            }
            let folders = core.store.known_folders(library.id)?.into_iter().filter(|folder| folder.is_show);
            shows.extend(folders.filter_map(|show| place(show.root_id, &show.folder)));
        }
        let files: Vec<(String, KnownFile)> = core
            .store
            .known_files(library.id)?
            .into_iter()
            .filter_map(|file| Some((place(file.root_id, &file.path)?, file)))
            .collect();
        let show_of = |key: &str| folders_of(key).find(|folder| shows.contains(*folder)).map(str::to_owned);

        // Whether a title still has a video, for those that ever had one.
        let mut movies: HashMap<MovieId, bool> = HashMap::new();
        let mut series: HashMap<String, bool> = HashMap::new();
        for (key, file) in files.iter().filter(|(_, file)| file.role == FileRole::Video) {
            for owner in &file.owners {
                match owner {
                    ItemRef::Movie(id) => *movies.entry(*id).or_default() |= !file.missing,
                    _ => {
                        if let Some(show) = show_of(key) {
                            *series.entry(show).or_default() |= !file.missing;
                        }
                    }
                }
            }
        }
        self.title_folders.extend(shows.iter().filter(|show| series.get(*show) != Some(&false)).cloned());
        for (key, file) in files {
            let is_owner_gone = |owner: &ItemRef| match owner {
                ItemRef::Movie(id) => movies.get(id) == Some(&false),
                ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
                    show_of(&key).is_some_and(|show| series.get(&show) == Some(&false))
                }
                _ => false,
            };
            let is_gone = !file.owners.is_empty() && file.owners.iter().all(is_owner_gone);
            let folder = folders_of(&key).next().filter(|folder| !self.fixed.contains(*folder));
            if !is_gone && let Some(folder) = folder {
                self.title_folders.insert(folder.to_owned());
            }
            let index = self.files.len();
            self.similar.entry((file.size, file.modified)).or_default().push(index);
            self.by_key.entry(key).or_default().push(index);
            let root = roots.get(&file.root_id).cloned().unwrap_or_default();
            self.files.push(Entry { root, file, is_gone });
        }
        Ok(())
    }

    pub fn is_fixed(&self, key: &str) -> bool {
        self.fixed.contains(key)
    }

    /// Movie sets have their folders directly in it.
    pub fn is_set_folder(&self, key: &str) -> bool {
        self.set_folders.contains(key)
    }

    pub fn at(&self, key: &str) -> impl Iterator<Item = &Entry> {
        self.by_key.get(key).into_iter().flatten().map(|index| &self.files[*index])
    }

    /// Files at a path and below it, also those that are missing.
    pub fn at_or_below(&self, key: &str) -> impl Iterator<Item = &Entry> {
        let start = format!("{key}/");
        let below = self.by_key.range::<String, _>((Bound::Included(&start), Bound::Unbounded));
        let below = below.take_while(move |(path, _)| path.starts_with(&start));
        self.at(key).chain(below.flat_map(|(_, indexes)| indexes).map(|index| &self.files[*index]))
    }

    /// The titles whose own folder this is.
    pub fn titles_of(&self, folder: &str) -> &[Title] {
        self.titles.get(folder).map_or(&[], Vec::as_slice)
    }

    /// The videos of the libraries in a folder, without those that the last scan missed.
    pub fn videos_below(&self, folder: &str) -> impl Iterator<Item = &Entry> {
        self.at_or_below(folder).filter(|entry| entry.file.role == FileRole::Video && !entry.file.missing)
    }

    /// All videos that a library folder ever had, as far as the library still knows them.
    pub fn videos_of(&self, root: RootId) -> impl Iterator<Item = &Entry> {
        self.files.iter().filter(move |entry| entry.file.root_id == root && entry.file.role == FileRole::Video)
    }

    /// Whether the folder is that of a title with a video, or lies in one.
    pub fn is_in_title(&self, key: &str) -> bool {
        self.title_folders.contains(key) || folders_of(key).any(|folder| self.title_folders.contains(folder))
    }

    /// Whether a library reaches this file through a link, or that cannot be told. Links have the size and time of what
    /// they lead to, so only entries like that are followed.
    pub fn is_linked(&self, place: &Path, size: u64, modified: Timestamp) -> bool {
        let key = path_key(place);
        let places = HashSet::from([key.clone()]);
        let similar = self.similar.get(&(size, modified)).into_iter().flatten().map(|index| &self.files[*index]);
        let mut others = similar.filter(|entry| path_key(&entry.place()) != key);
        others.any(|entry| {
            leads_to(&entry.root, &entry.file.path, &places).unwrap_or_else(|error| {
                tracing::debug!(%error, path = %entry.file.path.display(), "cannot tell where it leads");
                true
            })
        })
    }
}

/// The folders above a path, the closest one first.
pub fn folders_of(key: &str) -> impl Iterator<Item = &str> {
    key.rmatch_indices('/').map(|(end, _)| &key[..end])
}

/// With all links resolved, if the folder is there.
fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_owned())
}

fn key_of(folder: &Path) -> String {
    path_key(&real(folder))
}
