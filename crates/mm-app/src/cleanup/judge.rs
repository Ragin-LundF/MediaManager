//! Decides what is a leftover. Everything speaks against it: one doubt is enough to leave it alone.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::ops::Bound;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, RootId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_files::LibraryRoot;
use mm_naming::path_key;
use mm_parser::{classify, parse_movie, season_folder};
use mm_scan::{before_marker, is_grouping_folder, stem, timestamp_of};

use super::known::{Entry, Title, folders_of};
use super::read::{File, Folder, Hidden, Reader, Type};
use super::{Leftover, LeftoverKind, Origin, Seen};
use crate::app::Core;
use crate::bulk::is_note;
use crate::items::{Picked, Scope, Target};
use crate::rename::{is_unwanted_name, unwanted_files_of};

/// How many times larger than a sample its film is at least.
const TIMES: u64 = 5;
/// Samples have a minute or two. What is larger could be a film.
const LARGEST_SAMPLE: u64 = 300 * 1024 * 1024;
/// Folders that belong to what is beside them, apart from those that the parser knows.
const PARTS: [&str; 6] = ["extrafanart", "extrathumbs", "sub", "subs", "subtitle", "subtitles"];
/// Downloads that are not complete, also when the user has `*` on his list.
const PARTIAL: [&str; 11] =
    ["!qb", "!ut", "aria2", "bc!", "crdownload", "download", "filepart", "opdownload", "part", "partial", "tmp"];

/// How long what was read around a leftover counts. A folder can hold thousands of them.
const FRESH: Duration = Duration::from_secs(1);

pub struct Judge<'a> {
    pub core: &'a Core,
    pub scope: &'a Scope,
    /// The same as in `reader`.
    pub place: &'a LibraryRoot,
    pub reader: &'a Reader<'a>,
    pub around: &'a Around,
    pub root: RootId,
    pub origin: &'a Arc<Origin>,
    /// Unwanted files, see [`is_unwanted_name`].
    pub patterns: &'a [String],
}

/// With the time at which it was read.
type Timed<T> = (Instant, Rc<T>);

/// What was read lately around leftovers, by the [`path_key`] of the folder.
#[derive(Default)]
pub struct Around {
    /// Also by whether the folder was read with all that is in it.
    folders: RefCell<HashMap<(String, bool), Timed<Above>>>,
    /// The unwanted files of the titles in a folder.
    unwanted: RefCell<HashMap<String, Timed<HashSet<String>>>>,
}

/// What a folder says about those in it.
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
struct Above {
    is_closed: bool,
    is_root: bool,
    /// What the videos directly in it are called, see [`names_of`].
    names: HashSet<String>,
    /// A title lies here, perhaps in several folders: everything in it belongs together.
    is_title: bool,
    /// It has images or other files, as a title has and "Drama" can have, too.
    has_files: bool,
    has_unknown: bool,
    /// Somewhere in it. Only true for sure if all of it was read.
    may_have_video: bool,
}

