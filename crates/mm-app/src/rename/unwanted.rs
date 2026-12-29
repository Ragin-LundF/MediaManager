//! Unwanted files: a rename moves those that match the list of the user to the Trash, and removes the folders that are
//! empty then. The preview has every one of them, so nothing goes that the user did not see.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, KnownFile, MediaFile};
use mm_domain::ids::{ItemRef, RootId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_domain::rename::{ItemRename, JournaledOperation, RenameOperation, RenamePlan};
use mm_files::{FileError, LibraryRoot};
use mm_naming::path_key;
use mm_parser::classify;
use mm_scan::{is_disc_folder, is_ignore_marker, is_ignored_folder, is_useful, modified_of};
use mm_store::Store;

use crate::items::{Scope, Target, videos};
use crate::series::Series;

/// Videos a scan does not take for one, but Kodi or another player does. Only for the cleanup: in the list of the parser
/// they would become new titles.
const MORE_VIDEOS: &[&str] = &[
    "001", "264", "265", "3g2", "amv", "av1", "f4p", "f4v", "h265", "hevc", "ivf", "m1v", "m2p", "m2t", "mpe", "mpv",
    "mxf", "obu", "ogv", "rcv", "rec", "ssif", "tp", "trp", "udf", "vc1", "vdr", "wtv", "y4m",
];
/// Other types that belong to a title although the parser does not know them. `txt`, `url`, `zip` and `rar` are not here:
/// they are what such a list is for.
const PROTECTED: &[&str] = &[
    // Subtitles
    "dfxp", "idx", "itt", "lrc", "mks", "mpsub", "sami", "sbt", "sbv", "scc", "smil", "stl", "tts", "ttml", "utf",
    "utf-8", "utf8", "xss", // Audio
    "aax", "ac4", "amr", "aob", "awb", "caf", "dff", "dsf", "dtsma", "eac3", "ec3", "m1a", "m2a", "m4r", "mp1", "mp2",
    "mpc", "ofr", "opus", "rf64", "shn", "spx", "tak", "truehd", "w64", "wv", // Images
    "apng", "avif", "heic", "heif", "ico", "j2k", "jfif", "jp2", "jpe", "jxl", "jxr", "pcx", "psd", "svg", "tga",
    "tif", "tiff", // Parts of a disc
    "bdjo", "bdm", "bdt", "bup", "cer", "clpi", "cpi", "crl", "inf", "mpls",
    // Playlists, cut lists, previews
    "bif", "cue", "edl", "m3u", "m3u8", "mpd", "pls", "wpl", "xspf",
];

/// A movie or a whole show with a folder of its own.
struct Title {
    /// The movie, or the show with its seasons and episodes.
    items: HashSet<ItemRef>,
    main: ItemRef,
    root_id: RootId,
    folder: PathBuf,
    files: Vec<MediaFile>,
}

enum Kind {
    Unwanted {
        size: u64,
        modified: Timestamp,
    },
    EmptyFolder,
    /// Stays, with everything in it.
    Other,
}

struct Found {
    /// Where it is at this point of the plan.
    path: PathBuf,
    key: String,
    /// Folders of the title around it, with the outermost one.
    depth: usize,
    kind: Kind,
}

impl Found {
    fn new(path: PathBuf, depth: usize, kind: Kind) -> Self {
        Self { key: path_key(&path), path, depth, kind }
    }

    /// `folder`: a [`path_key`].
    fn is_in(&self, folder: &str) -> bool {
        self.key.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

/// Adds the unwanted files of the picked titles to a plan. Titles with a conflict keep theirs, and so do those that
/// share their folder with others.
pub fn add(store: &Store, scope: &Scope, targets: &[Target], plan: &mut RenamePlan) -> mm_store::Result<()> {
    let patterns = patterns_of(scope);
    if patterns.iter().all(String::is_empty) {
        return Ok(());
    }
    let known = store.known_files(scope.library.id)?;
    let mut owners: BTreeMap<(RootId, String), &KnownFile> = BTreeMap::new();
    for file in known.iter().filter(|file| !file.missing) {
        owners.insert((file.root_id, path_key(&file.path)), file);
    }
    let roots: HashMap<RootId, LibraryRoot> =
        scope.library.roots.iter().filter_map(|root| Some((root.id, LibraryRoot::open(&root.path).ok()?))).collect();
    let index = Index::new(plan);
    for target in targets {
        let Some(title) = load(store, target)? else { continue };
        let Some(root) = roots.get(&title.root_id) else { continue };
        let own = index.of(&title);
        if own.iter().any(|index| !plan.items[*index].conflicts.is_empty()) {
            continue;
        }
        let start = format!("{}/", path_key(&title.folder));
        let in_folder = owners
            .range((title.root_id, start.clone())..)
            .take_while(|((root, path), _)| *root == title.root_id && path.starts_with(&start));
        if let Some(found) = read(scope, &patterns, root, &title, in_folder.map(|(_, file)| *file)) {
            clean(&title, &own, found, &index, plan);
        }
    }
    Ok(())
}

/// The unwanted files of one title as [`path_key`]s: those that a rename would move to the trash. `in_folder`: what the
/// library has in its folder.
pub fn files_of<'a>(
    store: &Store,
    scope: &Scope,
    root: &LibraryRoot,
    target: &Target,
    in_folder: impl Iterator<Item = &'a KnownFile>,
) -> mm_store::Result<HashSet<String>> {
    let Some(title) = load(store, target)? else { return Ok(HashSet::new()) };
    let found = read(scope, &patterns_of(scope), root, &title, in_folder).unwrap_or_default();
    Ok(found.into_iter().filter(|found| matches!(found.kind, Kind::Unwanted { .. })).map(|found| found.key).collect())
}

/// What is in the folder of a title. `None` when the title has none of its own, or it is reached by a link.
fn read<'a>(
    scope: &Scope,
    patterns: &[String],
    root: &LibraryRoot,
    title: &Title,
    mut in_folder: impl Iterator<Item = &'a KnownFile>,
) -> Option<Vec<Found>> {
    if title.folder.as_os_str().is_empty()
        || has_link(root.path(), &title.folder)
        || in_folder.any(|file| file.owners.iter().any(|owner| !title.items.contains(owner)))
    {
        return None;
    }
    let folder = TitleFolder {
        root,
        roles: title.files.iter().map(|file| (path_key(&file.path), &file.role)).collect(),
        is_disc: matches!(title.main, ItemRef::Movie(_))
            && videos(&title.files).filter_map(|video| video.path.file_name()?.to_str()).any(is_disc_folder),
        patterns,
        skipped: &scope.settings.scan.skipped_folders,
        scope,
    };
    let mut found = Vec::new();
    folder.read(&title.folder, 1, &mut found);
    Some(found)
}

fn load(store: &Store, target: &Target) -> mm_store::Result<Option<Title>> {
    Ok(match target {
        Target::Movie(id) => {
            let movie = store.movie(*id)?.filter(|movie| movie.layout != MovieLayout::SharedFolder);
            movie.map(|movie| Title {
                items: HashSet::from([ItemRef::Movie(*id)]),
                main: ItemRef::Movie(*id),
                root_id: movie.root_id,
                folder: movie.folder,
                files: movie.files,
            })
        }
        Target::Show(id, picked) if picked.show => Series::load(store, *id)?.map(|series| {
            let mut items = HashSet::from([ItemRef::Show(*id)]);
            items.extend(series.seasons.iter().map(|season| ItemRef::Season(season.id)));
            items.extend(series.episodes.iter().map(|episode| ItemRef::Episode(episode.id)));
            let mut files = series.show.files;
            files.extend(series.seasons.into_iter().flat_map(|season| season.files));
            files.extend(series.episodes.into_iter().flat_map(|episode| episode.files));
            Title { items, main: ItemRef::Show(*id), root_id: series.show.root_id, folder: series.show.folder, files }
        }),
        _ => None,
    })
}

struct TitleFolder<'a> {
    root: &'a LibraryRoot,
    /// What the library takes the files of the title for.
    roles: HashMap<String, &'a FileRole>,
    /// Nothing but the files directly in its folder can be unwanted then: discs have folders of any name.
    is_disc: bool,
    patterns: &'a [String],
    /// As in the settings of the scan.
    skipped: &'a [String],
    scope: &'a Scope,
}

