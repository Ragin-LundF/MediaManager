//! Versions of a movie: naming them, making one a movie of its own, and making several movies one.
//!
//! Only the library changes. The files keep their names and places until the user renames the movie.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId, MovieId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::metadata::UserState;
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::parsed::ParsedName;
use mm_domain::release::Edition;
use mm_naming::names::versions;
use mm_naming::template::resolution_name;
use mm_parser::parse_movie;
use mm_scan::{Bases, before_marker, stem, version_label};
use mm_store::Store;

use crate::App;
use crate::app::{Core, now};
use crate::items::{Scope, label_of, problem, videos};
use crate::jobs::{JobContext, Stop};
use crate::rename::folder_of;
use crate::scan::{add_bases, merge_user, read_new};
use crate::sets::Sets;

impl App {
    /// Names versions, each given by one of its videos. Without a name it gets the one its file suggests.
    pub fn start_name_versions(&self, library: LibraryId, movie: MovieId, names: Vec<(MediaFileId, String)>) -> JobId {
        self.start_sorting(library, movie, move |core| name_versions(core, movie, &names))
    }

    /// Makes the version a video belongs to a movie of its own, with all its parts and the files named after it.
    pub fn start_split(&self, library: LibraryId, movie: MovieId, video: MediaFileId) -> JobId {
        self.start_sorting(library, movie, move |core| split(core, library, movie, video))
    }

    /// Makes the videos of `others` versions of `movie`, whose metadata stays; `others` are gone then. All must lie
    /// in the same folder of the library.
    pub fn start_merge(&self, library: LibraryId, movie: MovieId, others: Vec<MovieId>) -> JobId {
        self.start_sorting(library, movie, move |core| merge(core, movie, &others))
    }

    /// A job, because scans and renames must not run meanwhile.
    fn start_sorting(
        &self,
        library: LibraryId,
        movie: MovieId,
        work: impl FnOnce(&Core) -> mm_store::Result<Result<(), ErrorCode>> + Send + 'static,
    ) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Change, Some(library), move |job: &JobContext| {
            let core = core.for_job(job);
            job.set_progress(0, Some(1), String::new);
            let label = label_of(&core.store, ItemRef::Movie(movie));
            let changes = core.change_items();
            let result = work(&core);
            drop(changes);
            if let Err(code) = result? {
                job.report(problem(ItemRef::Movie(movie), &label, code));
                return Ok::<_, Stop>(());
            }
            job.items_changed(library);
            job.advance(|| label);
            Ok(())
        })
    }
}

type Outcome = mm_store::Result<Result<(), ErrorCode>>;

fn name_versions(core: &Core, id: MovieId, names: &[(MediaFileId, String)]) -> Outcome {
    let Some(mut movie) = core.store.movie(id)? else { return Ok(Err(ErrorCode::NotFound)) };
    let mut wanted = Vec::new();
    for (video, name) in names {
        let Some(paths) = version_of(&movie.files, *video) else { return Ok(Err(ErrorCode::NotFound)) };
        wanted.push((paths, name.trim()));
    }
    // Two versions can swap their names.
    let others = videos(&movie.files).filter(|file| !wanted.iter().any(|(paths, _)| paths.contains(&file.path)));
    let mut taken: HashSet<String> = others.filter_map(|file| file.version.as_deref()).map(str::to_lowercase).collect();
    wanted.sort_by_key(|(_, name)| name.is_empty());
    for (paths, name) in wanted {
        let known = Some(name.to_owned()).filter(|name| !name.is_empty());
        name_version(&mut movie.files, &paths, known, &mut taken);
    }
    label_versions(&mut movie.files);
    core.store.sort_movies(&movie, None, &[])?;
    Ok(Ok(()))
}

