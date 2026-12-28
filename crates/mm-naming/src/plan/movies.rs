use std::collections::HashSet;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::release::Edition;
use mm_domain::rename::ConflictReason;
use mm_parser::parse_movie;

use super::MovieToRename;
use super::sidecars::{follow, renamed, version_label, version_names, video_target};
use super::tree::{Tree, is_at_or_below, is_video};
use super::unit::Unit;
use crate::discs::{home_of, home_of_loose, piece_of, video_name};
use crate::names::versions;
use crate::paths::{is_same_spelling, path_key};
use crate::template::{MovieValues, Templates};

/// The moves of a movie; `None` when all names are right.
pub fn unit_of(input: &MovieToRename, templates: &Templates, tree: &Tree) -> Option<Unit> {
    let movie = input.movie;
    let videos: Vec<&MediaFile> = movie.files.iter().filter(|file| file.role == FileRole::Video).collect();
    let main = *videos.first()?;
    let mut unit = Unit::new(ItemRef::Movie(movie.id), movie.root_id);

    let versions = Versions::of(movie, &videos);
    let folder = if templates.movie_folder.is_empty() {
        movie.folder.clone()
    } else {
        let folder = PathBuf::from(templates.movie_folder.render(&values(input, main, versions.common)));
        if folder.as_os_str().is_empty() {
            unit.conflict(&movie.folder, ConflictReason::EmptyName);
            return Some(unit);
        }
        if is_same_spelling(&folder, &movie.folder) { movie.folder.clone() } else { folder }
    };
    let is_moved = folder != movie.folder;
    let parts = Parts::of(movie, &videos);
    if is_moved && has_stuck_disc(movie, &videos, &parts) {
        unit.conflict(&main.path, ConflictReason::CannotMove);
        return Some(unit);
    }

    // Moving the folder as a whole takes along what the library does not know.
    let moves_folder = is_moved && is_alone(movie, tree);
    let mut current_folder = movie.folder.as_path();
    if moves_folder {
        unit.add(0, movie.folder.clone(), folder.clone());
        current_folder = &folder;
    } else if is_moved && path_key(&folder) != path_key(&movie.folder) {
        unit.claim = Some(folder.clone());
    }

    let has_disc = videos.iter().any(|video| piece_of(&video.path).is_some());
    let keeps_names = has_disc || templates.movie_file.is_empty();
    let renamed = if keeps_names {
        Vec::new()
    } else {
        let folder_name = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let names = versions.names(input, templates, folder_name);
        if names.iter().any(String::is_empty) {
            unit.conflict(&main.path, ConflictReason::EmptyName);
            return Some(unit);
        }
        renamed(&versions.parts, &names, &folder)
    };

    let mut moved: HashSet<&Path> = HashSet::new();
    let mut targets: HashSet<String> = HashSet::new();
    for file in movie.files.iter().filter(|file| !file.missing) {
        let piece = piece_of(&file.path);
        let path = piece.unwrap_or(&file.path);
        if !moved.insert(path) {
            continue;
        }
        let (relative, part, current) = if let Ok(relative) = path.strip_prefix(&movie.folder) {
            (relative, parts.first, current_folder.join(relative))
        } else if let Some((relative, part)) = parts.find(path) {
            (relative, part, path.to_owned())
        } else {
            unit.conflict(path, ConflictReason::CannotMove);
            continue;
        };
        let in_part_folder = folder.join(format!("CD{part}")).join(relative);
        let is_for_part = matches!(file.role, FileRole::Video | FileRole::Subtitle(_) | FileRole::Audio);
        let target = if parts.has_others() && keeps_names && (piece.is_some() || is_for_part) {
            // Without a number in their names, the parts need folders to stay apart.
            in_part_folder
        } else if piece.is_some() || keeps_names && file.role == FileRole::Video {
            folder.join(relative)
        } else {
            let target = if file.role == FileRole::Video {
                video_target(file, &renamed)
            } else if file.role == FileRole::Extra && relative.iter().count() > 1 {
                None
            } else {
                follow(file, &renamed)
            };
            let target = target.unwrap_or_else(|| folder.join(relative));
            // Every part can have its own `poster.jpg`.
            let is_taken = parts.has_others() && file.role != FileRole::Video && targets.contains(&path_key(&target));
            if is_taken { in_part_folder } else { target }
        };
        targets.insert(path_key(&target));
        unit.add(1, current, target);
    }
    if unit.is_empty() {
        return None;
    }
    for video in videos.iter().filter(|video| video.missing) {
        unit.conflict(&video.path, ConflictReason::SourceMissing);
    }
    Some(unit)
}