impl Above {
    /// Whether its videos keep the folders in it. Only the library can tell a title of its own from a part of one.
    fn holds_together(&self, is_known: bool) -> bool {
        !self.is_root && (self.is_title || self.has_files && !is_known)
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Content {
    Nothing,
    /// NFO files, images and subtitles of a title.
    Extras,
    Other,
}

impl Judge<'_> {
    pub fn all(&self, root: &Folder) -> Vec<Leftover> {
        let mut found = Vec::new();
        self.look(root, &mut Vec::new(), &mut found);
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }

    /// The same thing as it is now, if it still is a leftover.
    pub fn again(&self, leftover: &Leftover) -> Option<Leftover> {
        let path = &leftover.path;
        let is_whole = leftover.kind == LeftoverKind::NoVideo;
        let is_known = self.was_title(&self.reader.key(path));
        let mut above: Vec<Rc<Above>> =
            path.ancestors().skip(1).map(|folder| self.read_above(folder, is_whole, is_known)).collect();
        above.reverse();
        if above.iter().any(|above| above.is_closed) {
            return None;
        }
        if matches!(leftover.kind, LeftoverKind::EmptyFolder | LeftoverKind::NoVideo) {
            return self.whole(&self.reader.read(path, None, None), &above);
        }
        let around = self.reader.read(path.parent()?, None, path.file_name());
        let mut found = Vec::new();
        if !around.is_closed {
            self.samples(&around, &mut found);
            self.unwanted(&around, &mut found);
        }
        found.into_iter().find(|found| found.path == *path)
    }

    fn read_above(&self, path: &Path, is_whole: bool, is_known: bool) -> Rc<Above> {
        let read = |is_deep: bool| {
            let key = (self.reader.key(path), is_deep);
            if let Some((time, above)) = self.around.folders.borrow().get(&key)
                && time.elapsed() < FRESH
            {
                return Rc::clone(above);
            }
            let only = if is_deep { None } else { Some(OsStr::new("")) };
            let above = Rc::new(self.above(&self.reader.read(path, None, only)));
            self.around.folders.borrow_mut().insert(key, (Instant::now(), Rc::clone(&above)));
            above
        };
        let above = read(false);
        if is_whole && above.holds_together(is_known) { read(true) } else { above }
    }

    fn look(&self, folder: &Folder, above: &mut Vec<Rc<Above>>, found: &mut Vec<Leftover>) {
        if folder.is_closed || folder.hidden.is_some() || (self.reader.is_cancelled)() {
            return;
        }
        let is_root = folder.path.as_os_str().is_empty();
        if !is_root && let Some(whole) = self.whole(folder, above) {
            found.push(whole);
            return;
        }
        let start = found.len();
        self.samples(folder, found);
        let samples: HashSet<_> = found[start..].iter().map(|sample| sample.path.clone()).collect();
        self.unwanted(folder, found);
        above.push(Rc::new(self.above(folder)));
        for child in folder.folders.iter().filter(|child| !samples.contains(&child.path)) {
            self.look(child, above, found);
        }
        above.pop();
    }

    fn above(&self, folder: &Folder) -> Above {
        let is_root = folder.path.as_os_str().is_empty();
        let key = self.reader.key(&folder.path);
        let has = |kinds: &[Type]| folder.files.iter().any(|file| kinds.contains(&file.kind));
        // Links could lead to videos.
        let videos = folder.files.iter().filter(|file| matches!(file.kind, Type::Video | Type::NoFile));
        let is_title = || {
            has(&[Type::Video, Type::Nfo, Type::Subtitle, Type::NoFile])
                || !self.reader.known.titles_of(&key).is_empty()
                || !is_grouping_folder(&folder.name) && parse_movie(None, &folder.name, &[]).year.is_some()
                || folder.folders.iter().any(|child| is_part(&child.name) || is_label(&child.name))
        };
        let (is_title, has_files) = (!is_root && is_title(), has(&[Type::Image, Type::Unknown]));
        let may_have_video = || has_video(folder) || self.reader.known.videos_below(&key).next().is_some();
        Above {
            is_closed: folder.is_closed,
            is_root,
            names: videos.flat_map(|video| names_of(stem(&video.name))).collect(),
            is_title,
            has_files,
            has_unknown: has(&[Type::Unknown, Type::NoFile]),
            may_have_video: !is_root && (is_title || has_files) && may_have_video(),
        }
    }

    /// Whether the library had a title in this folder of its own, and all its videos are gone.
    fn was_title(&self, key: &str) -> bool {
        let titles = self.reader.known.titles_of(key);
        !titles.is_empty() && titles.iter().all(|title| title.is_gone)
    }

    /// The folder with everything in it. `above`: the folders it lies in, the one of the library first.
    fn whole(&self, folder: &Folder, above: &[Rc<Above>]) -> Option<Leftover> {
        if folder.is_closed || folder.hidden.is_some() {
            return None;
        }
        let key = self.reader.key(&folder.path);
        let known = self.reader.known;
        let (kind, is_leftover) = match self.content(folder) {
            Content::Nothing => {
                // Beside files of another program, it needs its folders.
                let is_package = above.iter().any(|above| !above.is_root && above.has_unknown);
                let is_free = !has_new(folder) && !is_package && known.at_or_below(&key).next().is_none();
                (LeftoverKind::EmptyFolder, is_free)
            }
            Content::Extras => {
                let is_known = self.was_title(&key);
                let is_part = is_part(&folder.name) || is_label(&folder.name);
                let is_beside = above
                    .last()
                    .is_some_and(|above| names_of(&folder.name).iter().any(|name| above.names.contains(name)));
                let is_used = !(is_known || has_own_nfo(folder))
                    || is_part
                    || is_beside
                    || above.iter().any(|above| above.holds_together(is_known) && above.may_have_video)
                    || known.is_in_title(&key)
                    || known.at_or_below(&key).any(|entry| !entry.is_gone)
                    || self.may_be_set(&key);
                (LeftoverKind::NoVideo, !is_used)
            }
            Content::Other => return None,
        };
        if !is_leftover {
            return None;
        }
        let mut seen = Vec::new();
        see(folder, &mut seen);
        self.unlinked(&folder.path, kind, seen)
    }

    fn content(&self, folder: &Folder) -> Content {
        if folder.is_closed {
            return Content::Other;
        }
        let texts = folder.files.iter().filter(|file| matches!(file.kind, Type::Nfo | Type::Subtitle));
        let texts: HashSet<String> = texts.map(|file| path_key(Path::new(stem(&file.name)))).collect();
        let of_file = |file: &File| match file.kind {
            Type::System => Content::Nothing,
            Type::Nfo | Type::Subtitle if !file.is_new => Content::Extras,
            Type::Image if !file.is_new && self.is_artwork(folder, &texts, file) => Content::Extras,
            _ => Content::Other,
        };
        let files = folder.files.iter().map(of_file);
        files.chain(folder.folders.iter().map(|child| self.content(child))).max().unwrap_or(Content::Nothing)
    }

    /// Not a photo of the user: it has a name for artwork, that of one of the `texts` here, or the library knows it.
    fn is_artwork(&self, folder: &Folder, texts: &HashSet<String>, image: &File) -> bool {
        let name = path_key(Path::new(stem(&image.name)));
        let role = classify(&format!("{}/{}", folder.name, image.name), self.reader.kind);
        folder.hidden == Some(Hidden::Actors)
            || folder.name.eq_ignore_ascii_case("extrathumbs")
            || matches!(role, FileRole::Artwork(_))
            || name == path_key(Path::new(&folder.name))
            || texts.contains(&name)
            || self.entries(image).any(|entry| matches!(entry.file.role, FileRole::Artwork(_)))
    }

    /// Sets can have their folders beside those of the movies, and only the library tells them apart.
    fn may_be_set(&self, key: &str) -> bool {
        let is_beside_sets = folders_of(key).next().is_some_and(|above| self.reader.known.is_set_folder(above));
        is_beside_sets && self.reader.known.at_or_below(key).next().is_none()
    }

    fn entries(&self, file: &File) -> impl Iterator<Item = &Entry> {
        let key = self.reader.key(&file.path);
        self.reader.known.at(&key).collect::<Vec<_>>().into_iter()
    }

    /// Videos in it that a scan takes for a title, and that are there as a whole.
    fn films<'f>(&self, folder: &'f Folder) -> Vec<&'f File> {
        let is_film = |file: &&File| {
            file.kind == Type::Video
                && classify(&file.name, self.reader.kind) == FileRole::Video
                && !is_note(&file.path)
        };
        folder.files.iter().filter(is_film).collect()
    }

    /// Samples beside the film they belong to, or a folder of them.
    fn samples(&self, folder: &Folder, found: &mut Vec<Leftover>) {
        let films = self.films(folder);
        if films.is_empty() || is_about_samples(&folder.name) || films.iter().any(|film| is_about_samples(&film.name)) {
            return;
        }
        let is_one_title = self.is_one_title(folder, &films);
        let mut by_name: BTreeMap<String, Vec<&File>> = BTreeMap::new();
        for film in &films {
            by_name.entry(path_key(Path::new(stem(&film.name)))).or_default().push(film);
        }
        let is_sample = |file: &File| {
            let named = by_name.get(&path_key(Path::new(before_sample(stem(&file.name)))));
            let films = named.or(is_one_title.then_some(&films)).map_or(&[][..], Vec::as_slice);
            file.kind == Type::Video
                && !file.is_new
                && file.size <= LARGEST_SAMPLE
                && self.entries(file).all(|entry| matches!(entry.file.role, FileRole::Sample))
                && !films.is_empty()
                && films.iter().all(|film| !film.is_new && film.size > 0 && film.size / TIMES >= file.size)
        };
        for file in folder.files.iter().filter(|file| classify(&file.name, self.reader.kind) == FileRole::Sample) {
            // A film with this word in its name has it in its folder and its other versions, too.
            let name = path_key(Path::new(stem(&file.name)));
            let is_of_folder = path_key(Path::new(&folder.name)).starts_with(&name);
            let next = by_name.range::<String, _>((Bound::Included(&name), Bound::Unbounded)).next();
            let is_of_film = next.is_some_and(|(film, _)| film.starts_with(&name));
            if is_sample(file) && !is_of_folder && !is_of_film {
                found.extend(self.unlinked(&file.path, LeftoverKind::Sample, vec![seen(file)]));
            }
        }
        let is_named = |child: &&Folder| ["sample", "samples"].iter().any(|name| child.name.eq_ignore_ascii_case(name));
        for child in folder.folders.iter().filter(is_named).filter(|child| !child.is_closed) {
            let videos = child.files.iter().filter(|file| file.kind != Type::System);
            let is_free = child.folders.iter().all(|below| self.content(below) == Content::Nothing);
            if is_free && videos.clone().next().is_some() && videos.clone().all(is_sample) {
                let mut seen = Vec::new();
                see(child, &mut seen);
                found.extend(self.unlinked(&child.path, LeftoverKind::Sample, seen));
            }
        }
    }

    /// Whether all films in a folder are those of one title, as the library says.
    fn is_one_title(&self, folder: &Folder, films: &[&File]) -> bool {
        let owners = |film: &&File| -> Option<Vec<ItemRef>> {
            let mut entries = self.entries(film).filter(|entry| !entry.file.missing);
            entries.next().map(|entry| entry.file.owners.clone()).filter(|owners| !owners.is_empty())
        };
        let first = films.first().and_then(owners);
        !folder.path.as_os_str().is_empty() && first.is_some() && films.iter().all(|film| owners(film) == first)
    }

    /// What a rename of the title would move to the trash, but for what is new or a download.
    fn unwanted(&self, folder: &Folder, found: &mut Vec<Leftover>) {
        for file in &folder.files {
            let extension = file.path.extension().and_then(OsStr::to_str).unwrap_or_default();
            let is_unwanted = file.kind == Type::Unknown
                && !file.name.is_empty()
                && !file.is_new
                && !PARTIAL.iter().any(|partial| extension.eq_ignore_ascii_case(partial))
                && is_unwanted_name(&file.name, self.reader.kind, self.patterns)
                && self.entries(file).all(|entry| entry.file.role == FileRole::Other);
            if is_unwanted && self.goes_with_rename(&file.path) {
                found.extend(self.unlinked(&file.path, LeftoverKind::Unwanted, vec![seen(file)]));
            }
        }
    }

    /// Whether it is an unwanted file of the title whose folder it lies in, and that title has a video.
    fn goes_with_rename(&self, path: &Path) -> bool {
        let known = self.reader.known;
        let folders = path.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty());
        let mut folders = folders.map(|folder| self.reader.key(folder));
        let Some(home) = folders.find(|folder| !known.titles_of(folder).is_empty()) else { return false };
        let name = path_key(path);
        if let Some((time, files)) = self.around.unwanted.borrow().get(&home)
            && time.elapsed() < FRESH
        {
            return files.contains(&name);
        }
        let mut files = HashSet::new();
        if known.videos_below(&home).any(|video| video.place().exists()) {
            for title in known.titles_of(&home) {
                files.extend(self.unwanted_of(title, &home));
            }
        }
        let is_unwanted = files.contains(&name);
        self.around.unwanted.borrow_mut().insert(home, (Instant::now(), Rc::new(files)));
        is_unwanted
    }

    fn unwanted_of(&self, title: &Title, home: &str) -> HashSet<String> {
        let target = match title.item {
            ItemRef::Movie(id) => Target::Movie(id),
            ItemRef::Show(id) => Target::Show(id, Picked { show: true, ..Picked::default() }),
            _ => return HashSet::new(),
        };
        let in_folder = self.reader.known.at_or_below(home).map(|entry| &entry.file).filter(|file| !file.missing);
        unwanted_files_of(&self.core.store, self.scope, self.place, &target, in_folder).unwrap_or_else(|error| {
            tracing::warn!(%error, "the unwanted files of a title stay");
            HashSet::new()
        })
    }

    /// `None` when somebody reaches it, or something in it, through a link.
    fn unlinked(&self, path: &Path, kind: LeftoverKind, seen: Vec<Seen>) -> Option<Leftover> {
        let (key, root) = (self.reader.key(path), path_key(self.reader.root));
        let start = format!("{key}/");
        let is_target = self.origin.links.contains(&key)
            || self.origin.links.range(start.clone()..).next().is_some_and(|link| link.starts_with(&start))
            || folders_of(&key).take_while(|folder| *folder != root).any(|folder| self.origin.links.contains(folder));
        let is_reached = |seen: &Seen| {
            let place = self.reader.root.join(&seen.path);
            let modified = seen.modified.map_or(Timestamp(0), timestamp_of);
            !seen.is_folder && self.reader.known.is_linked(&place, seen.size, modified)
        };
        if is_target || seen.iter().any(is_reached) {
            return None;
        }
        let size = seen.iter().map(|seen| seen.size).sum();
        let (library, root, origin) = (self.scope.library.id, self.root, Arc::clone(self.origin));
        Some(Leftover { library, root, kind, path: path.to_owned(), size, seen, origin })
    }
}

