//! Moves one version of a movie or an episode to the trash. The title stays, and so does every other video.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, KnownFile, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId, RootId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::library::LibraryKind;
use mm_files::LibraryRoot;
use mm_naming::names::versions;
use mm_naming::{path_key, piece_of};
use mm_parser::{classify, find_stacks, is_subtitle_tags};
use mm_scan::{Bases, Marker, before_marker, marker_kind, modified_of, part_word, stem};

use crate::app::Core;
use crate::error::io_code;
use crate::items::{Picked, Scope, Target, others_in, problem, videos};
use crate::jobs::Stop;
use crate::preview::Outcome;
use crate::rename::is_more_video;
use crate::scan::add_bases;
use crate::series::{Series, episode_label};
use crate::versions::{label_versions, set_layouts, settle, version_of};
use crate::{App, Files, ItemWork};

/// Groups of names in [`Names`].
const GOES: usize = 0;
const STAYS: usize = 1;

/// Files that count as a video but only say where a film is: a link, a disc on the shelf, a list.
const NOTES: [&str; 3] = ["strm", "disc", "asx"];
/// More than any system follows.
const MOST_LINKS: usize = 40;

type Checked<T> = Result<T, ErrorCode>;

impl App {
    /// Moves the version of a movie or episode that `video` belongs to, with all its parts and the files named exactly
    /// after it, to the trash. Nothing happens when any of the titles in it has no other whole video, or when a file is
    /// not as the library knows it.
    pub fn start_version_trash(&self, library: LibraryId, item: ItemRef, video: MediaFileId, files: Files) -> JobId {
        self.start_work(JobKind::Trash, library, vec![item], ItemWork::TrashVersion(video), files)
    }
}

pub(crate) fn version_trasher(
    core: &Core,
    library: LibraryId,
    video: MediaFileId,
) -> Result<impl Fn(&Core, &Target) -> Outcome + use<>, Stop> {
    let scope = Scope::load(&core.store, library)?;
    Ok(move |core: &Core, target: &Target| {
        let result = match target {
            Target::Movie(id) => {
                let Some(mut movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == library) else {
                    return Ok(None);
                };
                core.note_title(&movie.metadata.title);
                let known = Known::read(core)?;
                let (gone, result) = trash(
                    core,
                    &scope,
                    movie.root_id,
                    LibraryKind::Movies,
                    &[&movie.files],
                    &HashSet::new(),
                    &known,
                    video,
                );
                if !gone.is_empty() {
                    let folder = movie.folder.clone();
                    forget(&mut movie.files, &gone);
                    settle(&mut movie);
                    if movie.folder != folder {
                        set_layouts(&core.store, std::slice::from_mut(&mut movie), &[])?;
                    }
                    core.store.save_movies(std::slice::from_ref(&movie))?;
                }
                result.map_err(|code| problem(target.item(), &movie.metadata.title, code))
            }
            Target::Show(id, picked) => {
                let Some(series) = Series::load(&core.store, *id)?.filter(|series| series.show.library_id == library)
                else {
                    return Ok(None);
                };
                trash_of_episode(core, &scope, series, picked, video)?
            }
            Target::Set(_) | Target::Album(_) | Target::Artist(_) => return Ok(None),
        };
        Ok(Some((library, result.err().into_iter().collect())))
    })
}

