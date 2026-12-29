use std::time::Duration;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{DriveSpace, Error, FolderSpace, Result, StoredFiles};
use mm_domain::library::LibraryRoot;
use mm_domain::release::Resolution;

use super::scrape::State;
use super::{DOCUMENTARIES, KIDS, MOVIES, MUSIC, SERIES};
use crate::app::library_data::{LibraryData, Trouble};

const GB: u64 = 1_000_000_000;

pub fn stored_files(cx: &App) -> Result<Vec<StoredFiles>> {
    use Resolution::{P576, P720, P1080, P2160};

    if State::is("error", cx) {
        return Err(Error::Internal);
    }
    let stored = [
        (MOVIES, Some(P2160), 1204, 24_310),
        (MOVIES, Some(P1080), 3420, 17_600),
        (MOVIES, Some(P720), 388, 1130),
        (MOVIES, Some(P576), 171, 214),
        (MOVIES, None, 31, 96),
        (SERIES, Some(P2160), 612, 2190),
        (SERIES, Some(P1080), 15_340, 21_800),
        (SERIES, Some(P720), 3906, 2640),
        (KIDS, Some(P1080), 1420, 1310),
        (KIDS, Some(P576), 688, 240),
        (DOCUMENTARIES, Some(P1080), 640, 1920),
        (MUSIC, None, 4310, 118),
    ];
    let is_filled = |id| LibraryData::global(cx).shelf(id).is_some_and(|shelf| shelf.count() > 0);
    let stored = stored.into_iter().filter(|(library, ..)| is_filled(*library));
    Ok(stored
        .map(|(library, resolution, files, size)| StoredFiles { library, resolution, files, size: size * GB })
        .collect())
}

pub fn folder_space(root: &LibraryRoot, cx: &App) -> Task<FolderSpace> {
    let space = space(root, cx);
    if root.path.starts_with("/Volumes/Family") && State::is("silent", cx) {
        let late = cx.background_executor().timer(Duration::from_secs(60));
        return cx.background_spawn(async move {
            late.await;
            space
        });
    }
    Task::ready(space)
}

fn space(root: &LibraryRoot, cx: &App) -> FolderSpace {
    let data = LibraryData::global(cx);
    let is_away =
        |library| matches!(data.trouble(library), Some(Trouble::DriveMissing { folder, .. }) if *folder == root.path);
    if data.libraries().iter().any(|library| is_away(library.id)) {
        FolderSpace::NotConnected
    } else if root.path.starts_with("/Volumes/Family") {
        FolderSpace::Known(DriveSpace { free: 412 * GB, total: 4000 * GB, drive: 2 })
    } else {
        FolderSpace::Known(DriveSpace { free: 9800 * GB, total: 84_000 * GB, drive: 1 })
    }
}
