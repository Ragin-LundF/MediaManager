//! Groups the files of a TV library.

use std::collections::{BTreeMap, HashMap};

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::parsed::ParsedName;
use mm_parser::{artwork_season, parse_episode, parse_movie, season_folder};

use crate::bases::Bases;
use crate::folders::{Disc, File, Folder};
use crate::names;
use crate::result::{EpisodeGroup, RootScan, SeasonGroup, ShowGroup};
use crate::snapshot::Vanished;
use crate::videos::version_label;

const LIBRARY: LibraryKind = LibraryKind::Tv;

pub fn group(root: &Folder, vanished: &Vanished, bad_words: &[String]) -> RootScan {
    let videos = root.files.iter().filter(|file| names::is_video(&file.name) || file.disc == Disc::Main);
    let unassigned = videos.filter(|file| file.disc != Disc::Part);
    let unassigned = unassigned.map(|file| file.scanned(file.role(&file.name, LIBRARY), None, None)).collect();
    let mut shows = Vec::new();
    for folder in &root.folders {
        add_shows(folder, vanished, bad_words, &mut shows);
    }
    RootScan { shows, unassigned, ..RootScan::default() }
}

fn add_shows(folder: &Folder, vanished: &Vanished, bad_words: &[String], shows: &mut Vec<ShowGroup>) {
    if !vanished.is_touched(folder) {
        return;
    }
    if is_container(folder) {
        for child in &folder.folders {
            add_shows(child, vanished, bad_words, shows);
        }
        return;
    }
    add_show(folder, vanished, bad_words, shows);
}

/// Groups folders that hold one show each.
pub fn group_shows(folders: &[Folder], vanished: &Vanished, bad_words: &[String]) -> Vec<ShowGroup> {
    let mut shows = Vec::new();
    for folder in folders.iter().filter(|folder| vanished.is_touched(folder)) {
        add_show(folder, vanished, bad_words, &mut shows);
    }
    shows
}

fn add_show(folder: &Folder, vanished: &Vanished, bad_words: &[String], shows: &mut Vec<ShowGroup>) {
    shows.extend(show(folder, bad_words));
    add_nested_shows(folder, vanished, bad_words, shows);
}

/// Shows inside the folder of another one have their own `tvshow.nfo`.
fn add_nested_shows(folder: &Folder, vanished: &Vanished, bad_words: &[String], shows: &mut Vec<ShowGroup>) {
    for child in &folder.folders {
        if has_show_nfo(child) {
            add_shows(child, vanished, bad_words, shows);
        } else {
            add_nested_shows(child, vanished, bad_words, shows);
        }
    }
}

pub fn has_show_nfo(folder: &Folder) -> bool {
    folder.files.iter().any(|file| file.name.eq_ignore_ascii_case("tvshow.nfo"))
}

/// A folder like `A` or `Kids` that only holds shows.
fn is_container(folder: &Folder) -> bool {
    fn has_show_below(folder: &Folder) -> bool {
        folder.folders.iter().any(|child| has_show_nfo(child) || has_show_below(child))
    }
    let has_video = folder.files.iter().any(|file| file.role(&file.name, LIBRARY) == FileRole::Video);
    let has_season = folder.folders.iter().any(|child| season_folder(&child.name).is_some());
    let is_letter = folder.name.chars().count() == 1;
    !has_video && !has_season && !has_show_nfo(folder) && (is_letter || has_show_below(folder))
}

fn show(folder: &Folder, bad_words: &[String]) -> Option<ShowGroup> {
    let files = folder.all_files(&has_show_nfo);
    let (videos, others): (Vec<_>, Vec<_>) =
        files.into_iter().partition(|(path, file)| file.role(path, LIBRARY) == FileRole::Video);
    if videos.is_empty() && !has_show_nfo(folder) {
        return None;
    }
    let mut episodes = Episodes::default();
    for (path, file) in videos {
        episodes.add_video(parse_episode(&folder.name, &path, bad_words), &path, file);
    }
    let mut show_files = Vec::new();
    let mut seasons: BTreeMap<u32, Vec<_>> = BTreeMap::new();
    for (path, file) in others {
        let role = match file.role(&path, LIBRARY) {
            FileRole::Other if names::is_image(&file.name) && episodes.bases.is_exact(&path) => {
                FileRole::Artwork(ArtworkKind::Thumb)
            }
            role => role,
        };
        let owner = episodes.owner_of(&folder.name, &path, file, &role);
        let scanned = file.scanned(role, None, None);
        if let Some(owner) = owner {
            episodes.groups[owner].files.push(scanned);
        } else if let Some(season) = season_of(&path, &file.name) {
            seasons.entry(season).or_default().push(scanned);
        } else {
            show_files.push(scanned);
        }
    }
    Some(ShowGroup {
        folder: folder.path.clone(),
        parsed: parse_movie(Some(&folder.name), "", bad_words),
        files: show_files,
        seasons: seasons.into_iter().map(|(season, files)| SeasonGroup { season, files }).collect(),
        episodes: episodes.finish(),
    })
}

