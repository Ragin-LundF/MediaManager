//! Writes what the library shows into the tags of MP3 files, and brings the old ones back.
//!
//! The only place in the app that changes audio files: when the setting allows it, for files whose changes the user has
//! seen. `mm_files` makes one file safe. This records in `journal` what is about to happen before it does, so that `recover` can
//! give a song its name back when a crash or a lost drive came between.

mod journal;
mod recover;
mod reread;
mod run;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{AlbumId, JobId, LibraryId, MediaFileId, RootId, Timestamp, TrackId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::music::{Album, TagProblem, Track, TrackTags, artist_key};
use mm_files::{LibraryRoot, Mp3Tags, Refusal, TagPreview, TagWriteError};
use mm_scan::music::{AlbumFacts, album_facts, title_of};

use crate::app::Core;
use crate::{App, Error, Reply, Result};
use journal::Run;
pub use journal::TagRunId;
pub(crate) use recover::{recover, start_at_open, start_scans};

/// What [`App::start_tag_write`] would do.
#[derive(Debug, Clone)]
pub struct TagWrites {
    pub library: LibraryId,
    pub album: AlbumId,
    title: String,
    artist: String,
    /// Those with changes, in the order of the tracks.
    pub files: Vec<TagWrite>,
    /// They stay as they are.
    pub refused: Vec<(PathBuf, WhyNot)>,
    /// So many have all values already.
    pub unchanged: usize,
}

#[derive(Debug, Clone)]
pub struct TagWrite {
    file: MediaFileId,
    root: RootId,
    /// Relative to the root.
    pub path: PathBuf,
    /// As the library knows them.
    tags: TrackTags,
    pub preview: TagPreview,
}

/// Why the tags of a file stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNot {
    /// The app writes only into MP3 files.
    NoMp3,
    Refused(Refusal),
    File(ErrorCode),
}

/// Saved old tags that were not removed, in runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeptBackups {
    /// A file is still in work.
    pub needed: usize,
    /// Nobody can tell which files they are of, or whether one is in work.
    pub unreadable: usize,
}

/// Tags that were written in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRun {
    pub id: TagRunId,
    pub library: LibraryId,
    pub album: AlbumId,
    /// Of the album, when they were written.
    pub title: String,
    pub artist: String,
    pub time: Timestamp,
    pub files: usize,
    /// Of these files, those that have their old tags again.
    pub restored: usize,
    /// Those that a crash or a lost drive may have left without their name.
    pub unfinished: usize,
}

impl TagWrites {
    /// Invented ones, for the demo mode.
    #[must_use]
    pub fn sample(library: LibraryId, album: AlbumId, files: Vec<(PathBuf, TagPreview)>) -> Self {
        let file = |(path, preview)| TagWrite {
            file: MediaFileId(0),
            root: RootId(0),
            path,
            tags: TrackTags::default(),
            preview,
        };
        Self {
            library,
            album,
            title: String::new(),
            artist: String::new(),
            files: files.into_iter().map(file).collect(),
            refused: Vec::new(),
            unchanged: 0,
        }
    }
}

impl App {
    /// What would change if the tags of an album, or of some of its tracks, got the values that the library shows. Reads the
    /// files as a whole. `None` when it was cancelled.
    pub fn preview_tags(
        &self,
        album: AlbumId,
        tracks: Option<Vec<TrackId>>,
        cancel: Arc<AtomicBool>,
    ) -> Reply<Option<TagWrites>> {
        self.run(move |core| preview(core, album, tracks.as_deref(), &cancel))
    }

    /// Writes the tags. A file that is not exactly as it was shown stays. The album is read again afterwards.
    pub fn start_tag_write(&self, writes: TagWrites) -> JobId {
        let core = Arc::clone(&self.core);
        let library = Some(writes.library);
        self.core.jobs.start(JobKind::WriteTags, library, move |job| run::write(&core.for_job(job), &writes, job))
    }

    /// Puts the old tags back into all files that nobody has changed since. Works without the setting.
    pub fn start_tag_restore(&self, run: TagRunId) -> JobId {
        let core = Arc::clone(&self.core);
        // Its album may be in another library by now.
        self.core.jobs.start(JobKind::RestoreTags, None, move |job| run::restore(&core.for_job(job), run, job))
    }

    /// What was written into the files of an album, or into all, newest first.
    pub fn tag_runs(&self, album: Option<AlbumId>) -> Reply<Vec<TagRun>> {
        self.run(move |core| {
            let mut runs = journal::all(&core.folder);
            if let Some(album) = album {
                let mut paths = Vec::new();
                for track in core.store.tracks(album)? {
                    for file in &track.files {
                        paths.extend(core.store.file_path(file.id)?);
                    }
                }
                // Ids change when a backup of the library is restored.
                let is_here =
                    |run: &Run| run.entries.iter().any(|entry| paths.contains(&entry.root_path.join(&entry.path)));
                runs.retain(|run| run.album == album || is_here(run));
            }
            Ok(runs.iter().map(TagRun::from).collect())
        })
    }

