//! The way out of a conflict: one button for each reason.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};
use mm_domain::ids::{ItemRef, RootId};
use mm_domain::rename::{ConflictReason, RenameConflict};

use super::super::page::{Phase, Preview, RenamePage};
use crate::app::actions::{Go, OpenSettings};
use crate::app::backend::Backend;
use crate::app::commands::{self, Command};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::{Title, TitleRow};
use crate::ui::jobs::open_item;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::toast_problem;

/// `id` tells the buttons of the list apart.
pub fn solution(
    page: &RenamePage,
    preview: &Preview,
    title: usize,
    conflict: &RenameConflict,
    id: usize,
    cx: &mut Context<RenamePage>,
) -> Option<PushButton> {
    let (item, root) = preview.titles[title].owner_of(&preview.plan, conflict)?;
    let button = |label| PushButton::new(("solve", id), t(label));
    let path = conflict.path.clone();
    Some(match conflict.reason {
        ConflictReason::TargetExists | ConflictReason::DuplicateTarget => button("rename.open_other")
            .on_click(cx.listener(move |page, _, window, cx| page.open_other(title, root, &path, window, cx))),
        ConflictReason::EmptyName | ConflictReason::MisleadingName => button("bulk.edit")
            .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(Route::Edit(item))), cx)),
        ConflictReason::SourceMissing => button("library.scan")
            .hint(commands::obstacle(&Command::Scan(page.library), page.library, cx))
            .on_click(cx.listener(|page, _, _, cx| page.scan(cx))),
        ConflictReason::PathTooLong | ConflictReason::OutsideRoot => {
            button("rename.change_rules").on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
        }
        ConflictReason::CannotMove
        | ConflictReason::NotOneAlbum
        | ConflictReason::LosesDisc
        | ConflictReason::Listed => button("movie.reveal")
            .on_click(cx.listener(move |page, _, window, cx| page.reveal(root, &[&path], window, cx))),
    })
}

/// The title that has, or gets, the name of `path`.
fn other_title(preview: &Preview, title: usize, path: &Path, library: &[Title]) -> Option<ItemRef> {
    let own = preview.titles[title].item;
    let in_plan = preview
        .titles
        .iter()
        .find(|other| other.item != own && other.changes.iter().any(|change| change.to == path || change.from == path));
    let is_there = |title: &Title| {
        let name = match title.row {
            TitleRow::Movie(_) | TitleRow::Album(_) => path.file_name(),
            TitleRow::Show(_) => path.iter().next(),
            TitleRow::Artist(_) => None,
        };
        name.is_some_and(|name| *name == *title.file_name)
    };
    let in_library = || library.iter().find(|other| other.item() != own && is_there(other));
    in_plan.map(|other| other.item).or_else(|| in_library().map(Title::item))
}

impl RenamePage {
    /// Goes to the title that is in the way, or shows the file when it belongs to none.
    fn open_other(&self, title: usize, root: RootId, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Preview(preview) = &self.phase else { return };
        let titles = LibraryData::global(cx).shelf(self.library).map_or_default(|shelf| &*shelf.titles);
        if let Some(item) = other_title(preview, title, path, titles) {
            open_item(item, Some(self.library), window, cx);
            return;
        }
        // Two files of the same title: neither has the name yet.
        let changes = preview.titles[title].changes.iter();
        let before = changes.filter(|change| change.to == path).map(|change| change.from.as_path());
        let paths: Vec<&Path> = std::iter::once(path).chain(before).collect();
        self.reveal(root, &paths, window, cx);
    }

    /// Shows the first of `paths` that exists in the Finder.
    fn reveal<P: AsRef<Path>>(&self, root: RootId, paths: &[P], window: &mut Window, cx: &mut Context<Self>) {
        if Backend::app(cx).is_none() {
            toast_problem(t("command.demo"), window, cx);
            return;
        }
        let library = LibraryData::global(cx).library(self.library);
        let root = library.and_then(|library| library.roots.iter().find(|known| known.id == root));
        let paths: Vec<PathBuf> = root.map_or_default(|root| paths.iter().map(|path| root.path.join(path)).collect());
        match paths.iter().find(|path| path.exists()) {
            Some(path) => cx.reveal_path(path),
            None => toast_problem(t("error.not_found"), window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mm_domain::ids::MovieId;
    use mm_domain::rename::{ItemRename, RenameOperation, RenamePlan};

    use super::*;

    #[test]
    fn the_other_title_is_found_in_the_plan_or_in_the_library() {
        let item = |id, from: &str, to: &str| ItemRename {
            item: ItemRef::Movie(MovieId(id)),
            also: Vec::new(),
            root_id: RootId(1),
            operations: vec![RenameOperation::Move { from: from.into(), to: to.into() }],
            conflicts: vec![RenameConflict { path: to.into(), reason: ConflictReason::DuplicateTarget }],
            stays: Vec::new(),
            stamp: 0,
        };
        let items = vec![item(-1, "a.mkv", "Heat.mkv"), item(-2, "b.mkv", "Heat.mkv"), item(-3, "c.mkv", "Up.mkv")];
        let plan = RenamePlan { items, ..RenamePlan::default() };
        let titles = crate::ui::rename::model::titles(&plan, &HashMap::new(), &HashMap::new());
        let preview = Preview::new(plan, titles);
        let place = |id| preview.titles.iter().position(|title| title.item == ItemRef::Movie(MovieId(id))).unwrap();
        let library = crate::app::demo::movies();
        let known = &library[3];
        assert_eq!(
            other_title(&preview, place(-1), Path::new("Heat.mkv"), &library),
            Some(ItemRef::Movie(MovieId(-2)))
        );
        let taken = Path::new("Some folder").join(&*known.file_name);
        assert_eq!(other_title(&preview, place(-3), &taken, &library), Some(known.item()));
        assert_eq!(other_title(&preview, place(-3), Path::new("Up.mkv"), &library), None);
    }
}
