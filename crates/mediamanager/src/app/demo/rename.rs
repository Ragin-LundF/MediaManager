//! An invented rename preview and history.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::App;
use mm_domain::ids::{AlbumId, ItemRef, MovieId, RenameOperationId, RenameRunId, RootId, Timestamp};
use mm_domain::rename::{
    ConflictReason, ItemRename, JournaledOperation, RenameConflict, RenameOperation, RenamePlan, RenameRun,
    RenameRunState,
};

use crate::app::backend::rename::Planned;
use crate::app::library_data::LibraryData;
use crate::app::title::Gap;

/// Every item that differs, or those asked for; the third one has a conflict.
pub fn preview(items: &[ItemRef], cx: &App) -> Planned {
    let data = LibraryData::global(cx);
    let titles = items.iter().filter_map(|item| Some(data.find(*item)?.1));
    // Asked for one title, it is shown even if its name is right.
    let titles = titles.filter(|title| items.len() == 1 || title.has(Gap::Name));
    let items = titles.enumerate().filter_map(|(index, title)| match title.item() {
        ItemRef::Album(id) => album(index, id, cx),
        item => Some(movie(index, item, title.name(), title.year())),
    });
    Planned { plan: RenamePlan { items: items.collect(), ..RenamePlan::default() }, owners: HashMap::new() }
}

fn album(index: usize, id: AlbumId, cx: &App) -> Option<ItemRename> {
    let (album, tracks) = super::music::album(id, cx)?;
    let title = &album.metadata.title;
    let new =
        album.folder.with_file_name(album.metadata.year.map_or(title.clone(), |year| format!("{title} ({year})")));
    let mut operations = vec![RenameOperation::Move { from: album.folder.clone(), to: new.clone() }];
    operations.extend(tracks.iter().filter_map(|track| {
        let old = track.files[0].path.strip_prefix(&album.folder).ok()?;
        let name = old.file_name()?.to_str()?.replacen(' ', " - ", 1);
        Some(RenameOperation::Move { from: new.join(old), to: new.join(old.with_file_name(name)) })
    }));
    let conflicts = (index == 2).then_some(RenameConflict { path: new, reason: ConflictReason::TargetExists });
    Some(ItemRename {
        item: ItemRef::Album(id),
        also: Vec::new(),
        root_id: album.root_id,
        operations,
        conflicts: conflicts.into_iter().collect(),
        stays: Vec::new(),
        stamp: 0,
    })
}

fn movie(index: usize, item: ItemRef, name: &str, year: Option<u16>) -> ItemRename {
    let year = year.unwrap_or(1984);
    let old = name.to_lowercase().replace(' ', ".");
    let folder = PathBuf::from(format!("{old}.{year}.1080p.BluRay-GRP"));
    let new = PathBuf::from(format!("{name} ({year})"));
    let file = |from: String, to: String| RenameOperation::Move { from: new.join(from), to: new.join(to) };
    let mut operations = vec![RenameOperation::Move { from: folder, to: new.clone() }];
    operations.push(file(format!("{old}.{year}.1080p.mkv"), format!("{name} ({year}) - 1080p.mkv")));
    operations.push(file(format!("{old}.{year}.1080p.de.srt"), format!("{name} ({year}) - 1080p.de.srt")));
    operations.push(file("folder.jpg".to_owned(), "poster.jpg".to_owned()));
    if index == 1 {
        operations.push(RenameOperation::Trash { path: new.join("READ ME.txt"), size: 312, modified: Timestamp(0) });
    }
    let conflicts = (index == 2).then(|| RenameConflict {
        path: new.join(format!("{name} ({year}) - 1080p.mkv")),
        reason: ConflictReason::DuplicateTarget,
    });
    ItemRename {
        item,
        also: Vec::new(),
        root_id: RootId(1),
        operations,
        conflicts: conflicts.into_iter().collect(),
        stays: (index == 1).then(|| format!("{name} Extended/movie.nfo").into()).into_iter().collect(),
        stamp: 0,
    }
}

/// The journal of one of [`runs`].
pub fn operations(run: RenameRunId) -> Vec<JournaledOperation> {
    let names = ["Salt Road", "Tin Moon", "The Glass Orchard", "Night Ferry", "Paper Lions"];
    let first = usize::try_from(run.0).unwrap_or_default() % names.len();
    let names = names.iter().cycle().skip(first).take(names.len()).enumerate();
    let items = names.flat_map(|(index, name)| {
        let item = movie(0, ItemRef::Movie(MovieId(0)), name, Some(1984 + u16::try_from(index).unwrap_or_default()));
        item.operations.into_iter().map(move |operation| (item.item, operation))
    });
    items
        .zip(1..)
        .map(|((item, operation), id)| JournaledOperation {
            id: RenameOperationId(id),
            item,
            also: Vec::new(),
            root_id: RootId(1),
            operation,
            done: true,
            missing: false,
        })
        .collect()
}

pub fn runs() -> Vec<RenameRun> {
    let run = |id, days: i64, state, title_count| RenameRun {
        id: RenameRunId(id),
        started: Timestamp(1_798_416_000 - days * 86_400),
        state,
        library_id: super::MOVIES,
        item_count: title_count,
        title_count,
        move_count: title_count * 3,
        trash_count: 0,
        missing_count: 0,
    };
    vec![
        run(4, 0, RenameRunState::Finished, 118),
        run(3, 1, RenameRunState::Open, 41),
        run(2, 2, RenameRunState::Undone, 1),
        run(1, 16, RenameRunState::Finished, 260),
    ]
}