fn split(core: &Core, library: LibraryId, id: MovieId, video: MediaFileId) -> Outcome {
    let store = &core.store;
    let Some(mut movie) = store.movie(id)? else { return Ok(Err(ErrorCode::NotFound)) };
    let Some(paths) = version_of(&movie.files, video) else { return Ok(Err(ErrorCode::NotFound)) };
    let scope = Scope::load(store, library)?;
    let root = scope.library.roots.iter().find(|root| root.id == movie.root_id);
    let Some(root) = root else { return Ok(Err(ErrorCode::NotFound)) };

    let (mut own, mut rest) = take_files(std::mem::take(&mut movie.files), &paths);
    if videos(&rest).next().is_none() {
        // It is the only version.
        return Ok(Err(ErrorCode::NotFound));
    }
    let Some((folder, layout)) = place_of(&own) else { return Ok(Err(ErrorCode::NotFound)) };
    label_versions(&mut own);
    label_versions(&mut rest);

    // Read like a scan does, with the name of the folder when nothing else is in it.
    let is_alone = !folder.as_os_str().is_empty() && !videos(&rest).any(|video| video.path.starts_with(&folder));
    let name_of = |path: &Path| path.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    let folder_name = name_of(&folder);
    let first = videos(&own).next().map_or_default(|video| name_of(&video.path));
    let bad_words = &scope.settings.scan.bad_words;
    let mut parsed = match layout {
        MovieLayout::OwnFolder | MovieLayout::SharedFolder => {
            parse_movie(is_alone.then_some(folder_name.as_str()), &first, bad_words)
        }
        _ => parse_movie(None, &folder_name, bad_words),
    };
    if parsed.title.is_empty() {
        parsed.title.clone_from(&movie.metadata.title);
    }
    let mut new = read_new(library, root, (&folder, layout), &parsed, own, now());
    new.added = movie.added;
    let seen = movie.user.clone();
    merge_user(&mut new.user, UserState { rating: None, note: None, ..seen });
    if new.metadata.set.is_some() {
        Sets::load(store)?.link(store, &mut new)?;
    }

    movie.files = rest;
    settle(&mut movie);
    let mut both = [new, movie];
    set_layouts(store, &mut both, &[])?;
    store.sort_movies(&both[0], Some(&both[1]), &[])?;
    Ok(Ok(()))
}

fn merge(core: &Core, id: MovieId, others: &[MovieId]) -> Outcome {
    let store = &core.store;
    let Some(mut movie) = store.movie(id)? else { return Ok(Err(ErrorCode::NotFound)) };
    let mut taken = HashSet::new();
    let mut name = |movie: &mut Movie| {
        let edition = movie.edition.clone().filter(|_| version_paths(&movie.files).len() == 1);
        name_all(&mut movie.files, edition.as_ref(), &mut taken);
    };
    name(&mut movie);
    let mut merged = Vec::new();
    for other in others.iter().filter(|other| **other != id) {
        let Some(mut other) = store.movie(*other)? else { continue };
        if (other.library_id, other.root_id) != (movie.library_id, movie.root_id) {
            return Ok(Err(ErrorCode::OtherFolder));
        }
        name(&mut other);
        movie.files.append(&mut other.files);
        merge_user(&mut movie.user, other.user);
        movie.added = movie.added.min(other.added);
        merged.push(ItemRef::Movie(other.id));
    }
    if merged.is_empty() {
        return Ok(Err(ErrorCode::NotFound));
    }
    let mut movie = [movie];
    set_layouts(store, &mut movie, &merged)?;
    store.sort_movies(&movie[0], None, &merged)?;
    Ok(Ok(()))
}

/// The version of a video as the paths of its parts.
pub(crate) fn version_of(files: &[MediaFile], video: MediaFileId) -> Option<HashSet<PathBuf>> {
    let path = &files.iter().find(|file| file.id == video && file.role == FileRole::Video)?.path;
    version_paths(files).into_iter().find(|paths| paths.contains(path))
}

