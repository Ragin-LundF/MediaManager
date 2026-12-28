//! Groups the files of a movie library.

use std::path::PathBuf;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_parser::{classify, find_stacks, parse_movie};

use crate::bases::Bases;
use crate::folders::{Disc, File, Folder};
use crate::names;
use crate::result::{MovieGroup, RootScan, ScannedFile};
use crate::snapshot::Vanished;
use crate::videos::{Movie, Video, are_discs, group_videos};

const LIBRARY: LibraryKind = LibraryKind::Movies;

pub fn group(root: &Folder, vanished: &Vanished, bad_words: &[String]) -> RootScan {
    let mut grouping = Grouping { vanished, bad_words, scan: RootScan::default() };
    grouping.folder(root);
    grouping.scan
}

struct Grouping<'a> {
    vanished: &'a Vanished,
    bad_words: &'a [String],
    scan: RootScan,
}

impl Grouping<'_> {
    fn folder(&mut self, folder: &Folder) {
        let is_touched = self.vanished.is_touched(folder);
        if !is_touched && !folder.is_root() {
            return;
        }
        let videos = main_videos(folder);
        let (nested, own): (Vec<_>, Vec<_>) = folder.folders.iter().partition(|child| {
            let belongs_here = !videos.is_empty() && !folder.is_root() && is_companion(child);
            !belongs_here && (folder.is_root() || holds_movies(child))
        });

        if is_touched {
            let movies = group_videos(folder, &videos, nested.is_empty(), self.bad_words);
            if self.is_own_folder(folder, &movies, &nested) {
                return self.add_own_folder(folder, &movies[0]);
            }
            if videos.is_empty() && self.add_parts_below(folder, &nested) {
                return;
            }
            self.add_shared_folder(folder, &movies, &own);
        }
        self.nested_folders(&nested);
    }

    fn is_own_folder(&self, folder: &Folder, movies: &[Movie], nested: &[&Folder]) -> bool {
        let [movie] = movies else {
            return false;
        };
        let is_disc = movie.videos.iter().any(|video| video.file.disc == Disc::Main);
        let title = |name| names::title_key(&parse_movie(None, name, self.bad_words).title);
        !folder.is_root()
            && (nested.is_empty() || is_disc)
            && (is_disc
                || title(&folder.name) == title(&movie.name)
                || !names::is_grouping_folder(&folder.name) && !self.is_category(folder, movie))
    }

    /// `Adventure/Heat.mkv`: nothing but the name of the video tells which film this is.
    fn is_category(&self, folder: &Folder, movie: &Movie) -> bool {
        let [video] = &movie.videos[..] else {
            return false;
        };
        let own_name = parse_movie(None, &folder.name, self.bad_words);
        let (folder_title, file_title) = (names::title_key(&own_name.title), names::title_key(&movie.parsed.title));
        let base = names::folded(names::stem(&video.file.name));
        // Files like `movie.nfo` or `poster.jpg` lie only in the folder of a single movie.
        let has_general_files = folder.files.iter().any(|file| !names::folded(&file.name).starts_with(&base));
        let folder_is_clear = own_name.year.is_some() || !own_name.ids.is_empty() || own_name.edition.is_some();
        !folder_is_clear
            && movie.parsed.year.is_none()
            && !has_general_files
            && !names::says_nothing(&file_title)
            && !folder_title.contains(&file_title)
            && !file_title.contains(&folder_title)
    }

    fn add_own_folder(&mut self, folder: &Folder, movie: &Movie) {
        let parsed = parse_movie(Some(&folder.name), &movie.name, self.bad_words);
        let files = own_files(folder, movie, None);
        self.scan.movies.push(MovieGroup {
            folder: folder.path.clone(),
            layout: layout_of(&movie.videos),
            parsed,
            files,
        });
    }

    /// Files are matched to the movies by name; the others belong to nobody.
    fn add_shared_folder(&mut self, folder: &Folder, movies: &[Movie], companions: &[&Folder]) {
        let mut bases = Bases::default();
        for (index, movie) in movies.iter().enumerate() {
            for base in &movie.bases {
                bases.add(base, index);
            }
        }
        let mut files: Vec<Vec<ScannedFile>> =
            movies.iter().map(|movie| movie.videos.iter().map(scanned_video).collect()).collect();
        let is_main = |file: &File| file.role(&file.name, LIBRARY) == FileRole::Video;
        let direct = folder.files.iter().filter(|file| !is_main(file)).map(|file| (file.name.clone(), file));
        let below = companions.iter().flat_map(|companion| {
            let files = companion.all_files(&|_| false).into_iter();
            files.map(|(path, file)| (format!("{}/{path}", companion.name), file))
        });
        for (path, file) in direct.chain(below) {
            let owner = bases.find(&path).or_else(|| bases.find(&file.name));
            let scanned = file.scanned(role_of(file, &path, &bases), None, None);
            match owner {
                Some(owner) => files[owner].push(scanned),
                None if names::is_video(&file.name) && file.disc != Disc::Part => self.scan.unassigned.push(scanned),
                None => {}
            }
        }
        for (movie, files) in movies.iter().zip(files) {
            let layout = match layout_of(&movie.videos) {
                MovieLayout::OwnFolder => MovieLayout::SharedFolder,
                disc => disc,
            };
            let (folder, parsed) = (folder.path.clone(), movie.parsed.clone());
            self.scan.movies.push(MovieGroup { folder, layout, parsed, files });
        }
    }

    fn nested_folders(&mut self, nested: &[&Folder]) {
        let mut is_part = vec![false; nested.len()];
        for stack in self.folder_stacks(nested).into_iter().filter(|stack| !stack.name.is_empty()) {
            for (index, _) in &stack.members {
                is_part[*index] = true;
            }
            let parts: Vec<_> = stack.members.iter().map(|(index, part)| (nested[*index], *part)).collect();
            if parts.iter().any(|(folder, _)| self.vanished.is_touched(folder)) {
                self.add_parts(parts[0].0.path.clone(), &stack.name, &parts);
            }
        }
        for (folder, _) in nested.iter().zip(is_part).filter(|(_, is_part)| !is_part) {
            self.folder(folder);
        }
    }

    /// `Movie/CD1/…`, `Movie/CD2/…`; false when the folders are something else.
    fn add_parts_below(&mut self, folder: &Folder, nested: &[&Folder]) -> bool {
        let stacks = self.folder_stacks(nested);
        let [stack] = &stacks[..] else {
            return false;
        };
        if folder.is_root() || !stack.name.is_empty() || stack.members.len() != nested.len() {
            return false;
        }
        let parts: Vec<_> = stack.members.iter().map(|(index, part)| (nested[*index], *part)).collect();
        self.add_parts(folder.path.clone(), &folder.name, &parts);
        let is_part = |child: &Folder| nested.iter().any(|part| part.path == child.path);
        let others = folder.all_files(&is_part).into_iter();
        let others = others.map(|(path, file)| file.scanned(role_of(file, &path, &Bases::default()), None, None));
        if let Some(movie) = self.scan.movies.last_mut() {
            movie.files.extend(others);
        }
        true
    }

    fn add_parts(&mut self, path: PathBuf, name: &str, parts: &[(&Folder, u8)]) {
        let mut files = Vec::new();
        let mut layout = MovieLayout::OwnFolder;
        let mut parsed = parse_movie(None, name, self.bad_words);
        for (folder, part) in parts {
            for movie in group_videos(folder, &main_videos(folder), true, self.bad_words) {
                if files.is_empty() {
                    layout = layout_of(&movie.videos);
                    parsed = parse_movie(Some(name), &movie.name, self.bad_words);
                }
                files.extend(own_files(folder, &movie, Some(*part)));
            }
        }
        self.scan.movies.push(MovieGroup { folder: path, layout, parsed, files });
    }

    /// Folders like `Movie CD1` and `Movie CD2` that hold one video each. The name is empty for `CD1` and `CD2`.
    fn folder_stacks(&self, folders: &[&Folder]) -> Vec<mm_parser::Stack> {
        // The parser wants something before the marker.
        let folder_names: Vec<_> = folders.iter().map(|folder| format!(" {}", folder.name)).collect();
        let folder_names: Vec<_> = folder_names.iter().map(String::as_str).collect();
        let mut stacks = find_stacks(&folder_names);
        stacks.retain_mut(|stack| {
            stack.name = stack.name.trim().to_owned();
            are_discs(stack.members.iter().map(|(index, part)| (folder_names[*index], *part)))
                && stack.members.iter().all(|(index, _)| self.is_single_movie(folders[*index]))
        });
        stacks
    }

    fn is_single_movie(&self, folder: &Folder) -> bool {
        let is_alone = !folder.folders.iter().any(|child| !is_companion(child) && holds_movies(child));
        is_alone && group_videos(folder, &main_videos(folder), true, self.bad_words).len() == 1
    }
}

