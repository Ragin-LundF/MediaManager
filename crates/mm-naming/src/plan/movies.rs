use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::release::Edition;
use mm_domain::rename::ConflictReason;
use mm_parser::parse_movie;

use super::MovieToRename;
use super::sidecars::{Renamed, attached, follow, renamed, version_label, version_names, video_target};
use super::tree::{Tree, is_at_or_below, is_video};
use super::unit::Unit;
use crate::discs::{home_of, home_of_loose, piece_of, video_name};
use crate::names::{base_of, versions};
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
        let folder = if input.stays_beside_others { folder_beside_others(movie, folder) } else { folder };
        if is_same_spelling(&folder, &movie.folder) { movie.folder.clone() } else { folder }
    };
    let is_moved = folder != movie.folder;
    let elsewhere = Elsewhere::of(movie, &versions.parts);
    let in_place: Vec<&MediaFile> =
        videos.iter().copied().filter(|video| elsewhere.find(&video.path).is_none()).collect();
    let has_disc = in_place.iter().any(|video| piece_of(&video.path).is_some());
    let parts = Parts::of(movie, &in_place);
    if is_moved && has_stuck_disc(movie, &in_place, &parts) {
        unit.conflict(&main.path, ConflictReason::CannotMove);
        return Some(unit);
    }

    // Moving the folder as a whole takes along what the library does not know.
    let shares_target = is_moved && elsewhere.is_in(movie, &folder);
    let moves_folder = is_moved && !shares_target && is_alone(movie, tree);
    let mut current_folder = movie.folder.as_path();
    if moves_folder {
        unit.add(0, movie.folder.clone(), folder.clone());
        current_folder = &folder;
    } else if is_moved
        && path_key(&folder) != path_key(&movie.folder)
        && !(shares_target && elsewhere.has_only_movable_videos(movie, &folder, tree))
    {
        unit.claim = Some(folder.clone());
    }

    let keeps_names = has_disc || templates.movie_file.is_empty();
    let mut names = Vec::new();
    let renamed = if keeps_names {
        Vec::new()
    } else {
        let folder_name = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        names = versions.names(input, templates, folder_name);
        if names.iter().any(String::is_empty) {
            unit.conflict(&main.path, ConflictReason::EmptyName);
            return Some(unit);
        }
        renamed(&versions.parts, &names, &folder)
    };

    let moves = Moves { movie, current_folder, folder: &folder, parts, elsewhere, renamed, names, keeps_names };
    moves.add_to(&mut unit);
    if unit.is_empty() {
        return None;
    }
    for video in videos.iter().filter(|video| video.missing) {
        unit.conflict(&video.path, ConflictReason::SourceMissing);
    }
    Some(unit)
}

/// `name`: the folder the movie gets.
fn folder_beside_others(movie: &Movie, name: PathBuf) -> PathBuf {
    // Several movies can share a folder with this name; it does not get another one inside.
    let has_name = movie.folder.file_name().is_some_and(|folder| path_key(Path::new(folder)) == path_key(&name));
    let around = if movie.layout == MovieLayout::SharedFolder && !has_name {
        Some(movie.folder.as_path())
    } else {
        movie.folder.parent()
    };
    around.map(|around| around.join(&name)).unwrap_or(name)
}

/// What decides where each file goes.
struct Moves<'a> {
    movie: &'a Movie,
    /// The old folder, or the new one when it moved as a whole.
    current_folder: &'a Path,
    folder: &'a Path,
    parts: Parts<'a>,
    elsewhere: Elsewhere<'a>,
    renamed: Vec<Renamed>,
    /// New names of the versions; none when the files keep theirs.
    names: Vec<String>,
    keeps_names: bool,
}