fn version_paths(files: &[MediaFile]) -> Vec<HashSet<PathBuf>> {
    let videos: Vec<_> = videos(files).collect();
    let paths = |parts: Vec<&MediaFile>| parts.into_iter().map(|part| part.path.clone()).collect();
    versions(&videos).into_iter().map(paths).collect()
}

fn unique(label: &str, taken: &HashSet<String>) -> String {
    let numbered = (2..).map(|number| format!("{label} {number}").trim_start().to_owned());
    let mut names = std::iter::once(label.to_owned()).filter(|label| !label.is_empty()).chain(numbered);
    names.find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default()
}

/// Gives every version of several a name of its own; a single one needs none.
pub(crate) fn label_versions(files: &mut [MediaFile]) {
    let versions = version_paths(files);
    if versions.len() > 1 {
        name_all(files, None, &mut HashSet::new());
        return;
    }
    let is_whole = versions.first().is_some_and(|paths| paths.len() == 1);
    for file in files.iter_mut().filter(|file| file.role == FileRole::Video && !file.missing) {
        file.version = None;
        if is_whole {
            file.part = None;
        }
    }
}

/// `edition` is for a version without a name.
fn name_all(files: &mut [MediaFile], edition: Option<&Edition>, taken: &mut HashSet<String>) {
    for paths in version_paths(files) {
        let known = files.iter().find(|file| paths.contains(&file.path)).and_then(|file| file.version.clone());
        name_version(files, &paths, known.or_else(|| Some(edition?.as_str().to_owned())), taken);
    }
}

/// Names must differ, or parts of two versions would look like those of one.
fn name_version(files: &mut [MediaFile], paths: &HashSet<PathBuf>, name: Option<String>, taken: &mut HashSet<String>) {
    let first = files.iter().find(|file| paths.contains(&file.path));
    let label = if let Some(label) = name.or_else(|| suggested(first?)) {
        unique(&label, taken)
    } else {
        let mut numbered = (1..).map(|number| format!("Version {number}"));
        numbered.find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default()
    };
    taken.insert(label.to_lowercase());
    for file in files.iter_mut().filter(|file| paths.contains(&file.path)) {
        file.version = Some(label.clone());
        if paths.len() == 1 {
            file.part = None;
        }
    }
}

/// What the name of the file says, or the resolution of the video, or what the name has behind title and year.
fn suggested(video: &MediaFile) -> Option<String> {
    let name = video.path.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    let resolution = || {
        let video = video.info.as_ref()?.video.as_ref()?;
        Some(resolution_name(video.resolution()).to_owned())
    };
    let parsed = parse_movie(None, &name, &[]);
    let name = stem(&name);
    let whole = video.part.and_then(|_| before_marker(name)).unwrap_or(name);
    version_label(&parsed).or_else(resolution).or_else(|| behind_title(whole, &parsed))
}

fn behind_title(name: &str, parsed: &ParsedName) -> Option<String> {
    let words = |text: &str| -> Vec<String> {
        let words = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
        words.map(str::to_owned).collect()
    };
    let same = |a: &String, b: &String| a.to_lowercase() == b.to_lowercase();
    let (name, title) = (words(name), words(&parsed.title));
    if name.len() < title.len() || !name.iter().zip(&title).all(|(a, b)| same(a, b)) {
        return None;
    }
    let year = parsed.year.map(|year| year.to_string());
    let rest: Vec<String> = name.into_iter().skip(title.len()).filter(|word| Some(word) != year.as_ref()).collect();
    Some(rest.join(" ")).filter(|rest| !rest.is_empty())
}