impl TitleFolder<'_> {
    /// Returns whether a film no scan has found yet, a disc or something unknown can be in it: such a folder stays as it
    /// is, and so do those around it up to the one of the title.
    fn read(&self, folder: &Path, depth: usize, found: &mut Vec<Found>) -> bool {
        let start = found.len();
        let stays = |found: &mut Vec<Found>| {
            found.truncate(start);
            found.push(Found::new(folder.to_owned(), depth - 1, Kind::Other));
            true
        };
        let entries = fs::read_dir(self.root.path().join(folder)).and_then(Iterator::collect::<Result<Vec<_>, _>>);
        let mut entries = match entries {
            Ok(entries) if !self.is_closed(folder, &entries) => entries,
            _ => return stays(found),
        };
        if entries.is_empty() {
            found.push(Found::new(folder.to_owned(), depth - 1, Kind::EmptyFolder));
            return false;
        }
        let has_disc = entries.iter().any(|entry| entry.file_name().to_str().is_some_and(is_disc_folder));
        let is_title = depth == 1;
        if has_disc && !is_title {
            return stays(found);
        }
        let only_files = has_disc || self.is_disc;
        let mut has_film = false;
        // The plan of the job must be the one of the preview.
        entries.sort_by_key(DirEntry::file_name);
        for entry in entries {
            let path = folder.join(entry.file_name());
            let name = entry.file_name().into_string();
            match (entry.file_type(), name) {
                (Ok(kind), Ok(name)) if kind.is_dir() && !only_files && !self.is_skipped(&path, &name) => {
                    has_film |= self.read(&path, depth + 1, found);
                }
                (Ok(kind), Ok(name)) if kind.is_file() && self.is_unwanted(&path, &name) => {
                    let kind = entry.metadata().map_or(Kind::Other, |metadata| Kind::Unwanted {
                        size: metadata.len(),
                        modified: modified_of(&metadata),
                    });
                    found.push(Found::new(path, depth, kind));
                }
                // Links too: they are never followed.
                _ => found.push(Found::new(path, depth, Kind::Other)),
            }
        }
        if has_film && !is_title { stays(found) } else { has_film }
    }

    /// A folder the user keeps from the app, a disc whose files lie loose, or one with a film no scan has found yet.
    fn is_closed(&self, folder: &Path, entries: &[DirEntry]) -> bool {
        entries.iter().any(|entry| {
            let Ok(name) = entry.file_name().into_string() else { return false };
            let is_disc = is_disc_file(&name);
            let is_video = classify(&name, self.scope.library.kind) == FileRole::Video || is_more_video(&name);
            is_ignore_marker(&name)
                || is_disc
                || is_video && !name.starts_with('.') && !self.roles.contains_key(&path_key(&folder.join(&name)))
        })
    }

    fn is_skipped(&self, path: &Path, name: &str) -> bool {
        let is_name = |skipped: &String| path_key(Path::new(skipped)) == path_key(Path::new(name));
        is_ignored_folder(name)
            || is_disc_folder(name)
            || self.skipped.iter().any(is_name)
            // A disc is a file of the library.
            || self.roles.contains_key(&path_key(path))
    }

    /// Nothing that a media server could use, whatever the list says.
    fn is_unwanted(&self, path: &Path, name: &str) -> bool {
        let is_free = |role: &&FileRole| **role == FileRole::Other;
        self.roles.get(&path_key(path)).is_none_or(is_free)
            && is_unwanted_name(name, self.scope.library.kind, self.patterns)
    }
}