impl Moves<'_> {
    fn add_to(&self, unit: &mut Unit) {
        let mut moved: HashSet<&Path> = HashSet::new();
        let mut staying: Vec<&Path> = Vec::new();
        // New paths with the old ones.
        let mut targets: HashMap<String, &Path> = HashMap::new();
        let mut files: Vec<(&MediaFile, Option<&Version>)> = Vec::new();
        for file in self.movie.files.iter().filter(|file| !file.missing) {
            files.push((file, self.elsewhere.find(&file.path)));
        }
        // What lies in the folder of the movie chooses its names first.
        files.sort_by_key(|(_, version)| version.is_some());
        for (file, version) in files {
            let piece = piece_of(&file.path);
            let path = piece.unwrap_or(&file.path);
            if !moved.insert(path) {
                continue;
            }
            let (relative, part, current) = if let Some(version) = version {
                // The metadata of the kept movie counts, not that of the one that became a version.
                if version.stays || file.role == FileRole::Nfo {
                    staying.push(path);
                    continue;
                }
                (path.strip_prefix(version.folder).unwrap_or(path), self.parts.first, path.to_owned())
            } else if let Ok(relative) = path.strip_prefix(&self.movie.folder) {
                (relative, self.parts.first, self.current_folder.join(relative))
            } else if let Some((relative, part)) = self.parts.find(path) {
                (relative, part, path.to_owned())
            } else {
                // Left behind by an earlier rename.
                staying.push(path);
                continue;
            };
            let is_taken = |target: &Path| targets.contains_key(&path_key(target));
            let Some(target) = self.target(file, relative, part, version, is_taken) else {
                staying.push(path);
                continue;
            };
            targets.insert(path_key(&target), path);
            unit.add(1, current, target);
        }
        for path in staying {
            match targets.get(&path_key(path)) {
                // In the way of a file of the kept movie: they change places.
                Some(free) => unit.add(1, path.to_owned(), free.to_path_buf()),
                None => unit.stays.push(path.to_owned()),
            }
        }
    }

    /// New path of a file, which lies at `relative` in its folder. `None` when a file of another version has the name of
    /// one of the movie's own.
    fn target(
        &self,
        file: &MediaFile,
        relative: &Path,
        part: u8,
        version: Option<&Version>,
        is_taken: impl Fn(&Path) -> bool,
    ) -> Option<PathBuf> {
        let Self { folder, parts, renamed, names, keeps_names, .. } = self;
        let has_piece = piece_of(&file.path).is_some();
        let in_part_folder = folder.join(format!("CD{part}")).join(relative);
        let is_for_part = matches!(file.role, FileRole::Video | FileRole::Subtitle(_) | FileRole::Audio);
        if parts.has_others() && *keeps_names && (has_piece || is_for_part) {
            // Without a number in their names, the parts need folders to stay apart.
            return Some(in_part_folder);
        }
        if has_piece || *keeps_names && file.role == FileRole::Video {
            return Some(folder.join(relative));
        }
        let target = if file.role == FileRole::Video {
            video_target(file, renamed)
        } else if file.role == FileRole::Extra && relative.iter().count() > 1 {
            None
        } else {
            follow(file, renamed)
        };
        // `Subs/English.srt` would not show any more which version it is for.
        let name = version.and_then(|version| version.name.as_ref()).filter(|_| is_for_part);
        let of_version = || Some(folder.join(relative).with_file_name(attached(file, &new_name(name?, names))));
        let target = target.or_else(of_version).unwrap_or_else(|| folder.join(relative));
        if file.role == FileRole::Video || !is_taken(&target) {
            return Some(target);
        }
        if version.is_some() {
            return None;
        }
        // Every part can have its own `poster.jpg`.
        Some(if parts.has_others() { in_part_folder } else { target })
    }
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

/// A version that lies outside the folder of its movie as a whole.
struct Version<'a> {
    folder: &'a Path,
    stays: bool,
    /// Its place among the versions and its name now, unless there are several in its folder.
    name: Option<(usize, String)>,
}

/// The versions the user merged into the movie.
struct Elsewhere<'a> {
    movie: &'a Movie,
    versions: Vec<Version<'a>>,
}

impl<'a> Elsewhere<'a> {
    fn of(movie: &'a Movie, versions: &[Vec<&'a MediaFile>]) -> Self {
        let is_disc = |parts: &[&MediaFile]| parts.iter().any(|part| piece_of(&part.path).is_some());
        let is_home = |parts: &[&MediaFile]| parts.iter().any(|part| movie.is_home(&part.path));
        // A disc and another video in one folder would no longer show what belongs to what.
        let has_disc = versions.iter().any(|parts| is_home(parts) && is_disc(parts));
        let mut found: Vec<Version> = Vec::new();
        for (index, parts) in versions.iter().enumerate().filter(|(_, parts)| !is_home(parts)) {
            let stays = has_disc || is_disc(parts);
            let mut folders: Vec<&Path> =
                parts.iter().filter_map(|part| home_of(&part.path).or(part.path.parent())).collect();
            folders.dedup();
            for folder in folders {
                if let Some(known) = found.iter_mut().find(|known| known.folder == folder) {
                    known.name = None;
                    known.stays |= stays;
                } else {
                    found.push(Version { folder, stays, name: Some((index, base_of(parts))) });
                }
            }
        }
        Self { movie, versions: found }
    }

    /// The version whose folder a file is in. That folder can be around the one of the movie.
    fn find(&self, path: &Path) -> Option<&Version<'a>> {
        if self.movie.is_home(path) {
            return None;
        }
        let around = self.versions.iter().filter(|version| path.starts_with(version.folder));
        around.max_by_key(|version| version.folder.iter().count())
    }

    fn files<'b>(
        &'b self,
        movie: &'b Movie,
        folder: &'b Path,
    ) -> impl Iterator<Item = (&'b MediaFile, &'b Version<'a>)> {
        let folder = path_key(folder);
        let files = movie.files.iter().filter_map(|file| Some((file, self.find(&file.path)?)));
        files.filter(move |(file, _)| !file.missing && is_at_or_below(&path_key(&file.path), &folder))
    }

    /// Whether the movie would move into the folder of one of its own versions.
    fn is_in(&self, movie: &Movie, folder: &Path) -> bool {
        self.files(movie, folder).next().is_some()
    }

    fn has_only_movable_videos(&self, movie: &Movie, folder: &Path, tree: &Tree) -> bool {
        let movable = self.files(movie, folder).filter(|(_, version)| !version.stays);
        let movable: HashSet<String> = movable.map(|(file, _)| path_key(&file.path)).collect();
        let folder = path_key(folder);
        tree.files_at(movie.root_id, &folder).all(|file| movable.contains(file) || !is_video(file, LibraryKind::Movies))
    }
}

/// `names` are the new ones, none when the files keep theirs.
fn new_name((version, old): &(usize, String), names: &[String]) -> String {
    names.get(*version).unwrap_or(old).clone()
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