fn season_of(path: &str, file_name: &str) -> Option<u32> {
    artwork_season(file_name).or_else(|| folder_of(path).split('/').find_map(season_folder))
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Season, episodes and air date.
type Number = (Option<u32>, Vec<u32>, Option<String>);

#[derive(Default)]
struct Episodes {
    groups: Vec<EpisodeGroup>,
    by_number: HashMap<Number, Vec<usize>>,
    /// Paths of the videos relative to the show, without extension.
    bases: Bases,
    /// The episode of a folder; `None` when it holds several.
    by_folder: HashMap<String, Option<usize>>,
}

impl Episodes {
    fn add_video(&mut self, parsed: ParsedName, path: &str, file: &File) {
        let scanned = file.scanned(FileRole::Video, parsed.part, version_label(&parsed));
        let is_disc_part = parsed.part.is_some();
        let index = self.same_episode(&parsed).unwrap_or(self.groups.len());
        if let Some(group) = self.groups.get_mut(index) {
            group.files.push(scanned);
        } else {
            if has_number(&parsed) {
                self.by_number.entry(number_of(&parsed)).or_default().push(index);
            }
            self.groups.push(EpisodeGroup { parsed, files: vec![scanned] });
        }

        let base = names::stem(path);
        self.bases.add(base, index);
        if let Some(base) = names::before_marker(base).filter(|_| is_disc_part) {
            self.bases.add(base, index);
        }
        let of_folder = self.by_folder.entry(folder_of(path).to_owned()).or_insert(Some(index));
        if *of_folder != Some(index) {
            *of_folder = None;
        }
    }

    /// Videos with the same number are parts or versions, unless their titles say otherwise.
    fn same_episode(&self, parsed: &ParsedName) -> Option<usize> {
        let title = |parsed: &ParsedName| parsed.episode_title.as_deref().map(names::title_key);
        self.by_number.get(&number_of(parsed))?.iter().copied().find(|index| {
            let (known, new) = (title(&self.groups[*index].parsed), title(parsed));
            known.is_none() || new.is_none() || known == new
        })
    }

    fn owner_of(&self, show_name: &str, path: &str, file: &File, role: &FileRole) -> Option<usize> {
        let in_episode_folder = || {
            let mut folder = folder_of(path);
            while !folder.is_empty() {
                let name = folder.rsplit('/').next().unwrap_or(folder);
                if season_folder(name).is_some() {
                    return None;
                }
                if let Some(episode) = self.by_folder.get(folder) {
                    return *episode;
                }
                folder = folder_of(folder);
            }
            // The other files of a disc that lies loose in the show folder.
            self.by_folder.get("").copied().flatten().filter(|_| file.disc == Disc::Part)
        };
        // `Subs/Show.S01E02/2_German.srt`
        let by_number = || {
            let parsed = matches!(role, FileRole::Subtitle(_)).then(|| parse_episode(show_name, path, &[]))?;
            match self.by_number.get(&number_of(&parsed)).map(Vec::as_slice) {
                Some([episode]) => Some(*episode),
                _ => None,
            }
        };
        self.bases.find(path).or_else(in_episode_folder).or_else(by_number)
    }

    fn finish(mut self) -> Vec<EpisodeGroup> {
        for group in &mut self.groups {
            let mut videos: Vec<_> = group.files.iter_mut().filter(|file| file.role == FileRole::Video).collect();
            if let [video] = &mut videos[..] {
                (video.part, video.version) = (None, None);
            }
        }
        self.groups
    }
}

fn has_number(parsed: &ParsedName) -> bool {
    !parsed.episodes.is_empty() || parsed.air_date.is_some()
}

fn number_of(parsed: &ParsedName) -> Number {
    (parsed.season, parsed.episodes.clone(), parsed.air_date.map(|date| date.to_string()))
}