fn is_part(name: &str) -> bool {
    PARTS.iter().any(|part| name.eq_ignore_ascii_case(part))
        || season_folder(name).is_some()
        || classify(&format!("{name}/x.mkv"), LibraryKind::Movies) != FileRole::Video
}

/// "4K", "Director's Cut", "CD1": it says which one of a title, but not which title.
fn is_label(name: &str) -> bool {
    let parsed = parse_movie(None, &format!("Title {name}"), &[]);
    parsed.year.is_none() && parsed.title.eq_ignore_ascii_case("title")
        || before_marker(&format!(" {name}")).is_some_and(|before| before.trim().is_empty())
}

/// The name itself, and only the letters and digits of the title in it.
fn names_of(name: &str) -> [String; 2] {
    let title = path_key(Path::new(&parse_movie(None, name, &[]).title));
    [path_key(Path::new(name)), title.chars().filter(|character| character.is_alphanumeric()).collect()]
}

/// An NFO file that says this folder is the one of a movie or series. "Heat CD2" could be a part of one.
fn has_own_nfo(folder: &Folder) -> bool {
    let is_own = |file: &File| {
        let name = stem(&file.name);
        ["movie", "tvshow"].iter().any(|own| name.eq_ignore_ascii_case(own))
            || path_key(Path::new(name)) == path_key(Path::new(&folder.name))
    };
    before_marker(&folder.name).is_none() && folder.files.iter().any(|file| file.kind == Type::Nfo && is_own(file))
}