/// The unwanted files of a library, to compare with [`is_unwanted_name`].
pub fn patterns_of(scope: &Scope) -> Vec<String> {
    let patterns = &scope.library.rename_templates(&scope.settings).unwanted_files;
    patterns.iter().map(|pattern| path_key(Path::new(pattern.trim()))).collect()
}

/// Whether a file with this name is on the list and no media server could use it.
pub fn is_unwanted_name(name: &str, kind: LibraryKind, patterns: &[String]) -> bool {
    let folded = path_key(Path::new(name));
    !name.starts_with('.')
        && !is_useful(name, kind)
        && !has_type(name, &[MORE_VIDEOS, PROTECTED])
        && classify(name, kind) == FileRole::Other
        && patterns.iter().any(|pattern| matches(pattern, &folded))
}

/// Whether the file is one of a disc without its folder.
pub fn is_disc_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    has_type(name, &[&["bdmv"]]) || ["video_ts.", "vts_"].iter().any(|start| lower.starts_with(start))
}

/// Whether another player takes this for a video, although a scan does not.
pub fn is_more_video(name: &str) -> bool {
    has_type(name, &[MORE_VIDEOS])
}

fn has_type(name: &str, lists: &[&[&str]]) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    extension.is_some_and(|extension| lists.iter().any(|list| list.contains(&extension.as_str())))
}

