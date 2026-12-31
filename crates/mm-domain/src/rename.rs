//! Rename plans: what a rename will do, before it touches the disk. The journal for undo stores them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ids::{ItemRef, LibraryId, RenameOperationId, RenameRunId, RootId, Timestamp};

/// How the names begin that files have for a moment, when others have to leave first.
pub const DETOUR_PREFIX: &str = ".mm-rename-";

/// All paths are relative to the root of the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RenameOperation {
    /// Fine when the folder is already there.
    CreateFolder { path: PathBuf },
    /// Moves a file, or a folder with everything in it. `from` is the path at that point of the plan, after the
    /// operations before it. Both paths can differ in case only.
    Move { from: PathBuf, to: PathBuf },
    /// Skipped when something the library does not know is left in the folder.
    RemoveEmptyFolder { path: PathBuf },
    /// An unwanted file, as the preview saw it. An undo cannot get it back.
    Trash { path: PathBuf, size: u64, modified: Timestamp },
}

impl RenameOperation {
    /// Whether it makes room for another file and hides this one for a moment.
    #[must_use]
    pub fn is_detour(&self) -> bool {
        let Self::Move { to, .. } = self else { return false };
        to.file_name().is_some_and(|name| name.to_string_lossy().starts_with(DETOUR_PREFIX))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictReason {
    /// A file that is not part of the plan already has the name.
    TargetExists,
    /// Two files of the plan would get the same name.
    DuplicateTarget,
    /// The template left a folder or file name empty.
    EmptyName,
    /// The file to move is gone.
    SourceMissing,
    PathTooLong,
    OutsideRoot,
    /// The file cannot come along: a disc whose files lie loose among other videos would be torn apart.
    CannotMove,
    /// The folder does not hold just one album, so it is not clear what its name should be.
    NotOneAlbum,
    /// Folders with this name are not seen as an album or artist: a scan takes them for a disc, or ignores them.
    MisleadingName,
    /// The folder is one disc of an album, and its new name would not say which.
    LosesDisc,
    /// A playlist outside the folder has the old names in it.
    Listed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameConflict {
    /// The target that cannot be used.
    pub path: PathBuf,
    pub reason: ConflictReason,
}

/// The rename of one movie, show, episode, artist or album; a show includes its seasons, an album its tracks. An item
/// with conflicts is skipped as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRename {
    pub item: ItemRef,
    /// Other items in the same rename: they share a file, or take over each other's names.
    pub also: Vec<ItemRef>,
    pub root_id: RootId,
    /// In the order they must run; with conflicts just the wanted moves, to show them.
    pub operations: Vec<RenameOperation>,
    pub conflicts: Vec<RenameConflict>,
    /// Files of a merged movie that stay where they are, maybe in its new folder: a second poster, the NFO file of the
    /// movie that became a version, or a disc when the movie has other videos.
    pub stays: Vec<PathBuf>,
    /// Stands for the files as the preview saw them; 0 without a preview.
    pub stamp: u64,
}

/// Items that already have the right names are left out. The items must run in this order: an episode counts on the
/// rename of its show, and an item can take a name another one gave up.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RenamePlan {
    pub items: Vec<ItemRename>,
    /// What the preview was made for. The rename plans the same again and refuses what turns out different.
    pub asked: Vec<ItemRef>,
    /// Unwanted files stay, whatever the list of the user says.
    pub keeps_unwanted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenameRunState {
    /// Running, or interrupted when no job is working on it.
    Open,
    /// Interrupted, and the user wants to leave it at that. The journal may lack marks, as with `Open`.
    Kept,
    Finished,
    Undone,
}

/// One entry of the rename history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameRun {
    pub id: RenameRunId,
    pub started: Timestamp,
    pub state: RenameRunState,
    pub library_id: LibraryId,
    /// Movies, shows, episodes, artists and albums.
    pub item_count: u32,
    /// Like `item_count`, but all episodes of a show count as the show.
    pub title_count: u32,
    /// Files and folders that got, or should get, another path.
    pub move_count: u32,
    /// Unwanted files that went to the Trash.
    pub trash_count: u32,
    /// Files that were at none of their names in the end.
    pub missing_count: u32,
}

/// An operation as the journal knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournaledOperation {
    pub id: RenameOperationId,
    pub item: ItemRef,
    /// As in [`ItemRename::also`].
    pub also: Vec<ItemRef>,
    pub root_id: RootId,
    pub operation: RenameOperation,
    /// A crash can lose the newest marks: look at the disk before trusting `false`.
    pub done: bool,
    /// The file was at none of its names when an interrupted run was kept, or when a run was undone.
    pub missing: bool,
}

/// The names of each file that is missing: the old one, the new one, and the hidden one of a detour.
#[must_use]
pub fn missing_files(operations: &[JournaledOperation]) -> Vec<Vec<&Path>> {
    let missing = operations.iter().enumerate().filter(|(_, operation)| operation.missing);
    let names = missing.filter_map(|(index, operation)| {
        let RenameOperation::Move { from, to } = &operation.operation else { return None };
        let onwards = operations[index + 1..].iter().filter(|_| operation.operation.is_detour()).find_map(|later| {
            match &later.operation {
                RenameOperation::Move { from: hidden, to: new }
                    if later.root_id == operation.root_id && hidden == to =>
                {
                    Some(new)
                }
                _ => None,
            }
        });
        Some([Some(from), onwards, Some(to)].into_iter().flatten().map(PathBuf::as_path).collect())
    });
    names.collect()
}
