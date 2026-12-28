use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_domain::rename::ConflictReason;
use mm_domain::tv::{Episode, Show};
use mm_parser::season_folder;

use super::ShowToRename;
use super::sidecars::{Renamed, attached, follow, renamed, version_label, version_names, video_target};
use super::tree::{Tree, is_video};
use super::unit::Unit;
use crate::discs::{home_of, home_of_loose, piece_of};
use crate::names::{subtitle_name, versions};
use crate::paths::{file_name, is_same_spelling, path_key, split_extension};
use crate::template::{EpisodeValues, SeasonValues, Templates};

/// All episodes of one video file, with the season folder they belong in.
struct Group<'a> {
    episodes: Vec<&'a Episode>,
    files: Vec<&'a MediaFile>,
    season: Option<u32>,
    /// Folder relative to the show; the current one when nothing better is known.
    folder: PathBuf,
}

/// Adds the show with its seasons as one unit, and one unit for each file with episodes.
pub fn add_units(input: &ShowToRename, templates: &Templates, tree: &Tree, units: &mut Vec<Unit>) {
    let show = input.show;
    let mut unit = Unit::new(ItemRef::Show(show.id), show.root_id);
    let folder = if templates.show_folder.is_empty() {
        show.folder.clone()
    } else {
        PathBuf::from(templates.show_folder.render(&SeasonValues { show, season: None, seasons: input.seasons }))
    };
    if folder.as_os_str().is_empty() {
        unit.conflict(&show.folder, ConflictReason::EmptyName);
        units.push(unit);
        return;
    }
    let folder = if is_same_spelling(&folder, &show.folder) { show.folder.clone() } else { folder };
    unit.add(0, show.folder.clone(), folder.clone());

    let groups = groups(input, templates);
    let season_moves = season_moves(input, templates, &groups, tree);
    for (from, to) in &season_moves {
        unit.add(1, folder.join(from), folder.join(to));
    }
    // Where a file is once the folders have moved.
    let current = |relative: &Path| {
        let moved = relative.ancestors().skip(1).find_map(|from| Some((from, season_moves.get(from)?)));
        let relative = match moved {
            Some((from, to)) => to.join(relative.strip_prefix(from).unwrap_or(relative)),
            None => relative.to_owned(),
        };
        folder.join(relative)
    };
    for season in input.seasons {
        for file in season.files.iter().filter(|file| !file.missing) {
            if let Ok(relative) = file.path.strip_prefix(&show.folder) {
                let target = season_file_target(input, templates, season.number, relative);
                unit.add(2, current(relative), folder.join(target));
            }
        }
    }

    let parent = (!unit.is_empty()).then_some(units.len());
    if parent.is_some() {
        units.push(unit);
    }
    for group in &groups {
        if let Some(mut unit) = episode_unit(input, templates, group, &folder, &current) {
            unit.parent = parent;
            units.push(unit);
        }
    }
}

fn groups<'a>(input: &ShowToRename<'a>, templates: &Templates) -> Vec<Group<'a>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut by_video: HashMap<&Path, usize> = HashMap::new();
    for episode in input.episodes {
        let videos: Vec<&MediaFile> = episode.files.iter().filter(|file| file.role == FileRole::Video).collect();
        let Some(first) = videos.first() else {
            continue;
        };
        let index = videos.iter().find_map(|video| by_video.get(video.path.as_path())).copied().unwrap_or_else(|| {
            let video = home_of_episode(input.show, &first.path).unwrap_or(&first.path);
            let folder = video.parent().and_then(|parent| parent.strip_prefix(&input.show.folder).ok());
            let folder = folder.unwrap_or(Path::new("")).to_owned();
            groups.push(Group { episodes: Vec::new(), files: Vec::new(), season: None, folder });
            groups.len() - 1
        });
        by_video.extend(videos.iter().map(|video| (video.path.as_path(), index)));
        let group = &mut groups[index];
        group.episodes.push(episode);
        for file in &episode.files {
            if !group.files.iter().any(|known| known.path == file.path) {
                group.files.push(file);
            }
        }
    }
    for group in &mut groups {
        let order = input.show.order;
        group.episodes.sort_by_key(|episode| episode.numbers.in_order(order));
        group.season =
            group.episodes.iter().find_map(|episode| episode.numbers.in_order(order)).map(|number| number.season);
        if let Some(folder) = group.season.and_then(|season| season_folder_name(input, templates, season)) {
            group.folder = folder;
        }
    }
    groups
}

/// `None` leaves the files where they are.
fn season_folder_name(input: &ShowToRename, templates: &Templates, season: u32) -> Option<PathBuf> {
    if templates.season_folder.is_empty() {
        return None;
    }
    if season == 0 {
        return Some(PathBuf::from("Specials"));
    }
    let values = SeasonValues { show: input.show, season: Some(season), seasons: input.seasons };
    Some(PathBuf::from(templates.season_folder.render(&values))).filter(|folder| !folder.as_os_str().is_empty())
}

