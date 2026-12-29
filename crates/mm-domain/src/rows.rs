//! Slim rows for lists. They hold only what grids show, search, filter or sort by.

use std::path::PathBuf;

use time::Date;

use crate::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, MovieSetId, RootId, ShowId, Timestamp};
use crate::metadata::ExternalId;
use crate::release::{Edition, MediaSource, Resolution};
use crate::streams::HdrFormat;
use crate::tv::{EpisodeNumber, ShowStatus};

/// Why an item needs attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttentionFlag {
    /// No provider id: never scraped, or no match found.
    Unidentified,
    /// The automatic match found no certain result; the user has to pick one.
    NeedsReview,
    MissingNfo,
    MissingPoster,
    MissingFanart,
    /// A show lacks aired episodes.
    MissingEpisodes,
    /// The episode number could not be read from the file name.
    MissingNumber,
    /// The video is gone, or its root folder is not mounted.
    MissingVideo,
}

/// An image on disk. File and time together identify its content, so caches never show a stale one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageRef {
    pub file_id: MediaFileId,
    pub modified: Timestamp,
}

/// Where a title lies on disk, as of the last scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub root: RootId,
    /// Relative to the root; empty for a video directly in it.
    pub folder: PathBuf,
    /// The scan took it for a folder of several movies.
    pub is_shared: bool,
}

#[expect(clippy::struct_excessive_bools, reason = "independent facts of a row")]
#[derive(Debug, Clone, PartialEq)]
pub struct MovieRow {
    pub id: MovieId,
    pub library_id: LibraryId,
    pub set_id: Option<MovieSetId>,
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub year: Option<u16>,
    pub poster: Option<ImageRef>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub certification: Option<String>,
    /// 0 to 10.
    pub rating: Option<f32>,
    pub runtime_minutes: Option<u32>,
    pub edition: Option<Edition>,
    pub source: Option<MediaSource>,
    pub resolution: Option<Resolution>,
    pub hdr: Vec<HdrFormat>,
    pub video_codec: Option<String>,
    /// Of all versions, without duplicates.
    pub audio_languages: Vec<String>,
    pub home: Home,
    /// Name of the first video; for a disc the name of its folder.
    pub file_name: String,
    /// The rename template would give it another name.
    pub name_differs: bool,
    /// Size of all videos in bytes.
    pub size: u64,
    pub watched: bool,
    pub added: Timestamp,
    /// Kept out of the way by the user: it needs no attention.
    pub hidden: bool,
    /// All its videos were deleted: the library no longer lists it. It comes back with a video. One whose drive is away
    /// is not gone.
    pub gone: bool,
    pub attention: Vec<AttentionFlag>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShowRow {
    pub id: ShowId,
    pub library_id: LibraryId,
    pub title: String,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub year: Option<u16>,
    pub poster: Option<ImageRef>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub certification: Option<String>,
    /// 0 to 10.
    pub rating: Option<f32>,
    pub status: Option<ShowStatus>,
    /// Without the specials.
    pub season_count: u32,
    /// Episodes with a video.
    pub episode_count: u32,
    pub watched_count: u32,
    /// Aired episodes without a video, not counting the specials.
    pub missing_count: u32,
    /// Of all episodes, each once, smallest first.
    pub resolutions: Vec<Resolution>,
    pub home: Home,
    pub folder_name: String,
    /// The rename templates would give the show or one of its episodes another name.
    pub name_differs: bool,
    pub added: Timestamp,
    /// Kept out of the way by the user: it needs no attention.
    pub hidden: bool,
    /// All its videos were deleted: the library no longer lists it. It comes back with a video. One whose drive is away
    /// is not gone.
    pub gone: bool,
    pub attention: Vec<AttentionFlag>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeRow {
    pub id: EpisodeId,
    pub show_id: ShowId,
    /// In the order the show uses.
    pub number: Option<EpisodeNumber>,
    pub title: String,
    pub first_aired: Option<Date>,
    pub thumb: Option<ImageRef>,
    pub resolution: Option<Resolution>,
    pub hdr: Vec<HdrFormat>,
    /// The first video, unless it is gone. Episodes that share it are in one file.
    pub video: Option<MediaFileId>,
    pub watched: bool,
    /// The user does not want to have it, so it is not missing.
    pub not_collecting: bool,
    /// The rename template would give its files other names.
    pub name_differs: bool,
    pub attention: Vec<AttentionFlag>,
}

impl EpisodeRow {
    #[must_use]
    pub fn has_video(&self) -> bool {
        self.video.is_some()
    }
}

/// What the user did with a movie, show or episode, to compare it with other services.
#[derive(Debug, Clone, PartialEq)]
pub struct UserData {
    pub item: ItemRef,
    pub library: LibraryId,
    /// Of an episode, the title of its show.
    pub title: String,
    /// Of an episode, those of its show.
    pub ids: Vec<ExternalId>,
    /// Of an episode, in aired order.
    pub number: Option<EpisodeNumber>,
    pub watched: bool,
    pub last_played: Option<Timestamp>,
    /// 0 to 10.
    pub rating: Option<f32>,
    /// When it was rated here, or the rating was taken away; `None` when nobody knows.
    pub rated: Option<Timestamp>,
    pub added: Timestamp,
    pub has_video: bool,
}

/// What another service knows better.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UserDataChange {
    pub item: ItemRef,
    /// It was watched: how often, and when for the last time.
    pub watched: Option<(u32, Option<Timestamp>)>,
    pub rating: Option<RatingChange>,
}

/// Only for an item that is still rated as it was when the change was planned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatingChange {
    /// 1 to 10.
    pub to: u8,
    /// [`UserData::rating`] and [`UserData::rated`] at that time.
    pub from: Option<f32>,
    pub rated: Option<Timestamp>,
}