fn values<'a>(input: &MovieToRename<'a>, video: &'a MediaFile, edition: Option<&'a Edition>) -> MovieValues<'a> {
    MovieValues { movie: input.movie, set: input.set, video: Some(video), edition }
}

/// The versions of a movie with the edition each of them is of.
struct Versions<'a> {
    parts: Vec<Vec<&'a MediaFile>>,
    editions: Vec<Option<Edition>>,
    /// An edition only some versions are of belongs into their names, not into that of the folder.
    is_mixed: bool,
    /// The edition of all versions.
    common: Option<&'a Edition>,
}

impl<'a> Versions<'a> {
    fn of(movie: &'a Movie, videos: &[&'a MediaFile]) -> Self {
        let parts = versions(videos);
        let edition_of =
            |video: &MediaFile| parse_movie(None, &format!("{}.mkv", video_name(&video.path)), &[]).edition;
        let editions: Vec<Option<Edition>> = parts.iter().map(|parts| edition_of(parts[0])).collect();
        let is_mixed = editions.windows(2).any(|pair| pair[0] != pair[1]);
        Self { parts, editions, is_mixed, common: movie.edition.as_ref().filter(|_| !is_mixed) }
    }

    /// New name of each version, without extension.
    fn names(&self, input: &MovieToRename, templates: &Templates, folder: &str) -> Vec<String> {
        let mut names = Vec::new();
        let mut labels = Vec::new();
        for (parts, own) in self.parts.iter().zip(&self.editions) {
            let own = own.as_ref().filter(|_| self.is_mixed);
            let render = |edition| templates.movie_file.render(&values(input, parts[0], edition));
            let name = render(own.or(self.common));
            // Servers know versions by the folder name in front; the edition becomes the label.
            let plain = render(self.common);
            names.push(if !name.starts_with(folder) && plain.starts_with(folder) { plain } else { name });
            let label = version_label(parts);
            labels.push(match own.map(Edition::as_str) {
                Some(edition) if !label.contains(edition) => format!("{edition} {label}").trim_end().to_owned(),
                _ => label,
            });
        }
        version_names(labels, names, Some(folder))
    }
}

/// Folders like `Heat CD2` beside the folder of the movie, which is that of the first part then.
struct Parts<'a> {
    first: u8,
    others: Vec<(&'a Path, u8)>,
}

impl<'a> Parts<'a> {
    fn of(movie: &Movie, videos: &[&'a MediaFile]) -> Self {
        let folder_of = |video: &&'a MediaFile| Some((home_of(&video.path).or(video.path.parent())?, video.part?));
        let (own, others): (Vec<_>, Vec<_>) =
            videos.iter().filter_map(folder_of).partition(|(folder, _)| folder.starts_with(&movie.folder));
        Self { first: own.first().map_or(1, |(_, part)| *part), others }
    }

    fn has_others(&self) -> bool {
        !self.others.is_empty()
    }

    fn find<'b>(&self, path: &'b Path) -> Option<(&'b Path, u8)> {
        self.others.iter().find_map(|(folder, part)| Some((path.strip_prefix(folder).ok()?, *part)))
    }
}

/// Whether a disc lies loose where other videos are too, so that nobody knows which files are its own.
fn has_stuck_disc(movie: &Movie, videos: &[&MediaFile], parts: &Parts) -> bool {
    let is_shared = movie.layout == MovieLayout::SharedFolder || movie.folder.as_os_str().is_empty();
    let homes = videos.iter().filter_map(|video| home_of_loose(&video.path));
    homes.into_iter().any(|home| is_shared || !home.starts_with(&movie.folder) && parts.find(home).is_none())
}

/// Whether the folder holds no video of another movie.
fn is_alone(movie: &Movie, tree: &Tree) -> bool {
    if movie.layout == MovieLayout::SharedFolder || movie.folder.as_os_str().is_empty() {
        return false;
    }
    let folder = path_key(&movie.folder);
    let own = movie.files.iter().map(|file| path_key(piece_of(&file.path).unwrap_or(&file.path)));
    let own: Vec<String> = own.collect();
    tree.files_at(movie.root_id, &folder).all(|file| {
        let relative = file[folder.len()..].trim_start_matches('/');
        own.iter().any(|own| is_at_or_below(file, own)) || !is_video(relative, LibraryKind::Movies)
    })
}