/// Season folders that can be renamed as a whole, from old to new name relative to the show. Ordered, because the same
/// files must always give the same plan: the rename compares it with the preview.
fn season_moves(
    input: &ShowToRename,
    templates: &Templates,
    groups: &[Group],
    tree: &Tree,
) -> BTreeMap<PathBuf, PathBuf> {
    let show = input.show;
    let mut targets: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut own_videos: Vec<String> = Vec::new();
    for group in groups {
        for video in group.files.iter().filter(|file| file.role == FileRole::Video) {
            own_videos.push(path_key(piece_of(&video.path).unwrap_or(&video.path)));
            if let Some(folder) = season_folder_of(show, &video.path) {
                targets.entry(folder).or_default().push(group.folder.clone());
            }
        }
    }
    own_videos.sort_unstable();
    for season in input.seasons {
        for file in &season.files {
            if let Some(folder) = season_folder_of(show, &file.path)
                && let Some(target) = season_folder_name(input, templates, season.number)
            {
                targets.entry(folder).or_default().push(target);
            }
        }
    }
    let mut moves: Vec<(PathBuf, PathBuf)> = targets
        .into_iter()
        .filter(|(_, targets)| targets.windows(2).all(|pair| pair[0] == pair[1]))
        .filter_map(|(folder, mut targets)| Some((folder, targets.pop()?)))
        .filter(|(from, to)| !is_same_spelling(from, to))
        .collect();
    let all = moves.clone();
    moves.retain(|(from, to)| {
        let key = path_key(&show.folder.join(from));
        let target = path_key(&show.folder.join(to));
        let is_free = key == target || !tree.exists(show.root_id, &target);
        let is_only = all.iter().filter(|(_, other)| path_key(other) == path_key(to)).count() == 1;
        let is_apart = !Path::new(&target).starts_with(&key) || key == target;
        let has_foreign_video = || {
            tree.files_at(show.root_id, &key).any(|file| {
                // Paths inside of a disc are not in the list, but the disc is.
                let own = piece_of(Path::new(file)).map_or(file.to_owned(), path_key);
                own_videos.binary_search(&own).is_err()
                    && is_video(file[key.len()..].trim_start_matches('/'), LibraryKind::Tv)
            })
        };
        is_free && is_only && is_apart && !has_foreign_video()
    });
    moves.into_iter().collect()
}

/// The season folder a file is in, relative to the show.
fn season_folder_of(show: &Show, path: &Path) -> Option<PathBuf> {
    let relative = path.strip_prefix(&show.folder).ok()?;
    let is_season =
        |folder: &&Path| folder.file_name().is_some_and(|name| season_folder(&name.to_string_lossy()).is_some());
    relative.ancestors().skip(1).find(is_season).map(Path::to_owned)
}

/// Files in the season folder go to its new place, all others stay in the show folder.
fn season_file_target(input: &ShowToRename, templates: &Templates, season: u32, relative: &Path) -> PathBuf {
    let from = season_folder_of(input.show, &input.show.folder.join(relative));
    let target = from.as_ref().and_then(|_| season_folder_name(input, templates, season));
    match (from, target) {
        (Some(from), Some(target)) => target.join(relative.strip_prefix(from).unwrap_or(relative)),
        _ => relative.to_owned(),
    }
}