/// What is not known or was not read could be one.
fn has_video(folder: &Folder) -> bool {
    let is_other = |file: &File| matches!(file.kind, Type::Video | Type::NoFile | Type::Unknown);
    folder.is_closed || folder.files.iter().any(is_other) || folder.folders.iter().any(has_video)
}

/// Whether a film could be called like this: "Sample", "Sample (2010)".
fn is_about_samples(name: &str) -> bool {
    let word: String = name.chars().take_while(|character| character.is_alphanumeric()).collect();
    ["sample", "samples"].iter().any(|sample| word.eq_ignore_ascii_case(sample))
}

/// `Heat` of `Heat-sample`; nothing of `sample`.
fn before_sample(stem: &str) -> &str {
    let end = stem.len().saturating_sub("sample".len());
    match stem.get(end..) {
        Some(word) if word.eq_ignore_ascii_case("sample") => stem[..end].trim_end_matches(['-', '_', '.', ' ']),
        _ => stem,
    }
}

fn has_new(folder: &Folder) -> bool {
    folder.is_new || folder.folders.iter().any(has_new)
}

fn seen(file: &File) -> Seen {
    Seen { path: file.path.clone(), is_folder: false, size: file.size, modified: file.modified }
}

/// The folder first, then what is in it.
fn see(folder: &Folder, all: &mut Vec<Seen>) {
    all.push(Seen { path: folder.path.clone(), is_folder: true, size: 0, modified: folder.modified });
    all.extend(folder.files.iter().map(seen));
    folder.folders.iter().for_each(|child| see(child, all));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_is_named_after_its_film() {
        for (name, film) in
            [("Heat-sample", "Heat"), ("Heat.SAMPLE", "Heat"), ("sample", ""), ("Heat", "Heat"), ("ä", "ä")]
        {
            assert_eq!(before_sample(name), film, "{name}");
        }
        assert!(["Sample", "sample.mkv", "Sample (2010)"].iter().all(|name| is_about_samples(name)));
        assert!(!is_about_samples("Sampler") && !is_about_samples("Heat-sample.mkv"));
    }
}