/// The video can be that of several episodes: each of them must keep another one.
fn trash_of_episode(
    core: &Core,
    scope: &Scope,
    mut series: Series,
    picked: &Picked,
    video: MediaFileId,
) -> mm_store::Result<Result<(), mm_domain::jobs::ItemError>> {
    let show = ItemRef::Show(series.show.id);
    let first = series
        .episodes
        .iter()
        .find(|episode| picked.episodes.contains(&episode.id) && videos(&episode.files).any(|file| file.id == video));
    let Some(first) = first else {
        return Ok(Err(problem(show, &series.show.metadata.title, ErrorCode::NotFound)));
    };
    let label = episode_label(&series, first);
    core.note_title(&label);
    let version = version_of(&first.files, video).unwrap_or_default();
    let (mut owners, others): (Vec<_>, Vec<_>) = std::mem::take(&mut series.episodes)
        .into_iter()
        .partition(|episode| episode.files.iter().any(|file| version.contains(&file.path)));
    let of_others = others.iter().flat_map(|episode| &episode.files).map(|file| file.path.as_path()).collect();
    let files: Vec<&[MediaFile]> = owners.iter().map(|episode| episode.files.as_slice()).collect();
    let known = Known::read(core)?;
    let (gone, result) = trash(core, scope, series.show.root_id, LibraryKind::Tv, &files, &of_others, &known, video);
    if !gone.is_empty() {
        for episode in &mut owners {
            forget(&mut episode.files, &gone);
        }
        core.store.save_episodes(&owners)?;
    }
    Ok(result.map_err(|code| problem(show, &label, code)))
}

/// A single version needs no name, as after a scan. Parts keep theirs: their files say it.
fn forget(files: &mut Vec<MediaFile>, gone: &HashSet<PathBuf>) {
    files.retain(|file| !gone.contains(&file.path));
    if videos(files).count() == 1 {
        label_versions(files);
    }
}

/// Gives the paths that are gone, also when it ended early. `owners`: the files of each title in the video.
#[expect(clippy::too_many_arguments, reason = "what a movie and an episode have in common")]
fn trash(
    core: &Core,
    scope: &Scope,
    root_id: RootId,
    kind: LibraryKind,
    owners: &[&[MediaFile]],
    of_others: &HashSet<&Path>,
    known: &Known,
    video: MediaFileId,
) -> (HashSet<PathBuf>, Checked<()>) {
    let mut gone = HashSet::new();
    let result = (|| {
        let root = scope.open_root(root_id).map_err(|error| error.code())?;
        let plan = Plan::new(&root, root_id, kind, owners, of_others, video)?;
        if known.can_lead_to(&plan) {
            return Err(ErrorCode::LinkedTo);
        }
        for file in &plan.files {
            // Time has passed since the preview, and since the file before.
            if file.role == FileRole::Video && !plan.leaves_a_video(owners) {
                return Err(ErrorCode::LastVideo);
            }
            check_known(&root, file)?;
            core.move_to_trash(&root, &file.path).map_err(|error| error.code())?;
            gone.insert(file.path.clone());
        }
        Ok(())
    })();
    if let Err(code) = result {
        tracing::warn!(?code, gone = gone.len(), "the version did not go to the trash as a whole");
    }
    (gone, result)
}

struct Plan<'a> {
    root: &'a LibraryRoot,
    /// That of the title. A library can have both.
    kind: LibraryKind,
    version: HashSet<PathBuf>,
    /// Where its videos really are: entries in two folders can be the same file.
    places: HashSet<String>,
    /// The videos first: when they cannot go, nothing else does.
    files: Vec<&'a MediaFile>,
}