/// What the titles need to know about the moves of a plan.
struct Index {
    items: HashMap<ItemRef, Vec<usize>>,
    /// Folders that get another case, with the new spelling: another title can do that for the folder around it.
    recased: HashMap<(RootId, String), PathBuf>,
    /// Folders that something is moved into, with those around them.
    filled: HashSet<(RootId, String)>,
}

impl Index {
    fn new(plan: &RenamePlan) -> Self {
        let mut index = Self { items: HashMap::new(), recased: HashMap::new(), filled: HashSet::new() };
        for (place, item) in plan.items.iter().enumerate() {
            for owner in std::iter::once(&item.item).chain(&item.also) {
                index.items.entry(*owner).or_default().push(place);
            }
            for operation in item.operations.iter().filter(|_| item.conflicts.is_empty()) {
                let RenameOperation::Move { from, to } = operation else { continue };
                index.filled.extend(to.ancestors().skip(1).map(|folder| (item.root_id, path_key(folder))));
                if path_key(from) == path_key(to) {
                    index.recased.insert((item.root_id, path_key(from)), to.clone());
                }
            }
        }
        index
    }

    /// The places of a title in the plan.
    fn of(&self, title: &Title) -> Vec<usize> {
        let mut places: Vec<usize> =
            title.items.iter().filter_map(|item| self.items.get(item)).flatten().copied().collect();
        places.sort_unstable();
        places.dedup();
        places
    }
}

