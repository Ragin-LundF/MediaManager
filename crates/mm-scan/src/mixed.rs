//! Tells the shows of a mixed library from its movies, and leaves the grouping to the modules of both.
//!
//! A title the library knows stays what it is; only the user changes that. Names and `tvshow.nfo` decide about the rest.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mm_domain::files::{FileRole, KnownFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_parser::{names_an_episode, parse_movie};
use regex::Regex;

use crate::folders::{Disc, File, Folder};
use crate::movies::{self, is_companion};
use crate::result::RootScan;
use crate::shows::{self, has_show_nfo};
use crate::snapshot::{Vanished, collect_ids};
use crate::{ScanRequest, names};

// The patterns are for `words` of a folder behind the title of its show, which can have a year.

/// `season 1 2017`, `staffel 1 komplett`, `s01 d1`, `1 staffel`
static SEASON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"^(?:(?:19|20)[0-9]{2} )?(?:(?:s[0-9]{1,2}|(?:season|staffel|saison|temporada) ?[0-9]{1,4})(?: |$)",
        r"|[0-9]{1,2} (?:season|staffel|saison)(?:$| [^0-9]))",
    ))
});
/// Also a film: `Series 7`.
static SERIES: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:(?:19|20)[0-9]{2} )?series ?[0-9]{1,4}(?: |$)"));
static EPISODE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:(?:19|20)[0-9]{2} )?(?:s[0-9]{1,2} ?e[0-9]|[0-9]{1,2}x[0-9]{2})"));
/// A folder with title and season: `dark staffel 1`, `dark s01 1080p`.
static TITLE_AND_SEASON: LazyLock<Regex> =
    LazyLock::new(|| pattern(r". (?:s[0-9]{2}|(?:season|staffel|saison|temporada) ?[0-9]{1,2})(?: |$)"));

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is valid")
}

pub fn group(mut root: Folder, vanished: &Vanished, request: &ScanRequest<'_>) -> RootScan {
    let known = Known::new(&root, vanished, request);
    let mut found = Found::default();
    known.divide(&mut root, true, &mut found);
    let mut scan = movies::group(&root, vanished, request.bad_words);
    scan.shows = shows::group_shows(&found.shows, vanished, request.bad_words);
    let loose = found.loose.iter().map(|file| file.scanned(file.role(&file.name, LibraryKind::Tv), None, None));
    scan.unassigned.extend(loose);
    scan
}

/// What is not for the movies.
#[derive(Default)]
struct Found {
    shows: Vec<Folder>,
    /// Episodes that lie in no show.
    loose: Vec<File>,
}

/// What the library knows of the files and folders that are there, also when they were missing or have another path.
struct Known<'a> {
    /// Folders of shows, and what the user said about folders: whether they are shows. By their paths in lower case.
    folders: HashMap<String, bool>,
    films: HashSet<PathBuf>,
    /// All folders above the videos of `films`.
    film_folders: HashSet<PathBuf>,
    /// Videos of known shows.
    episodes: HashSet<PathBuf>,
    bad_words: &'a [String],
}

