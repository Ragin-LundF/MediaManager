#![allow(dead_code, clippy::unwrap_used, reason = "shared by several test binaries")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mm_domain::files::MediaFile;
use mm_domain::ids::{EpisodeId, LibraryId, MediaFileId, MovieId, RootId, SeasonId, ShowId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::movies::{Movie, MovieLayout, MovieMetadata};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{ConflictReason, RenameOperation, RenamePlan};
use mm_domain::tv::{
    Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Season, SeasonMetadata, Show, ShowMetadata,
};
use mm_naming::plan::{ExistingFiles, MovieToRename, ShowToRename, plan_movies, plan_shows};
use mm_parser::classify;

pub fn file(folder: &str, name: &str, library: LibraryKind) -> MediaFile {
    MediaFile {
        id: MediaFileId::NEW,
        root_id: RootId(1),
        path: Path::new(folder).join(name),
        role: classify(name, library),
        size: 1,
        modified: Timestamp(0),
        part: None,
        version: None,
        missing: false,
        info: None,
    }
}

/// `files` are relative to the folder.
pub fn movie(id: i64, title: &str, year: u16, folder: &str, files: &[&str]) -> Movie {
    Movie {
        id: MovieId(id),
        library_id: LibraryId(1),
        root_id: RootId(1),
        folder: PathBuf::from(folder),
        layout: MovieLayout::OwnFolder,
        metadata: MovieMetadata { title: title.to_owned(), year: Some(year), ..MovieMetadata::default() },
        locked: LockedFields::default(),
        user: UserState::default(),
        edition: None,
        source: None,
        set_id: None,
        added: Timestamp(0),
        original_filename: None,
        files: files.iter().map(|name| file(folder, name, LibraryKind::Movies)).collect(),
    }
}

pub fn show(title: &str, year: u16, folder: &str, files: &[&str]) -> Show {
    Show {
        id: ShowId(1),
        library_id: LibraryId(1),
        root_id: RootId(1),
        folder: PathBuf::from(folder),
        metadata: ShowMetadata { title: title.to_owned(), year: Some(year), ..ShowMetadata::default() },
        locked: LockedFields::default(),
        order: EpisodeOrder::Aired,
        alternative: None,
        user_rating: None,
        note: None,
        added: Timestamp(0),
        files: files.iter().map(|name| file(folder, name, LibraryKind::Tv)).collect(),
    }
}

pub fn season(show: &Show, number: u32, files: &[&str]) -> Season {
    Season {
        id: SeasonId(i64::from(number)),
        show_id: show.id,
        number,
        metadata: SeasonMetadata::default(),
        locked: LockedFields::default(),
        files: files.iter().map(|name| file(&show.folder.to_string_lossy(), name, LibraryKind::Tv)).collect(),
    }
}

pub fn episode(show: &Show, season: u32, number: u32, title: &str, files: &[&str]) -> Episode {
    Episode {
        id: EpisodeId(i64::from(season * 100 + number)),
        show_id: show.id,
        numbers: EpisodeNumbers { aired: Some(EpisodeNumber { season, episode: number }), ..EpisodeNumbers::default() },
        metadata: EpisodeMetadata { title: title.to_owned(), ..EpisodeMetadata::default() },
        locked: LockedFields::default(),
        user: UserState::default(),
        source: None,
        added: Timestamp(0),
        original_filename: None,
        files: files.iter().map(|name| file(&show.folder.to_string_lossy(), name, LibraryKind::Tv)).collect(),
    }
}

/// A disk that behaves like APFS: names are unique without regard to case, and nothing may be overwritten.
#[derive(Default)]
pub struct Disk {
    /// Lower-case path to the path as written; the value says whether it is a folder.
    entries: BTreeMap<String, (String, bool)>,
}

impl Disk {
    pub fn with(files: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut disk = Self::default();
        for path in files {
            for folder in path.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
                let folder = folder.to_str().unwrap().to_owned();
                disk.entries.entry(folder.to_lowercase()).or_insert((folder, true));
            }
            let path = path.to_str().unwrap().to_owned();
            disk.entries.insert(path.to_lowercase(), (path, false));
        }
        disk
    }

    pub fn files(&self) -> Vec<String> {
        self.entries.values().filter(|(_, is_folder)| !is_folder).map(|(path, _)| path.clone()).collect()
    }

    pub fn folders(&self) -> Vec<String> {
        self.entries.values().filter(|(_, is_folder)| *is_folder).map(|(path, _)| path.clone()).collect()
    }

    fn below(&self, folder: &str) -> Vec<String> {
        let start = format!("{}/", folder.to_lowercase());
        self.entries.keys().filter(|key| key.starts_with(&start)).cloned().collect()
    }

    pub fn run(&mut self, operation: &RenameOperation) {
        match operation {
            RenameOperation::CreateFolder { path } => {
                let path = path.to_str().unwrap();
                self.entries.entry(path.to_lowercase()).or_insert((path.to_owned(), true));
            }
            RenameOperation::Trash { .. } => unreachable!("the app adds these"),
            RenameOperation::RemoveEmptyFolder { path } => {
                let path = path.to_str().unwrap();
                if self.below(path).is_empty() {
                    assert!(self.entries.remove(&path.to_lowercase()).is_some(), "{path} does not exist");
                }
            }
            RenameOperation::Move { from, to } => {
                let (from, to) = (from.to_str().unwrap(), to.to_str().unwrap());
                if let Some((parent, _)) = to.rsplit_once('/') {
                    assert!(
                        self.entries.get(&parent.to_lowercase()).is_some_and(|entry| entry.1),
                        "no folder for {to}"
                    );
                }
                let below = self.below(from);
                let (_, is_folder) = self.entries.remove(&from.to_lowercase()).expect(from);
                assert!(!self.entries.contains_key(&to.to_lowercase()), "{to} would be overwritten");
                for key in below {
                    let (path, is_folder) = self.entries.remove(&key).unwrap();
                    let path = format!("{to}{}", &path[from.len()..]);
                    self.entries.insert(path.to_lowercase(), (path, is_folder));
                }
                self.entries.insert(to.to_lowercase(), (to.to_owned(), is_folder));
            }
        }
    }

    pub fn run_plan(&mut self, plan: &RenamePlan) {
        for item in plan.items.iter().filter(|item| item.conflicts.is_empty()) {
            item.operations.iter().for_each(|operation| self.run(operation));
        }
    }
}

