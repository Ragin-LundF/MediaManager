use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::rename::ConflictReason;
use mm_parser::classify;

use super::MovieToRename;
use super::sidecars::{follow, renamed, version_names, video_target};
use super::tree::Tree;
use super::unit::Unit;
use crate::names::{base_of, versions};
use crate::paths::{is_same_spelling, path_key};
use crate::template::{MovieValues, Templates};

/// The moves of a movie; `None` when all names are right.
pub fn unit_of(input: &MovieToRename, templates: &Templates, tree: &Tree) -> Option<Unit> {
    let movie = input.movie;
    let disc = disc_folder(movie.layout);
    let videos: Vec<&MediaFile> = movie.files.iter().filter(|file| file.role == FileRole::Video).collect();
    let main = *videos.first()?;
    let mut unit = Unit::new(ItemRef::Movie(movie.id), movie.root_id);

    let values = |video| MovieValues { movie, set: input.set, video: Some(video) };
    let folder = if templates.movie_folder.is_empty() {
        movie.folder.clone()
    } else {
        let folder = PathBuf::from(templates.movie_folder.render(&values(main)));
        if folder.as_os_str().is_empty() {
            unit.conflict(&movie.folder, ConflictReason::EmptyName);
            return Some(unit);
        }
        if is_same_spelling(&folder, &movie.folder) { movie.folder.clone() } else { folder }
    };
    let is_moved = folder != movie.folder;

    // Moving the folder as a whole takes along what the library does not know.
    let moves_folder = is_moved && is_alone(movie, tree);
    let mut current_folder = movie.folder.as_path();
    if moves_folder {
        unit.add(0, movie.folder.clone(), folder.clone());
        current_folder = &folder;
    } else if is_moved {
        if path_key(&folder) != path_key(&movie.folder) {
            unit.claim = Some(folder.clone());
        }
        if let Some(name) = disc.and_then(|name| disc_entry(movie, name)) {
            unit.add(0, movie.folder.join(&name), folder.join(&name));
        }
    }

    let versions = versions(&videos);
    let names = if disc.is_some() || templates.movie_file.is_empty() {
        versions.iter().map(|parts| base_of(parts)).collect()
    } else {
        let names: Vec<String> = versions.iter().map(|parts| templates.movie_file.render(&values(parts[0]))).collect();
        if names.iter().any(String::is_empty) {
            unit.conflict(&main.path, ConflictReason::EmptyName);
            return Some(unit);
        }
        version_names(&versions, names, folder.file_name().and_then(|name| name.to_str()))
    };
    let renamed = if disc.is_some() { Vec::new() } else { renamed(&versions, &names, &folder) };

    for file in movie.files.iter().filter(|file| !file.missing) {
        let Ok(relative) = file.path.strip_prefix(&movie.folder) else {
            continue;
        };
        if disc.is_some_and(|disc| is_in(relative, disc)) {
            continue;
        }
        let target = if templates.movie_file.is_empty() && file.role == FileRole::Video {
            None
        } else if file.role == FileRole::Video {
            video_target(file, &renamed)
        } else if file.role == FileRole::Extra && is_in_subfolder(relative) {
            None
        } else {
            follow(&file.path, &renamed)
        };
        unit.add(1, current_folder.join(relative), target.unwrap_or_else(|| folder.join(relative)));
    }
    if unit.is_empty() {
        return None;
    }
    for video in videos.iter().filter(|video| video.missing) {
        unit.conflict(&video.path, ConflictReason::SourceMissing);
    }
    Some(unit)
}

fn disc_folder(layout: MovieLayout) -> Option<&'static str> {
    match layout {
        MovieLayout::OwnFolder | MovieLayout::SharedFolder => None,
        MovieLayout::DvdFolder => Some("VIDEO_TS"),
        MovieLayout::BlurayFolder => Some("BDMV"),
        MovieLayout::HdDvdFolder => Some("HVDVD_TS"),
    }
}

/// The disc folder as it is spelled on disk.
fn disc_entry(movie: &Movie, disc: &str) -> Option<PathBuf> {
    let relative = movie.files.iter().filter_map(|file| file.path.strip_prefix(&movie.folder).ok());
    relative.filter(|path| is_in(path, disc)).find_map(|path| path.iter().next().map(PathBuf::from))
}

fn is_in(relative: &Path, folder: &str) -> bool {
    relative.iter().next().is_some_and(|first| first.eq_ignore_ascii_case(folder)) && is_in_subfolder(relative)
}

fn is_in_subfolder(relative: &Path) -> bool {
    relative.iter().count() > 1
}

/// Whether the folder holds no video of another movie.
fn is_alone(movie: &Movie, tree: &Tree) -> bool {
    if movie.layout == MovieLayout::SharedFolder || movie.folder.as_os_str().is_empty() {
        return false;
    }
    let folder = path_key(&movie.folder);
    let own: Vec<String> = movie.files.iter().map(|file| path_key(&file.path)).collect();
    let disc = disc_folder(movie.layout);
    tree.files_at(movie.root_id, &folder).all(|file| {
        let relative = file[folder.len()..].trim_start_matches('/');
        own.iter().any(|own| own == file)
            || disc.is_some_and(|disc| is_in(Path::new(relative), disc))
            || classify(relative, LibraryKind::Movies) != FileRole::Video
    })
}