fn episode_unit(
    input: &ShowToRename,
    templates: &Templates,
    group: &Group,
    show_folder: &Path,
    current: &dyn Fn(&Path) -> PathBuf,
) -> Option<Unit> {
    let show = input.show;
    let videos: Vec<&MediaFile> = group.files.iter().copied().filter(|file| file.role == FileRole::Video).collect();
    let main = *videos.first()?;
    let mut unit = Unit::new(ItemRef::Episode(group.episodes[0].id), show.root_id);
    unit.items.extend(group.episodes[1..].iter().map(|episode| ItemRef::Episode(episode.id)));

    let versions = versions(&videos);
    // Without a number every such file would get the same name.
    let keeps_name = templates.episode_file.is_empty() || group.season.is_none();
    let names: Vec<String> = if keeps_name {
        versions.iter().map(|parts| crate::names::base_of(parts)).collect()
    } else {
        let render = |parts: &Vec<&MediaFile>| {
            let season = SeasonValues { show, season: group.season, seasons: input.seasons };
            templates.episode_file.render(&EpisodeValues { season, episodes: &group.episodes, video: Some(parts[0]) })
        };
        let labels = versions.iter().map(|parts| version_label(parts)).collect();
        version_names(labels, versions.iter().map(render).collect(), None)
    };
    if names.iter().any(String::is_empty) {
        unit.conflict(&main.path, ConflictReason::EmptyName);
        return Some(unit);
    }
    let new_folder = show_folder.join(&group.folder);
    let mut renamed = renamed(&versions, &names, &new_folder);
    let discs = discs(show, &mut renamed, keeps_name);
    if !keeps_name
        && let Some(stuck) = discs.iter().filter_map(|disc| disc.video.as_ref()).find(|path| is_stuck(show, path))
    {
        unit.conflict(stuck, ConflictReason::CannotMove);
        return Some(unit);
    }
    let old_folder = main.path.parent().unwrap_or(Path::new(""));
    let leaves_own_folder = old_folder != show.folder
        && old_folder.strip_prefix(&show.folder).is_ok_and(|folder| !is_same_spelling(folder, &group.folder))
        && old_folder.file_name().is_some_and(|name| season_folder(&name.to_string_lossy()).is_none());

    let mut targets: Vec<PathBuf> = Vec::new();
    let mut moved: HashSet<&Path> = HashSet::new();
    for file in group.files.iter().filter(|file| !file.missing) {
        let piece = piece_of(&file.path);
        let path = piece.unwrap_or(&file.path);
        if !moved.insert(path) {
            continue;
        }
        let Ok(relative) = path.strip_prefix(&show.folder) else {
            unit.conflict(path, ConflictReason::CannotMove);
            continue;
        };
        let disc = discs.iter().find_map(|disc| Some((disc, path.strip_prefix(&disc.old_folder).ok()?)));
        let in_folder = file.path.strip_prefix(old_folder).ok();
        let target = if let Some((disc, in_home)) = disc {
            let can_follow = piece.is_none() && file.role != FileRole::Extra;
            let target = can_follow.then(|| follow(file, std::slice::from_ref(disc))).flatten();
            Some(target.unwrap_or_else(|| disc.new_folder.join(in_home)))
        } else if file.role == FileRole::Video {
            if keeps_name { Some(new_folder.join(file_name(&file.path))) } else { video_target(file, &renamed) }
        } else if file.role == FileRole::Extra && in_folder.is_some_and(|path| path.iter().count() > 1) {
            None
        } else if let Some(target) = follow(file, &renamed) {
            Some(target)
        } else if leaves_own_folder && in_folder.is_some() {
            Some(new_folder.join(attached_name(file, &names[0], &new_folder, &targets)))
        } else {
            None
        };
        let target = target.unwrap_or_else(|| current(relative));
        targets.push(target.clone());
        unit.add(0, current(relative), target);
    }
    if unit.is_empty() {
        return None;
    }
    for video in videos.iter().filter(|video| video.missing) {
        unit.conflict(&video.path, ConflictReason::SourceMissing);
    }
    Some(unit)
}

/// The folder that holds nothing but the disc of an episode, and so moves and is named like a video.
fn home_of_episode<'a>(show: &Show, path: &'a Path) -> Option<&'a Path> {
    let is_own = |home: &&Path| {
        *home != show.folder && home.file_name().is_some_and(|name| season_folder(&name.to_string_lossy()).is_none())
    };
    home_of(path).filter(is_own)
}

/// Loose files in the folder of the show or a season: nobody knows which episode they are of.
fn is_stuck(show: &Show, path: &Path) -> bool {
    home_of_loose(path).is_some() && home_of_episode(show, path).is_none()
}

/// Takes the discs out of `renamed` and gives each a folder with the name of its episode.
fn discs(show: &Show, renamed: &mut Vec<Renamed>, keeps_name: bool) -> Vec<Renamed> {
    let is_disc = |entry: &Renamed| entry.video.as_ref().is_some_and(|path| piece_of(path).is_some());
    if !renamed.iter().any(is_disc) {
        return Vec::new();
    }
    let mut discs: Vec<Renamed> = renamed.extract_if(.., |entry| is_disc(entry)).collect();
    // The common name of the parts has no meaning for discs.
    renamed.retain(|entry| entry.video.is_some());
    // Without a folder of its own there is no name to keep.
    discs.retain(|disc| !keeps_name || disc.video.as_ref().is_some_and(|path| home_of_episode(show, path).is_some()));
    for disc in &mut discs {
        if let Some(home) = disc.video.as_ref().and_then(|path| home_of_episode(show, path)) {
            disc.old = file_name(home);
            disc.old_folder = home.to_owned();
        }
        if keeps_name {
            disc.new.clone_from(&disc.old);
        }
        disc.new_folder.push(&disc.new);
    }
    discs
}

fn attached_name(file: &MediaFile, base: &str, folder: &Path, taken: &[PathBuf]) -> String {
    let extension = file_name(&file.path);
    let extension = split_extension(&extension).1;
    // `.sub` files come with an `.idx` file of the same name.
    if let FileRole::Subtitle(tags) = &file.role
        && !extension.eq_ignore_ascii_case("sub")
        && tags.language.is_some()
    {
        let name = subtitle_name(base, tags, extension);
        if !taken.contains(&folder.join(&name)) {
            return name;
        }
    }
    attached(file, base)
}