pub fn conflicts(plan: &RenamePlan) -> Vec<(String, ConflictReason)> {
    let conflicts = plan.items.iter().flat_map(|item| &item.conflicts);
    conflicts.map(|conflict| (conflict.path.to_str().unwrap().to_owned(), conflict.reason)).collect()
}

pub fn existing(files: &[&str]) -> ExistingFiles {
    let mut existing = ExistingFiles::default();
    for path in files {
        existing.insert(RootId(1), Path::new(path));
    }
    existing
}

pub fn plan_for(movies: &[Movie], templates: &RenameTemplates, others: &[&str]) -> RenamePlan {
    let movies: Vec<_> =
        movies.iter().map(|movie| MovieToRename { movie, set: None, stays_beside_others: false }).collect();
    plan_movies(&movies, templates, existing(others)).unwrap()
}

/// Plans and runs the rename; `others` are files on the disk that belong to no movie.
pub fn rename_movies(movies: &[Movie], templates: &RenameTemplates, others: &[&str]) -> (RenamePlan, Disk) {
    let plan = plan_for(movies, templates, others);
    let files = movies.iter().flat_map(|movie| &movie.files).filter(|file| !file.missing).map(|file| file.path.clone());
    let mut disk = Disk::with(files.chain(others.iter().map(PathBuf::from)));
    disk.run_plan(&plan);
    (plan, disk)
}

pub fn rename_show(
    show: &Show,
    seasons: &[Season],
    episodes: &[Episode],
    templates: &RenameTemplates,
    others: &[&str],
) -> (RenamePlan, Disk) {
    let plan = plan_shows(&[ShowToRename { show, seasons, episodes }], templates, existing(others)).unwrap();
    let files = show.files.iter();
    let files = files.chain(seasons.iter().flat_map(|season| &season.files));
    let files = files.chain(episodes.iter().flat_map(|episode| &episode.files)).map(|file| file.path.clone());
    let mut disk = Disk::with(files.chain(others.iter().map(PathBuf::from)));
    disk.run_plan(&plan);
    (plan, disk)
}
