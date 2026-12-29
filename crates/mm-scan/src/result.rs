//! What a scan found, as plain data.

use std::path::PathBuf;

use mm_domain::files::FileRole;
use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::jobs::ItemError;
use mm_domain::movies::MovieLayout;
use mm_domain::parsed::ParsedName;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    New,
    /// Size, time stamp or spelling of the path differ, or the file was missing before.
    Changed(MediaFileId),
    Unchanged(MediaFileId),
}

impl FileChange {
    /// The file of the library, if it has one.
    pub(crate) fn known(self) -> Option<MediaFileId> {
        match self {
            Self::New => None,
            Self::Changed(id) | Self::Unchanged(id) => Some(id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    /// Relative to the root, spelled as on disk. A disc (`VIDEO_TS`, `BDMV`, `HVDVD_TS`) is one file: the path of its
    /// folder with the size of all files in it and the time of the newest one.
    pub path: PathBuf,
    pub size: u64,
    pub modified: Timestamp,
    pub role: FileRole,
    pub part: Option<u8>,
    /// Only set when the item has several videos that are not parts.
    pub version: Option<String>,
    pub change: FileChange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovieGroup {
    /// Relative to the root; empty when the video lies directly in it. The folder of the first part, when every part
    /// has its own folder (`Movie CD1/`, `Movie CD2/`).
    pub folder: PathBuf,
    pub layout: MovieLayout,
    pub parsed: ParsedName,
    pub files: Vec<ScannedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowGroup {
    /// Relative to the root.
    pub folder: PathBuf,
    /// Title, year and ids from the folder name.
    pub parsed: ParsedName,
    /// Files of the show itself.
    pub files: Vec<ScannedFile>,
    /// Seasons with files of their own, not all seasons.
    pub seasons: Vec<SeasonGroup>,
    pub episodes: Vec<EpisodeGroup>,
}

impl ShowGroup {
    /// Also those of the seasons and episodes.
    pub fn all_files(&self) -> impl Iterator<Item = &ScannedFile> {
        let seasons = self.seasons.iter().flat_map(|season| &season.files);
        self.files.iter().chain(seasons).chain(self.episodes.iter().flat_map(|episode| &episode.files))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonGroup {
    pub season: u32,
    pub files: Vec<ScannedFile>,
}

/// One video, or the parts and versions of one. It holds several episodes when `parsed.episodes` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeGroup {
    pub parsed: ParsedName,
    pub files: Vec<ScannedFile>,
}

/// The folder of an album, or loose tracks beside album folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumGroup {
    /// Relative to the root; empty for tracks directly in it.
    pub folder: PathBuf,
    pub tracks: Vec<TrackGroup>,
    pub files: Vec<ScannedFile>,
    /// Other albums lie in the folder as well, so the tracks are only one if they all have its name in their tags.
    pub is_loose: bool,
}

impl AlbumGroup {
    /// Also those of the tracks.
    pub fn all_files(&self) -> impl Iterator<Item = &ScannedFile> {
        self.files.iter().chain(self.tracks.iter().flat_map(TrackGroup::files))
    }
}

/// The `part` of the audio file is the number of its disc folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackGroup {
    pub audio: ScannedFile,
    pub lyrics: Vec<ScannedFile>,
}

impl TrackGroup {
    pub fn files(&self) -> impl Iterator<Item = &ScannedFile> {
        std::iter::once(&self.audio).chain(&self.lyrics)
    }
}

/// A folder above albums with its images and `artist.nfo`. Whether it is an artist or a category depends on the albums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderGroup {
    pub folder: PathBuf,
    pub files: Vec<ScannedFile>,
}

/// The difference between a root folder and the library.
///
/// `movies`, `shows` and `albums` only hold items from folders in which something changed; everything else is as
/// before. A file that is in no group and not in `missing` stays as it is, e.g. because its folder could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RootScan {
    pub movies: Vec<MovieGroup>,
    pub shows: Vec<ShowGroup>,
    pub albums: Vec<AlbumGroup>,
    /// Those above albums that are touched.
    pub folders: Vec<FolderGroup>,
    /// Videos that belong to no movie or show, e.g. directly in the root of a TV library.
    pub unassigned: Vec<ScannedFile>,
    /// Those of [`Only::unassigned`](crate::Only::unassigned) that lie outside of what the scan was about.
    pub still_unassigned: Vec<PathBuf>,
    /// Files that vanished since the last scan.
    pub missing: Vec<MediaFileId>,
    /// Files and folders that could not be read; labels are paths relative to the root.
    pub errors: Vec<ItemError>,
}

/// The files of all movies, shows and albums.
pub fn all_files(scan: &RootScan) -> impl Iterator<Item = &ScannedFile> {
    let movies = scan.movies.iter().flat_map(|movie| &movie.files);
    let music = scan.albums.iter().flat_map(AlbumGroup::all_files);
    let folders = scan.folders.iter().flat_map(|folder| &folder.files);
    movies.chain(scan.shows.iter().flat_map(ShowGroup::all_files)).chain(music).chain(folders)
}
