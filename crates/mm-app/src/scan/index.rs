use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use mm_domain::files::{FileRole, KnownFile};
use mm_domain::ids::{ItemRef, MediaFileId, Timestamp};
use mm_domain::parsed::ParsedName;
use mm_parser::parse_movie;
use mm_scan::{FileChange, MovieGroup, ScannedFile};

/// What the library knows of its files, to find the item a scanned file belongs to.
pub struct FileIndex<'a> {
    known: HashMap<MediaFileId, &'a KnownFile>,
    /// Missing now, whether since this scan or before.
    gone: HashSet<MediaFileId>,
    /// Gone files by size and time; `None` when several are alike.
    gone_by_content: HashMap<(u64, Timestamp), Option<&'a KnownFile>>,
    gone_by_folder: HashMap<&'a Path, Vec<&'a KnownFile>>,
    /// Known files that are in one of the groups.
    found: HashSet<MediaFileId>,
    /// Items with a video that is still there and in none of the groups.
    staying: HashSet<&'a ItemRef>,
    /// Made when first asked for: reading the names takes a while.
    gone_by_name: OnceLock<HashMap<(PathBuf, Name), Vec<ItemRef>>>,
}

/// What the name of a video says about which movie it is.
#[derive(PartialEq, Eq, Hash)]
struct Name {
    title: String,
    year: Option<u16>,
    edition: Option<String>,
}

impl Name {
    fn of(parsed: &ParsedName) -> Self {
        let edition = parsed.edition.as_ref().map(|edition| edition.as_str().to_lowercase());
        Self { title: parsed.title.to_lowercase(), year: parsed.year, edition }
    }
}

impl<'a> FileIndex<'a> {
    /// `found`: the files in all groups of the scan.
    pub fn new<'f>(
        known: &'a [KnownFile],
        missing: &[MediaFileId],
        found: impl Iterator<Item = &'f ScannedFile>,
    ) -> Self {
        let found: HashSet<_> = found.filter_map(known_id).collect();
        let mut gone: HashSet<_> = missing.iter().copied().collect();
        gone.extend(known.iter().filter(|file| file.missing).map(|file| file.id));
        gone.retain(|id| !found.contains(id));

        let mut gone_by_content = HashMap::new();
        let mut gone_by_folder: HashMap<_, Vec<_>> = HashMap::new();
        for file in known.iter().filter(|file| gone.contains(&file.id)) {
            if file.size > 0 {
                gone_by_content.entry((file.size, file.modified)).and_modify(|same| *same = None).or_insert(Some(file));
            }
            gone_by_folder.entry(file.path.parent().unwrap_or(Path::new(""))).or_default().push(file);
        }
        let mut staying = HashSet::new();
        if !gone_by_content.is_empty() {
            let is_left = |file: &&KnownFile| !gone.contains(&file.id) && !found.contains(&file.id);
            staying
                .extend(known.iter().filter(is_left).filter(|file| is_movie_video(file)).flat_map(|file| &file.owners));
        }
        let known = known.iter().map(|file| (file.id, file)).collect();
        Self { known, gone, gone_by_content, gone_by_folder, found, staying, gone_by_name: OnceLock::new() }
    }

    pub fn is_gone(&self, file: MediaFileId) -> bool {
        self.gone.contains(&file)
    }

    pub fn is_found(&self, file: MediaFileId) -> bool {
        self.found.contains(&file)
    }

    /// Files the scan neither found nor misses: those of untouched items, and those behind a folder that cannot be read.
    pub fn away(&self) -> impl Iterator<Item = &'a KnownFile> {
        self.known.values().copied().filter(|file| !self.is_gone(file.id) && !self.is_found(file.id))
    }

    /// Items that had the file at its path until now.
    pub fn owners(&self, file: &ScannedFile) -> &'a [ItemRef] {
        known_id(file).and_then(|id| self.known.get(&id)).map_or(&[], |known| &known.owners)
    }

    pub fn role(&self, file: &ScannedFile) -> Option<&'a FileRole> {
        known_id(file).and_then(|id| self.known.get(&id)).map(|known| &known.role)
    }

    /// Items of a file that is gone and looks the same: it was renamed or moved outside the app.
    pub fn former_owners(&self, file: &ScannedFile) -> &'a [ItemRef] {
        let same = self.gone_by_content.get(&(file.size, file.modified)).copied().flatten();
        same.filter(|_| file.change == FileChange::New).map_or(&[], |known| &known.owners)
    }

    pub fn stays(&self, item: &ItemRef) -> bool {
        self.staying.contains(item)
    }

    /// Items of files that were directly in the folder and are gone.
    pub fn gone_owners(&self, folder: &Path) -> impl Iterator<Item = ItemRef> {
        self.gone_by_folder.get(folder).into_iter().flatten().flat_map(|file| file.owners.iter().copied())
    }

    /// The same for videos alone.
    pub fn gone_video_owners(&self, folder: &Path) -> impl Iterator<Item = ItemRef> {
        let gone = self.gone_by_folder.get(folder).into_iter().flatten().filter(|file| is_movie_video(file));
        gone.flat_map(|file| file.owners.iter().copied())
    }

    /// Movies without any video now, whose video was in the folder of the group and had the same title, year and edition in
    /// its name.
    pub fn replaced_owners(&self, group: &MovieGroup, bad_words: &[String]) -> &[ItemRef] {
        let key = (group.folder.clone(), Name::of(&group.parsed));
        self.gone_by_name.get_or_init(|| self.name_gone(bad_words)).get(&key).map_or(&[], Vec::as_slice)
    }

    fn name_gone(&self, bad_words: &[String]) -> HashMap<(PathBuf, Name), Vec<ItemRef>> {
        let there = self.known.values().filter(|file| is_movie_video(file) && !self.is_gone(file.id));
        let with_video: HashSet<_> = there.flat_map(|file| &file.owners).collect();
        let mut named: HashMap<_, Vec<_>> = HashMap::new();
        for (folder, files) in &self.gone_by_folder {
            for file in files.iter().filter(|file| is_movie_video(file)) {
                let Some(stem) = file.path.file_stem().and_then(|stem| stem.to_str()) else { continue };
                let owners = file.owners.iter().filter(|owner| !with_video.contains(owner)).copied();
                let name = Name::of(&parse_movie(None, stem, bad_words));
                named.entry((folder.to_path_buf(), name)).or_default().extend(owners);
            }
        }
        named
    }

    /// Whether the library still has files in or below the folder, apart from gone ones.
    pub fn is_in_use(&self, folder: &Path) -> bool {
        self.known.values().any(|file| !self.is_gone(file.id) && file.path.starts_with(folder))
    }
}

pub fn is_movie_video(file: &KnownFile) -> bool {
    file.role == FileRole::Video
}

fn known_id(file: &ScannedFile) -> Option<MediaFileId> {
    match file.change {
        FileChange::New => None,
        FileChange::Changed(id) | FileChange::Unchanged(id) => Some(id),
    }
}

pub fn videos(files: &[ScannedFile]) -> impl Iterator<Item = &ScannedFile> {
    files.iter().filter(|file| file.role == FileRole::Video)
}