/// A movie that got a folder of its own, or shares one now, uses other names for its files. `movies` are about to be
/// stored, and `gone` to be removed.
pub(crate) fn set_layouts(store: &Store, movies: &mut [Movie], gone: &[ItemRef]) -> mm_store::Result<()> {
    let known = store.known_files(movies[0].library_id)?;
    let ours: Vec<ItemRef> = movies.iter().map(|movie| ItemRef::Movie(movie.id)).chain(gone.iter().copied()).collect();
    let layouts: Vec<_> = movies
        .iter()
        .map(|movie| {
            let is_here = |path: &Path| path.parent() == Some(&movie.folder);
            let has_others = known.iter().any(|file| {
                !file.missing
                    && file.root_id == movie.root_id
                    && is_here(&file.path)
                    && file.owners.iter().any(|owner| !ours.contains(owner))
            }) || movies.iter().any(|other| {
                other.id != movie.id && other.files.iter().any(|file| !file.missing && is_here(&file.path))
            });
            if has_others || movie.folder.as_os_str().is_empty() {
                MovieLayout::SharedFolder
            } else {
                MovieLayout::OwnFolder
            }
        })
        .collect();
    for (movie, layout) in movies.iter_mut().zip(layouts) {
        if matches!(movie.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder) {
            movie.layout = layout;
        }
    }
    Ok(())
}

/// The files of the version with these videos, and the others. A folder of its own goes along as a whole.
fn take_files(files: Vec<MediaFile>, version: &HashSet<PathBuf>) -> (Vec<MediaFile>, Vec<MediaFile>) {
    let is_own_video = |file: &MediaFile| version.contains(&file.path);
    let mut bases = Bases::default();
    for video in videos(&files) {
        add_bases(&mut bases, &video.path, video.part.is_some(), usize::from(is_own_video(video)));
    }
    let folders: HashSet<PathBuf> = files.iter().filter(|file| is_own_video(file)).filter_map(home_of).collect();
    let is_shared = |folder: &PathBuf| {
        folder.as_os_str().is_empty()
            || videos(&files).any(|video| !is_own_video(video) && video.path.starts_with(folder))
    };
    let folders: Vec<PathBuf> = folders.into_iter().filter(|folder| !is_shared(folder)).collect();
    let is_own = |file: &MediaFile| {
        let is_named = || bases.find(file.path.file_name()?.to_str()?).map(|slot| slot == 1);
        is_own_video(file)
            || file.role != FileRole::Video
                && (folders.iter().any(|folder| file.path.starts_with(folder)) || is_named().unwrap_or_default())
    };
    let own: HashSet<PathBuf> = files.iter().filter(|file| is_own(file)).map(|file| file.path.clone()).collect();
    files.into_iter().partition(|file| own.contains(&file.path))
}

fn home_of(file: &MediaFile) -> Option<PathBuf> {
    disc_of(&file.path).map(|(folder, _)| folder).or_else(|| file.path.parent().map(Path::to_owned))
}

fn disc_of(path: &Path) -> Option<(PathBuf, MovieLayout)> {
    path.ancestors().find_map(|folder| {
        let name = folder.file_name()?.to_str()?.to_ascii_uppercase();
        let layout = match name.as_str() {
            "VIDEO_TS" => MovieLayout::DvdFolder,
            "BDMV" => MovieLayout::BlurayFolder,
            "HVDVD_TS" => MovieLayout::HdDvdFolder,
            _ => return None,
        };
        Some((folder.parent()?.to_owned(), layout))
    })
}

fn place_of(files: &[MediaFile]) -> Option<(PathBuf, MovieLayout)> {
    let first = videos(files).next()?;
    disc_of(&first.path).or_else(|| Some((folder_of(videos(files))?, MovieLayout::OwnFolder)))
}

/// A movie whose last video in its folder is gone lies where the others are.
pub(crate) fn settle(movie: &mut Movie) {
    let mut home = videos(&movie.files).filter(|video| movie.is_home(&video.path));
    let is_disc = !matches!(movie.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder);
    let is_right = if is_disc { home.any(|video| disc_of(&video.path).is_some()) } else { home.next().is_some() };
    if !is_right && let Some(place) = place_of(&movie.files) {
        (movie.folder, movie.layout) = place;
    }
}