    /// How much space the saved old tags take.
    pub fn tag_backup_size(&self) -> Reply<u64> {
        self.run(|core| Ok(journal::size(&core.folder)))
    }

    /// Deletes all saved old tags for good, but not those of files that are still in work.
    pub fn remove_tag_backups(&self) -> Reply<KeptBackups> {
        self.run(|core| {
            if core.offline.is_some() {
                return Err(Error::ReadOnly);
            }
            let _changes = core.change_items();
            let is_busy = core.jobs.has(JobKind::WriteTags) || core.jobs.has(JobKind::RestoreTags);
            let mut kept = KeptBackups::default();
            for id in journal::ids(&core.folder) {
                match Run::load(&core.folder, id) {
                    _ if is_busy => kept.needed += 1,
                    Ok(run) if run.has_open() => kept.needed += 1,
                    Err(_) if !journal::is_bare(&core.folder, id) => kept.unreadable += 1,
                    _ => journal::remove(&core.folder, id).map_err(Error::DataFolder)?,
                }
            }
            Ok(kept)
        })
    }
}

impl From<&Run> for TagRun {
    fn from(run: &Run) -> Self {
        let count = |is_meant: fn(&journal::Entry) -> bool| run.entries.iter().filter(|entry| is_meant(entry)).count();
        Self {
            id: run.id,
            library: run.library,
            album: run.album,
            title: run.title.clone(),
            artist: run.artist.clone(),
            time: run.time,
            files: run.entries.len(),
            restored: count(|entry| entry.is_restored),
            unfinished: count(|entry| entry.state != journal::State::Done),
        }
    }
}

fn preview(core: &Core, album: AlbumId, tracks: Option<&[TrackId]>, cancel: &AtomicBool) -> Result<Option<TagWrites>> {
    if core.offline.is_some() {
        return Err(Error::ReadOnly);
    }
    if !core.settings()?.write_mp3_tags {
        return Err(Error::File(ErrorCode::TagsNotAllowed));
    }
    let album = core.store.album(album)?.ok_or(Error::NotFound)?;
    let artist = core.store.artist(album.artist_id)?.map_or_default(|artist| artist.metadata.name);
    let library = music_libraries(core)?.into_iter().find(|library| library.id == album.library_id);
    let library = library.ok_or(Error::NotFound)?;
    let mut writes = TagWrites {
        library: library.id,
        album: album.id,
        title: album.metadata.title.clone(),
        artist: artist.clone(),
        files: Vec::new(),
        refused: Vec::new(),
        unchanged: 0,
    };
    let all = core.store.tracks(album.id)?;
    let before = tracks_before(core, &album, &all);
    let facts = album_facts(&album.folder, &before);
    let gaps = Gaps::of(&album, &before);
    let album_artists: HashSet<_> =
        all.iter().filter_map(|track| track.tags.album_artist.as_deref()).map(artist_key).collect();
    let is_one_artist = album_artists.len() < 2;
    for track in all {
        if tracks.is_some_and(|tracks| !tracks.contains(&track.id)) {
            continue;
        }
        if cancel.load(Ordering::Relaxed) || core.jobs.is_closed() {
            return Ok(None);
        }
        let wanted = wanted(&album, &facts, gaps, &artist, is_one_artist, &track);
        for file in track.files.iter().filter(|file| file.role == FileRole::Audio) {
            match look(core, &library, file, &wanted)? {
                Ok(preview) if !preview.changes.is_empty() => {
                    let (root, path) = (file.root_id, file.path.clone());
                    writes.files.push(TagWrite { file: file.id, root, path, tags: track.tags.clone(), preview });
                }
                Ok(preview) => match preview.left_out.first() {
                    Some(field) => {
                        let why = WhyNot::Refused(Refusal::Repeated(*field));
                        writes.refused.push((file.path.clone(), why));
                    }
                    None => writes.unchanged += 1,
                },
                Err(why) => writes.refused.push((file.path.clone(), why)),
            }
        }
    }
    Ok(Some(writes))
}

fn look(
    core: &Core,
    library: &Library,
    file: &MediaFile,
    wanted: &Mp3Tags,
) -> Result<std::result::Result<TagPreview, WhyNot>> {
    if !file.path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("mp3")) {
        return Ok(Err(WhyNot::NoMp3));
    }
    let root = open_root(core, library, file.root_id)?;
    Ok(root.map_err(WhyNot::File).and_then(|root| {
        root.preview_tags(&file.path, wanted).map_err(|error| match error {
            TagWriteError::Refused(refusal) => WhyNot::Refused(refusal),
            error => WhyNot::File(code(&error)),
        })
    }))
}