impl<'a> Known<'a> {
    fn new(root: &Folder, vanished: &Vanished, request: &ScanRequest<'a>) -> Self {
        let mut known = Self {
            folders: HashMap::new(),
            films: HashSet::new(),
            film_folders: HashSet::new(),
            episodes: HashSet::new(),
            bad_words: request.bad_words,
        };
        for folder in request.folders.iter().filter(|folder| folder.root_id == request.root.id) {
            // A known show stays one, whatever was said about its folder once.
            *known.folders.entry(folder_key(&folder.folder)).or_default() |= folder.is_show;
        }

        let mut present = HashSet::new();
        collect_ids(root, &mut present);
        let by_id: HashMap<_, _> = request.known.iter().map(|file| (file.id, file)).collect();
        let vanished: HashSet<_> = vanished.ids.iter().collect();
        // Renamed or moved outside the app; `None` when several are alike.
        let mut gone: HashMap<_, Option<&KnownFile>> = HashMap::new();
        let is_gone = |file: &&KnownFile| vanished.contains(&file.id) || file.missing && !present.contains(&file.id);
        for file in request.known.iter().filter(is_gone).filter(|file| file.size > 0) {
            gone.entry((file.size, file.modified)).and_modify(|same| *same = None).or_insert(Some(file));
        }

        let files = root.all_files(&|_| false);
        let mut moved_shows: HashMap<PathBuf, usize> = HashMap::new();
        for (_, file) in &files {
            let old = match file.change.known() {
                Some(id) => by_id.get(&id).copied(),
                None => gone.get(&(file.size, file.modified)).copied().flatten(),
            };
            let Some(old) = old else { continue };
            if old.owners.iter().any(|owner| matches!(owner, ItemRef::Movie(_))) {
                known.films.insert(file.path.clone());
                if is_main_video(file) {
                    known.film_folders.extend(file.path.ancestors().skip(1).map(Path::to_owned));
                }
            } else if is_main_video(file) && old.owners.iter().any(|owner| matches!(owner, ItemRef::Episode(_))) {
                known.episodes.insert(file.path.clone());
                if file.change.known().is_none() {
                    *moved_shows.entry(moved_show(request, old, &file.path)).or_default() += 1;
                }
            }
        }
        // A single episode among other videos does not make their folder a show.
        let mut videos: HashMap<&Path, usize> = HashMap::new();
        for (_, file) in files.iter().filter(|(_, file)| is_main_video(file)) {
            for folder in file.path.ancestors().skip(1).filter(|folder| moved_shows.contains_key(*folder)) {
                *videos.entry(folder).or_default() += 1;
            }
        }
        let shows = moved_shows.iter().filter(|(folder, moved)| **moved * 2 > videos[folder.as_path()]);
        known.folders.extend(shows.map(|(folder, _)| (folder_key(folder), true)));
        known
    }

    /// Takes the shows out of a folder that is none itself. `by_signs`: else only those that are known.
    fn divide(&self, folder: &mut Folder, by_signs: bool, found: &mut Found) {
        let is_container = by_signs && (folder.is_root() || self.has_titles_below(folder));
        found.loose.extend(folder.files.extract_if(.., |file| {
            let is_new_episode = is_container && is_main_video(file) && names_an_episode(&file.name);
            self.episodes.contains(&file.path) || is_new_episode && !self.films.contains(&file.path)
        }));

        // The other seasons of what the library has as movies are no shows of their own.
        let has_films = !folder.is_root() && self.film_folders.contains(&folder.path);
        let kinds: Vec<_> = folder.folders.iter().map(|child| self.kind_of(child)).collect();
        let is_part: Vec<_> = folder.folders.iter().map(|child| has_films && self.is_part(child, folder)).collect();
        let signs: Vec<_> = folder.folders.iter().map(|child| self.has_signs(child, folder)).collect();
        for (index, mut child) in std::mem::take(&mut folder.folders).into_iter().enumerate() {
            let by_signs = by_signs && kinds[index].is_none() && !is_part[index];
            if kinds[index] == Some(true) || by_signs && signs[index] {
                self.add_show(child, folder, found);
            } else {
                self.divide(&mut child, by_signs, found);
                folder.folders.push(child);
            }
        }
    }

    /// Known titles in the folder of a show stay titles of their own. Movies go to `rest`.
    fn add_show(&self, mut show: Folder, rest: &mut Folder, found: &mut Found) {
        self.take_known(&mut show, rest, found);
        rest.folders.extend(self.split_films(&mut show));
        if !show.is_root() {
            found.shows.push(show);
        }
    }