fn main_videos(folder: &Folder) -> Vec<&File> {
    folder.files.iter().filter(|file| file.role(&file.name, LIBRARY) == FileRole::Video).collect()
}

/// Folders with extras, trailers or samples.
pub fn is_companion(folder: &Folder) -> bool {
    classify(&format!("{}/x.mkv", folder.name), LIBRARY) != FileRole::Video
}

/// A folder named "Shorts" can also be a genre: then the videos lie in folders of their own.
fn holds_movies(folder: &Folder) -> bool {
    let has_videos = !main_videos(folder).is_empty();
    !(has_videos && is_companion(folder)) && (has_videos || folder.folders.iter().any(holds_movies))
}

/// Everything in the folder of a movie belongs to it.
fn own_files(folder: &Folder, movie: &Movie, folder_part: Option<u8>) -> Vec<ScannedFile> {
    let mut bases = Bases::default();
    for base in &movie.bases {
        bases.add(base, 0);
    }
    let mut files: Vec<_> = movie.videos.iter().map(scanned_video).collect();
    for video in &mut files {
        video.part = folder_part.or(video.part);
    }
    let others = folder.all_files(&|_| false).into_iter();
    let others = others.filter(|(_, file)| movie.videos.iter().all(|video| video.file.path != file.path));
    files.extend(others.map(|(path, file)| file.scanned(role_of(file, &path, &bases), None, None)));
    files
}

fn scanned_video(video: &Video) -> ScannedFile {
    video.file.scanned(FileRole::Video, video.part, video.version.clone())
}

/// Role of a file that is not one of the main videos.
fn role_of(file: &File, path: &str, bases: &Bases) -> FileRole {
    match file.role(path, LIBRARY) {
        // Somewhere below the folder of a movie that has its video already.
        FileRole::Video => FileRole::Extra,
        FileRole::Other if names::is_image(&file.name) && bases.is_exact(path) => {
            FileRole::Artwork(ArtworkKind::Poster)
        }
        role => role,
    }
}

fn layout_of(videos: &[Video]) -> MovieLayout {
    let folder_layout = |name: &str| match name.to_ascii_lowercase().as_str() {
        "video_ts" => Some(MovieLayout::DvdFolder),
        "bdmv" => Some(MovieLayout::BlurayFolder),
        "hvdvd_ts" => Some(MovieLayout::HdDvdFolder),
        _ => None,
    };
    videos.iter().find_map(|video| folder_layout(&video.file.name)).unwrap_or(MovieLayout::OwnFolder)
}