/// What the tags said without what the app has written into them: after a part of an album was written,
/// they would say the same as the library, and the rest would never get it.
// shortcut: forgotten when the user removes the saved tags; keep it in the database if that ever matters.
fn tracks_before(core: &Core, album: &Album, tracks: &[Track]) -> Vec<Track> {
    let runs = journal::all(&core.folder);
    let mut tracks = tracks.to_vec();
    for track in &mut tracks {
        let is_it = |entry: &&journal::Entry| {
            !entry.is_restored && track.files.iter().any(|file| file.role == FileRole::Audio && file.id == entry.file)
        };
        let Some(entry) = runs.iter().rev().flat_map(|run| &run.entries).find(is_it) else { continue };
        let (now, shown) = (&mut track.tags, &album.metadata);
        if now.album.as_ref() == Some(&shown.title) {
            now.album.clone_from(&entry.before.album);
        }
        if now.year == shown.year {
            now.year = entry.before.year;
        }
        if now.genres == shown.genres {
            now.genres.clone_from(&entry.before.genres);
        }
    }
    tracks
}

/// Whether a track without a year or genres gets those of the album: only if no other track says something else.
#[derive(Clone, Copy)]
struct Gaps {
    year: bool,
    genres: bool,
}

impl Gaps {
    fn of(album: &Album, tracks: &[Track]) -> Self {
        let (shown, mut tags) = (&album.metadata, tracks.iter().map(|track| &track.tags));
        Self {
            year: tags.clone().all(|tags| tags.year.is_none() || tags.year == shown.year),
            genres: tags.all(|tags| tags.genres.is_empty() || is_same_set(&tags.genres, &shown.genres)),
        }
    }
}

fn is_same_set(one: &[String], other: &[String]) -> bool {
    one.len() == other.len() && one.iter().all(|entry| other.contains(entry))
}

/// What the library shows and the tags do not say. What they say already is left out: a file can hold several artists, of
/// which the app shows one. What the library has only gathered from the tags of all tracks says nothing about a single
/// one: a compilation has the year and the genres of each song. It only fills `gaps`. `is_one_artist`: no two tracks name different album artists.
fn wanted(album: &Album, facts: &AlbumFacts, gaps: Gaps, artist: &str, is_one_artist: bool, track: &Track) -> Mp3Tags {
    let TrackTags { title, album: album_title, album_artist, disc, number, year, genres, .. } = &track.tags;
    let text = |new: &str, old: &Option<String>| (old.as_deref() != Some(new)).then(|| new.to_owned());
    let of_album = &album.metadata;
    let fills_year = gaps.year && year.is_none();
    let fills_genres = gaps.genres && genres.is_empty();
    // A gap, or the same with another disc behind it.
    let is_its_title = || match album_title {
        Some(old) => title_of(old) == of_album.title,
        None => !facts.tag_problems.contains(&TagProblem::SeveralAlbums),
    };
    // It always comes from the tags; only its spelling can be another one.
    let is_its_artist = album_artist.as_ref().map_or(is_one_artist, |old| artist_key(old) == artist_key(artist));
    Mp3Tags {
        title: text(&track.title, title),
        // The app knows it from the tags alone.
        artist: None,
        album_artist: text(artist, album_artist).filter(|_| is_its_artist),
        album: text(&of_album.title, album_title).filter(|_| of_album.title != facts.title || is_its_title()),
        track: track.number.filter(|_| track.number != *number),
        disc: track.disc.filter(|_| track.disc != *disc),
        year: of_album.year.filter(|_| of_album.year != *year && (of_album.year != facts.year || fills_year)),
        // As the app reads several of them from one text.
        genre: (of_album.genres != *genres && (!is_same_set(&of_album.genres, &facts.genres) || fills_genres))
            .then(|| of_album.genres.join("; ")),
    }
}

fn music_libraries(core: &Core) -> mm_store::Result<Vec<Library>> {
    Ok(core.store.libraries()?.into_iter().filter(|library| library.kind == LibraryKind::Music).collect())
}

fn open_root(
    core: &Core,
    library: &Library,
    id: RootId,
) -> mm_store::Result<std::result::Result<LibraryRoot, ErrorCode>> {
    let is_away = core.store.offline_roots()?.contains(&id);
    Ok(match library.roots.iter().find(|root| root.id == id && !is_away) {
        Some(root) => LibraryRoot::open(&root.path).map_err(|error| error.code()),
        None => Err(ErrorCode::NotFound),
    })
}

fn code(error: &TagWriteError) -> ErrorCode {
    match error {
        TagWriteError::Refused(_) => ErrorCode::TagsRefused,
        TagWriteError::File(error) => error.code(),
        TagWriteError::Cancelled => ErrorCode::Internal,
        TagWriteError::CopyDiffers => ErrorCode::CopyDiffers,
        TagWriteError::InvalidBackup => ErrorCode::InvalidData,
        TagWriteError::LeftBeside(_) => ErrorCode::LeftBeside,
        TagWriteError::HalfWritten => ErrorCode::TagsHalfWritten,
    }
}

/// The folder of a file, relative to its root.
fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}