    fn take_known(&self, folder: &mut Folder, rest: &mut Folder, found: &mut Found) {
        for mut child in std::mem::take(&mut folder.folders) {
            match self.kind_of(&child) {
                Some(true) => self.add_show(child, rest, found),
                Some(false) => {
                    self.divide(&mut child, false, found);
                    rest.folders.push(child);
                }
                None => {
                    self.take_known(&mut child, rest, found);
                    folder.folders.push(child);
                }
            }
        }
    }

    /// Takes the files of known movies out of the folder; all of it, leaving an empty one, when it has no other videos.
    fn split_films(&self, folder: &mut Folder) -> Option<Folder> {
        if !self.film_folders.contains(&folder.path) {
            return None;
        }
        if folder.all_files(&|_| false).iter().all(|(_, file)| !is_main_video(file) || self.films.contains(&file.path))
        {
            return Some(std::mem::take(folder));
        }
        let files = folder.files.extract_if(.., |file| self.films.contains(&file.path)).collect();
        let folders = folder.folders.iter_mut().filter_map(|child| self.split_films(child)).collect();
        folder.folders.retain(|child| !child.is_root());
        let (path, name) = (folder.path.clone(), folder.name.clone());
        Some(Folder { path, name, files, folders, has_changes: folder.has_changes })
    }

    /// Whether the library or the user says that the folder is a show, or that it is none.
    fn kind_of(&self, folder: &Folder) -> Option<bool> {
        self.folders.get(&folder_key(&folder.path)).copied()
    }

    /// Whether a folder without known movies looks like a show.
    fn has_signs(&self, folder: &Folder, parent: &Folder) -> bool {
        if self.film_folders.contains(&folder.path) {
            return false;
        }
        if has_show_nfo(folder) {
            return true;
        }
        if folder.folders.iter().any(|child| self.is_part(child, folder)) {
            return !folder.folders.iter().any(|child| !self.is_attached(child, folder) && self.has_show(child));
        }
        let videos: Vec<_> = folder.files.iter().filter(|file| is_main_video(file)).collect();
        let title = self.title_of(folder);
        // `Lost.S01E02.1080p.WEB/abc.mkv`, `Dark Staffel 1/01.mkv`, `Staffel 1/01.mkv`
        let is_named = names_an_episode(&folder.name)
            || TITLE_AND_SEASON.is_match(&words(&folder.name))
            || self.is_part(folder, parent);
        // `10x10 (2018)/10x10.mkv` has the name of a film.
        let is_episode = |file: &File| names_an_episode(&file.name) && words(names::stem(&file.name)) != title;
        let named = videos.iter().filter(|file| is_named || is_episode(file)).count();
        named * 2 > videos.len() && !self.is_extras(folder, parent) && !self.has_titles_below(folder)
    }

    /// Whether something with videos lies in the folder that is no part of a show in it.
    fn has_titles_below(&self, folder: &Folder) -> bool {
        folder
            .folders
            .iter()
            .any(|child| !self.is_attached(child, folder) && (has_video(child) || has_nfo_below(child)))
    }

    /// Whether the folder or one in it is a show without doubt.
    fn has_show(&self, folder: &Folder) -> bool {
        has_show_nfo(folder)
            || self.kind_of(folder) == Some(true)
            || folder.folders.iter().any(|child| self.is_part(child, folder) || self.has_show(child))
    }

    /// Whether a folder of a show holds a season or an episode.
    fn is_part(&self, folder: &Folder, show: &Folder) -> bool {
        let name = self.name_in(folder, show);
        let has_episodes = || folder.all_files(&|_| false).iter().any(|(_, file)| is_named_episode(file));
        let is_part = SEASON.is_match(&name)
            || EPISODE.is_match(&name) && names_an_episode(&folder.name)
            || name == "specials" && has_episodes()
            || SERIES.is_match(&name) && {
                let others = show.folders.iter().filter(|other| other.path != folder.path && has_video(other));
                has_episodes() || others.into_iter().any(|other| SERIES.is_match(&self.name_in(other, show)))
            };
        is_part && has_video(folder)
    }

