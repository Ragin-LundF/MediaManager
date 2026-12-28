use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_domain::rename::ConflictReason;
use mm_domain::tv::{Episode, Show};
use mm_parser::{classify, season_folder};

use super::ShowToRename;
use super::sidecars::{attached, follow, renamed, version_names, video_target};
use super::tree::Tree;
use super::unit::Unit;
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
            let folder = first.path.parent().and_then(|parent| parent.strip_prefix(&input.show.folder).ok());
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

/// Season folders that can be renamed as a whole, from old to new name relative to the show.
fn season_moves(
    input: &ShowToRename,
    templates: &Templates,
    groups: &[Group],
    tree: &Tree,
) -> HashMap<PathBuf, PathBuf> {
    let show = input.show;
    let mut targets: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut own_videos: Vec<String> = Vec::new();
    for group in groups {
        for video in group.files.iter().filter(|file| file.role == FileRole::Video) {
            own_videos.push(path_key(&video.path));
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
                own_videos.binary_search_by(|own| own.as_str().cmp(file)).is_err()
                    && classify(file[key.len()..].trim_start_matches('/'), LibraryKind::Tv) == FileRole::Video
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
        version_names(&versions, versions.iter().map(render).collect(), None)
    };
    if names.iter().any(String::is_empty) {
        unit.conflict(&main.path, ConflictReason::EmptyName);
        return Some(unit);
    }
    let new_folder = show_folder.join(&group.folder);
    let renamed = renamed(&versions, &names, &new_folder);
    let old_folder = main.path.parent().unwrap_or(Path::new(""));
    let leaves_own_folder = old_folder != show.folder
        && old_folder.strip_prefix(&show.folder).is_ok_and(|folder| !is_same_spelling(folder, &group.folder))
        && old_folder.file_name().is_some_and(|name| season_folder(&name.to_string_lossy()).is_none());

    let mut targets: Vec<PathBuf> = Vec::new();
    for file in group.files.iter().filter(|file| !file.missing) {
        let Ok(relative) = file.path.strip_prefix(&show.folder) else {
            continue;
        };
        let in_folder = file.path.strip_prefix(old_folder).ok();
        let target = if file.role == FileRole::Video {
            if keeps_name { Some(new_folder.join(file_name(&file.path))) } else { video_target(file, &renamed) }
        } else if file.role == FileRole::Extra && in_folder.is_some_and(|path| path.iter().count() > 1) {
            None
        } else if let Some(target) = follow(&file.path, &renamed) {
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
    attached(&file.path, base)
}