/// Puts the files and the folders that are empty without them at the end of what the plan does with the title.
fn clean(title: &Title, own: &[usize], mut found: Vec<Found>, index: &Index, plan: &mut RenamePlan) {
    if found.iter().all(|found| matches!(found.kind, Kind::Other)) {
        return;
    }
    if own.is_empty() && !found.iter().any(|found| matches!(found.kind, Kind::Unwanted { .. })) {
        return;
    }
    let mut emptied: Vec<PathBuf> = Vec::new();
    for place in own {
        plan.items[*place].operations.retain(|operation| match operation {
            RenameOperation::Move { from, to } => {
                follow(&mut found, from, to);
                true
            }
            // It is not empty before the files are gone.
            RenameOperation::RemoveEmptyFolder { path } => {
                let key = path_key(path);
                let is_early = found.iter().any(|found| !matches!(found.kind, Kind::Other) && found.is_in(&key));
                emptied.extend(is_early.then(|| path.clone()));
                !is_early
            }
            _ => true,
        });
    }
    if own.is_empty() {
        // The new item runs after all others.
        for folder in title.folder.ancestors() {
            if let Some(to) = index.recased.get(&(title.root_id, path_key(folder))) {
                follow(&mut found, folder, to);
            }
        }
    }
    let mut operations = Vec::new();
    for found in &found {
        match found.kind {
            Kind::Unwanted { size, modified } => {
                operations.push(RenameOperation::Trash { path: found.path.clone(), size, modified });
            }
            Kind::EmptyFolder => emptied.push(found.path.clone()),
            Kind::Other => continue,
        }
        emptied.extend(found.path.ancestors().skip(1).take(found.depth).map(Path::to_owned));
    }
    let mut seen = HashSet::new();
    emptied.retain(|folder| {
        let key = path_key(folder);
        let stays = |found: &Found| matches!(found.kind, Kind::Other) && found.is_in(&key);
        !folder.as_os_str().is_empty()
            && seen.insert(folder.clone())
            && !found.iter().any(stays)
            && !index.filled.contains(&(title.root_id, key.clone()))
    });
    emptied.sort_by_key(|folder| std::cmp::Reverse(folder.iter().count()));
    operations.extend(emptied.into_iter().map(|path| RenameOperation::RemoveEmptyFolder { path }));
    match own.last() {
        Some(last) => plan.items[*last].operations.extend(operations),
        None => plan.items.push(ItemRename {
            item: title.main,
            also: Vec::new(),
            root_id: title.root_id,
            operations,
            conflicts: Vec::new(),
            stays: Vec::new(),
            stamp: 0,
        }),
    }
}

fn follow(found: &mut [Found], from: &Path, to: &Path) {
    let (key, depth) = (path_key(from), from.iter().count());
    for found in found.iter_mut().filter(|found| found.is_in(&key)) {
        found.path = to.iter().chain(found.path.iter().skip(depth)).collect();
        found.key = path_key(&found.path);
    }
}

/// Whether a part of a path below the root is a link. What cannot be read counts as one.
pub fn has_link(root: &Path, path: &Path) -> bool {
    let parts = path.ancestors().filter(|part| !part.as_os_str().is_empty());
    parts.into_iter().any(|part| fs::symlink_metadata(root.join(part)).map_or(true, |found| found.is_symlink()))
}

/// Whether the file of a [`RenameOperation::Trash`] still is the one of the preview.
pub fn check(root: &LibraryRoot, operation: &JournaledOperation) -> Result<PathBuf, FileError> {
    let RenameOperation::Trash { path, size, modified } = &operation.operation else {
        return Err(FileError::InvalidPath);
    };
    let place = root.resolve(path)?;
    if has_link(root.path(), path) {
        return Err(FileError::OutsideRoot);
    }
    let now = place.symlink_metadata()?;
    if !now.is_file() || (now.len(), modified_of(&now)) != (*size, *modified) {
        return Err(FileError::Changed);
    }
    Ok(path.clone())
}

/// `*` stands for any characters, `?` for one.
fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut at, mut from) = (0, 0);
    // The last star, and where the name went on behind it.
    let mut star = None;
    while from < name.len() {
        if pattern.get(at) == Some(&'*') {
            star = Some((at, from));
            at += 1;
        } else if pattern.get(at).is_some_and(|wanted| *wanted == '?' || *wanted == name[from]) {
            (at, from) = (at + 1, from + 1);
        } else if let Some((place, begin)) = star {
            star = Some((place, begin + 1));
            (at, from) = (place + 1, begin + 1);
        } else {
            return false;
        }
    }
    pattern[at..].iter().all(|rest| *rest == '*')
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn stars_and_question_marks_stand_for_other_characters() {
        for (pattern, name) in
            [("*.txt", "read me.txt"), ("rarbg*", "rarbg.com.exe"), ("a?c", "abc"), ("*a*b*", "xaab")]
        {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [("*.txt", "a.txt.nfo"), ("txt", "a.txt"), ("a?c", "ac"), ("", "a"), ("*ab", "abc")] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
    }
}