    /// Whether the folder belongs to what lies beside it: a season, an episode, `CD1`, extras.
    fn is_attached(&self, folder: &Folder, parent: &Folder) -> bool {
        let is_disc = names::before_marker(&format!(" {}", folder.name)).is_some_and(|before| before.trim().is_empty());
        is_disc
            || self.name_in(folder, parent) == "specials"
            || self.is_extras(folder, parent)
            || self.is_part(folder, parent)
    }

    /// There are series called `Extras`.
    fn is_extras(&self, folder: &Folder, parent: &Folder) -> bool {
        let title = words(&folder.name);
        let is_own = |file: &File| is_named_episode(file) && words(&file.name).starts_with(&title);
        is_companion(folder) && !folder.files.iter().any(is_own) && {
            let has_videos = parent.files.iter().any(is_main_video);
            has_videos || parent.folders.iter().any(|child| SEASON.is_match(&self.name_in(child, parent)))
        }
    }

    /// [`words`] of the folder without the title of the folder it lies in.
    fn name_in(&self, folder: &Folder, parent: &Folder) -> String {
        without_title(&folder.name, &self.title_of(parent))
    }

    fn title_of(&self, folder: &Folder) -> String {
        words(&parse_movie(Some(&folder.name), "", self.bad_words).title)
    }
}

/// The folder a show would have when this folder, relative to a root, holds videos of it: the nearest one that is no
/// season and no episode by its name. `has_episodes`: the videos are named like episodes, so `Series 1` is a season.
#[must_use]
pub fn show_folder_of(folder: &Path, has_episodes: bool) -> &Path {
    let name = |folder: &Path| folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    let mut folder = folder;
    while let Some(parent) = folder.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        let title = words(&parse_movie(Some(&name(parent)), "", &[]).title);
        let words = without_title(&name(folder), &title);
        let is_part = SEASON.is_match(&words)
            || EPISODE.is_match(&words)
            || words == "specials"
            || has_episodes && SERIES.is_match(&words);
        if !is_part {
            break;
        }
        folder = parent;
    }
    folder
}

/// The new folder of a show whose video `old` lies at `path` now. The names below the folder are often the same.
fn moved_show(request: &ScanRequest<'_>, old: &KnownFile, path: &Path) -> PathBuf {
    let shows = request.folders.iter().filter(|show| show.is_show && show.root_id == old.root_id);
    let inside =
        shows.filter_map(|show| old.path.strip_prefix(&show.folder).ok()).min_by_key(|path| path.iter().count());
    if let Some(inside) = inside.filter(|inside| path.ends_with(inside)) {
        return path.iter().take(path.iter().count() - inside.iter().count()).collect();
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    show_folder_of(folder, true).to_owned()
}

fn folder_key(folder: &Path) -> String {
    names::folded(&folder.to_string_lossy())
}

/// In lower case, with one space between them.
fn words(name: &str) -> String {
    let name = names::folded(name);
    let words = name.split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

fn without_title(name: &str, title: &str) -> String {
    let name = words(name);
    name.strip_prefix(title).and_then(|rest| rest.strip_prefix(' ')).unwrap_or(&name).to_owned()
}

fn is_main_video(file: &File) -> bool {
    file.role(&file.name, LibraryKind::Tv) == FileRole::Video
}

fn is_named_episode(file: &File) -> bool {
    is_main_video(file) && names_an_episode(&file.name)
}

/// Anywhere in the folder.
fn has_video(folder: &Folder) -> bool {
    let is_video = |file: &File| file.disc == Disc::Main || names::is_video(&file.name);
    folder.files.iter().any(is_video) || folder.folders.iter().any(has_video)
}

fn has_nfo_below(folder: &Folder) -> bool {
    has_show_nfo(folder) || folder.folders.iter().any(has_nfo_below)
}