impl<'a> Plan<'a> {
    fn new(
        root: &'a LibraryRoot,
        root_id: RootId,
        kind: LibraryKind,
        owners: &[&'a [MediaFile]],
        of_others: &HashSet<&Path>,
        video: MediaFileId,
    ) -> Checked<Self> {
        let [first, ..] = owners else { return Err(ErrorCode::NotFound) };
        let version = version_of(first, video).ok_or(ErrorCode::NotFound)?;
        if version.iter().any(|path| piece_of(path).is_some()) {
            return Err(ErrorCode::IsDisc);
        }
        let mut files: Vec<&MediaFile> = videos(first).filter(|file| version.contains(&file.path)).collect();
        files.sort_by_key(|file| file.part);
        if files.iter().any(|file| file.root_id != root_id) {
            return Err(ErrorCode::NotFound);
        }
        let places = files.iter().filter_map(|file| place_of(root, &file.path)).collect();
        let mut plan = Self { root, kind, version, places, files };
        if !plan.leaves_a_video(owners) {
            return Err(ErrorCode::LastVideo);
        }
        let named = plan.files_named_after_it(owners)?;
        plan.files.extend(named.into_iter().filter(|file| !of_others.contains(file.path.as_path())));
        for file in &plan.files {
            check_known(root, file)?;
        }
        Ok(plan)
    }

    /// Whether every title has another version that is there as a whole, as the disk says.
    fn leaves_a_video(&self, owners: &[&[MediaFile]]) -> bool {
        owners.iter().all(|files| {
            let all: Vec<&MediaFile> = files.iter().filter(|file| file.role == FileRole::Video).collect();
            versions(&all).iter().any(|parts| {
                !self.is_half(parts, &all)
                    && parts.iter().zip(1_u8..).all(|(file, number)| {
                        !self.version.contains(&file.path)
                            && place_of(self.root, &file.path).is_some_and(|place| !self.places.contains(&place))
                            && !file.missing
                            && !is_note(&file.path)
                            && file.part.is_none_or(|part| part == number)
                            && is_whole(self.root, file)
                    })
            })
        })
    }

    /// Whether a name in this version says that something is missing. The numbers of parts in the library do not tell: a
    /// part that was alone when the user named it has none.
    fn is_half(&self, parts: &[&MediaFile], all: &[&MediaFile]) -> bool {
        let Some(first) = parts.first().map(|file| file.path.as_path()) else { return true };
        let is_sibling = |other: &&&MediaFile| {
            let names = [name_of(first), name_of(&other.path)];
            other.path.parent() == first.parent() && !find_stacks(&[&names[0], &names[1]]).is_empty()
        };
        if all.iter().filter(|file| file.missing).any(|file| is_sibling(&file)) {
            return true;
        }
        let markers = markers_of(first, self.kind);
        // "Part 1" can be the title. Then the version that goes has it as well.
        let is_title = |word: &String| {
            self.version
                .iter()
                .all(|path| markers_of(path, self.kind).iter().any(|(_, other)| other.as_ref() == Some(word)))
        };
        parts.len() == 1
            && markers.iter().any(|(marker, word)| *marker == Marker::Disc || !word.as_ref().is_some_and(is_title))
    }

    /// Subtitles and the like whose name is that of the video, with at most a language or the kind of image behind it.
    /// An NFO file or an image that is the only one of a title belongs to the title and stays.
    fn files_named_after_it(&self, owners: &[&'a [MediaFile]]) -> Checked<Vec<&'a MediaFile>> {
        let mut named: Vec<&MediaFile> = Vec::new();
        let folders: HashSet<&Path> = self.version.iter().filter_map(|path| path.parent()).collect();
        for folder in folders {
            let videos_here = Names::read(self, folder, owners)?;
            let known = owners[0].iter().filter(|file| !file.missing && file.path.parent() == Some(folder));
            named.extend(known.filter(|file| {
                let name = file.path.file_name().and_then(OsStr::to_str);
                name.is_some_and(|name| videos_here.is_named_after_it(name, &file.role)) && exists(self.root, file)
            }));
        }
        let places: HashSet<String> = named.iter().filter_map(|file| place_of(self.root, &file.path)).collect();
        named.retain(|file| {
            let is_for_title = matches!(file.role, FileRole::Nfo | FileRole::Artwork(_));
            let has_another = |files: &&[MediaFile]| {
                files.iter().any(|other| {
                    other.role == file.role
                        && place_of(self.root, &other.path).is_some_and(|place| !places.contains(&place))
                        && is_whole(self.root, other)
                })
            };
            !is_for_title || owners.iter().all(has_another)
        });
        named.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(named)
    }
}

/// The names of the videos in a folder: those that go and those that stay. When both have a name, it stays.
struct Names(Bases);

impl Names {
    fn read(plan: &Plan, folder: &Path, owners: &[&[MediaFile]]) -> Checked<Self> {
        let mut bases = Bases::default();
        for file in plan.files.iter().filter(|file| file.path.parent() == Some(folder)) {
            add_bases(&mut bases, &file.path, file.part.is_some(), GOES);
        }
        let going: HashSet<String> = plan.version.iter().map(|path| path_key(path)).collect();
        // The disk knows videos that no scan has found yet, and those of other titles.
        let place = plan.root.resolve(&folder.join("file")).map_err(|error| error.code())?;
        let entries = fs::read_dir(place.parent().unwrap_or(&place)).map_err(|error| io_code(&error))?;
        for entry in entries {
            let name = entry.map_err(|error| io_code(&error))?.file_name();
            let path = folder.join(&name);
            let is_video = name.to_str().is_some_and(|name| is_video(name, plan.kind));
            if is_video && !going.contains(&path_key(&path)) {
                add_bases(&mut bases, &path, true, STAYS);
            }
        }
        let known = owners.iter().flat_map(|files| files.iter());
        for file in known.filter(|file| file.role == FileRole::Video && !plan.version.contains(&file.path)) {
            if file.path.parent() == Some(folder) {
                add_bases(&mut bases, &file.path, true, STAYS);
            }
        }
        Ok(Self(bases))
    }

    fn is_named_after_it(&self, name: &str, role: &FileRole) -> bool {
        let base = stem(name);
        let allowed: fn(&str) -> bool = match role {
            FileRole::Other if is_more_video(name) => return false,
            FileRole::Subtitle(_) | FileRole::Audio | FileRole::Other => {
                |rest| rest.starts_with(['.', '-', '_', ' ', '(', '[']) && is_subtitle_tags(rest)
            }
            FileRole::Artwork(_) => |rest| rest.starts_with('-') && !rest[1..].contains(['.', '-', '_', ' ']),
            FileRole::Nfo => |_| false,
            _ => return false,
        };
        // The longest name of a video that this starts with, and what follows it.
        let ends: Vec<usize> = base.char_indices().map(|(at, _)| at).skip(1).chain([base.len()]).collect();
        let as_file = |end: usize| format!("{}.x", &base[..end]);
        let end = ends.into_iter().rev().find(|end| self.0.is_exact(&as_file(*end)));
        end.is_some_and(|end| self.0.find(&as_file(end)) == Some(GOES) && (end == base.len() || allowed(&base[end..])))
    }
}

/// The files of all libraries, each with the folder of its library.
struct Known(Vec<(PathBuf, KnownFile)>);

impl Known {
    fn read(core: &Core) -> mm_store::Result<Self> {
        let mut known = Vec::new();
        for library in core.store.libraries()? {
            for file in core.store.known_files(library.id)? {
                let root = library.roots.iter().find(|root| root.id == file.root_id);
                known.extend(root.map(|root| (root.path.clone(), file)));
            }
        }
        Ok(Self(known))
    }

    /// Whether another entry is a link to a file that goes, or cannot be checked.
    ///
    /// shortcut: a scan stores size and time of what a link leads to, and only entries with those of a file that goes
    /// are looked at. A link whose target changed since the scan of its own library is not found. Looking at every
    /// file would take too long on a network drive.
    fn can_lead_to(&self, plan: &Plan) -> bool {
        let places: HashSet<String> = plan.files.iter().filter_map(|file| place_of(plan.root, &file.path)).collect();
        let mut similar = self.0.iter().filter(|(_, other)| {
            let is_similar = |file: &&MediaFile| (file.size, file.modified) == (other.size, other.modified);
            let is_itself = |file: &&MediaFile| (file.root_id, &file.path) == (other.root_id, &other.path);
            plan.files.iter().any(is_similar) && !plan.files.iter().any(is_itself)
        });
        similar.any(|(root, other)| {
            leads_to(root, &other.path, &places).unwrap_or_else(|error| {
                tracing::warn!(%error, path = %root.join(&other.path).display(), "cannot tell where it leads");
                true
            })
        })
    }
}

/// Follows the links behind an entry of a library one by one: each of them can be what goes.
pub(crate) fn leads_to(root: &Path, entry: &Path, places: &HashSet<String>) -> io::Result<bool> {
    root.symlink_metadata()?;
    let mut path = root.join(entry);
    if let Err(error) = path.symlink_metadata() {
        // It is gone, unless a folder above it is a link that leads nowhere.
        let above = path.ancestors().find_map(|folder| folder.symlink_metadata().ok());
        let is_gone = error.kind() == ErrorKind::NotFound && above.is_some_and(|folder| folder.is_dir());
        return if is_gone { Ok(false) } else { Err(error) };
    }
    for _ in 0..MOST_LINKS {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(ErrorKind::InvalidInput.into());
        };
        let folder = folder.canonicalize()?;
        let place = folder.join(name);
        if places.contains(&path_key(&place)) {
            return Ok(true);
        }
        if !place.symlink_metadata()?.is_symlink() {
            return Ok(false);
        }
        path = folder.join(place.read_link()?);
    }
    Err(io::Error::other("too many links"))
}

/// The real place of an entry, to compare. The entry itself can be a link, which is not followed.
fn place_of(root: &LibraryRoot, path: &Path) -> Option<String> {
    root.resolve(path).ok().map(|path| path_key(&path))
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_default(|name| name.to_string_lossy().into_owned())
}

/// What the names of a video and its folder say about parts. The discs of a series hold whole episodes.
pub(crate) fn markers_of(path: &Path, kind: LibraryKind) -> Vec<(Marker, Option<String>)> {
    let name = name_of(path);
    let is_episode = kind == LibraryKind::Tv;
    let folder = path.parent().map(name_of).filter(|_| !is_episode);
    let names = [Some(stem(&name).to_owned()), folder].into_iter().flatten();
    // `CD1` alone is a marker, too. DVD5 and DVD9 are disc sizes.
    let names = names.map(|name| format!(" {name}")).filter(|name| match before_marker(name) {
        Some(before) => !["dvd5", "dvd9"].iter().any(|size| name[before.len()..].to_lowercase().contains(size)),
        None => !is_episode && part_word(name).is_some(),
    });
    names.map(|name| (marker_kind(&name), part_word(&name))).collect()
}

pub(crate) fn is_note(path: &Path) -> bool {
    path.extension().is_some_and(|extension| NOTES.iter().any(|note| extension.eq_ignore_ascii_case(note)))
}

fn is_video(name: &str, kind: LibraryKind) -> bool {
    let extension = name.rsplit('.').next().unwrap_or_default();
    classify(&format!("x.{extension}"), kind) == FileRole::Video || is_more_video(name)
}

fn exists(root: &LibraryRoot, file: &MediaFile) -> bool {
    root.resolve(&file.path).is_ok_and(|path| path.symlink_metadata().is_ok())
}

/// Whether the file is there as the library knows it. A link does not count, because it can lead to what goes, and
/// neither does an empty file.
fn is_whole(root: &LibraryRoot, file: &MediaFile) -> bool {
    let Ok(Ok(found)) = root.resolve(&file.path).map(|path| path.symlink_metadata()) else { return false };
    if found.is_dir() {
        return has_disc(root, file);
    }
    // One of many files of a disc says nothing about the others.
    found.is_file() && piece_of(&file.path).is_none() && file.size > 0 && check_known(root, file).is_ok()
}

/// The size in the library is the sum of the files, without NFO and images.
fn has_disc(root: &LibraryRoot, disc: &MediaFile) -> bool {
    let Ok(files) = others_in(root, &disc.path, &[]) else { return false };
    let size = |path: &PathBuf| root.resolve(path).ok()?.metadata().ok().map(|found| found.len());
    disc.size > 0 && files.iter().filter_map(size).sum::<u64>() >= disc.size
}

/// Nothing that the user did not see goes: size and time are those that the library shows.
fn check_known(root: &LibraryRoot, file: &MediaFile) -> Checked<()> {
    let path = root.resolve(&file.path).map_err(|error| error.code())?;
    let found = path.metadata().map_err(|error| io_code(&error))?;
    let is_same = found.is_file() && (found.len(), modified_of(&found)) == (file.size, file.modified);
    if is_same { Ok(()) } else { Err(ErrorCode::Changed) }
}
