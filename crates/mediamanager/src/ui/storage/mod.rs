//! How full the drives are, and what the libraries take on them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, div, point, px, relative,
};
use mm_app::{FolderSpace, StoredFiles};
use mm_domain::ids::RootId;
use mm_domain::library::{Library, LibraryKind, LibraryRoot};

use crate::app::actions::{MoveDown, MoveUp};
use crate::app::backend::{self, error_text};
use crate::app::i18n::{number, size, t, tr};
use crate::app::library_data::{LibraryData, Trouble};
use crate::app::title::Title;
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, icon};
use crate::ui::widgets::media::resolution_text;
use crate::ui::widgets::{crumb, empty};

const PADDING: f32 = 20.;
const WIDTH: f32 = 820.;
const GAP: f32 = 12.;
const MARK: f32 = 16.;
const SIZE: f32 = 110.;
/// One press of an arrow key.
const STEP: f32 = 60.;
/// A network drive that wakes up its disks needs a moment.
const PATIENCE: Duration = Duration::from_secs(15);

pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(StoragePage::new);
    Page::new(&view, cx)
}

struct StoragePage {
    /// `None` until they are added up.
    stored: Option<Result<Vec<StoredFiles>, SharedString>>,
    /// Folders without an entry are being asked.
    spaces: HashMap<RootId, FolderSpace>,
    /// What `stored` belongs to.
    titles: Vec<Arc<[Title]>>,
    /// What `spaces` belong to.
    libraries: Vec<(Library, Option<Trouble>)>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    adding_up: Task<()>,
    asking: Vec<Task<()>>,
    _data: Subscription,
}

impl StoragePage {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            stored: None,
            spaces: HashMap::new(),
            titles: Vec::new(),
            libraries: Vec::new(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            adding_up: Task::ready(()),
            asking: Vec::new(),
            _data: cx.observe_global::<LibraryData>(Self::update),
        };
        page.add_up(cx);
        page.ask(cx);
        page
    }

    /// Jobs report here as well, so only what has changed is loaded again.
    fn update(&mut self, cx: &mut Context<Self>) {
        if LibraryData::global(cx).all_titles().iter().map(Arc::as_ptr).ne(self.titles.iter().map(Arc::as_ptr)) {
            self.add_up(cx);
        }
        // Not with each change of a title: every question to a drive that hangs holds a thread.
        if libraries(cx) != self.libraries {
            self.ask(cx);
        }
        cx.notify();
    }

    fn add_up(&mut self, cx: &mut Context<Self>) {
        self.titles = LibraryData::global(cx).all_titles();
        let stored = backend::stored_files(cx);
        self.adding_up = cx.spawn(async move |page, cx| {
            let stored = stored.await;
            let _ = page.update(cx, |page, cx| {
                page.stored = Some(stored.map_err(|error| error_text(&error).into()));
                cx.notify();
            });
        });
    }

    /// Each folder by itself, so that one drive does not keep the others waiting.
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.libraries = libraries(cx);
        self.spaces.clear();
        let roots = self.libraries.iter().flat_map(|(library, _)| library.roots.clone());
        let ask = |root: LibraryRoot| {
            cx.spawn(async move |page, cx| {
                while let Ok(space) = page.update(cx, |_, cx| backend::folder_space(root.clone(), cx)) {
                    let space = space.await;
                    let _ = page.update(cx, |page: &mut Self, cx| {
                        page.spaces.insert(root.id, space);
                        cx.notify();
                    });
                    if space != FolderSpace::NoAnswer {
                        return;
                    }
                    cx.background_executor().timer(PATIENCE).await;
                }
            })
        };
        self.asking = roots.map(ask).collect();
        // A late answer still counts.
        self.asking.push(cx.spawn(async move |page, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = page.update(cx, |page, cx| {
                for root in page.libraries.iter().flat_map(|(library, _)| &library.roots) {
                    page.spaces.entry(root.id).or_insert(FolderSpace::NoAnswer);
                }
                cx.notify();
            });
        }));
    }

    /// Nothing on the page takes the focus, so the arrow keys scroll. The page stops at its ends by itself.
    fn scroll_by(&self, step: f32, cx: &mut Context<Self>) {
        self.scroll.set_offset(self.scroll.offset() - point(px(0.), px(step)));
        cx.notify();
    }

    fn body(&self, cx: &App) -> AnyElement {
        if self.libraries.is_empty() {
            return empty(t("storage.none"), t("storage.none_text"), false, vec![], cx).into_any_element();
        }
        let libraries: Vec<&Library> = self.libraries.iter().map(|(library, _)| library).collect();
        let drives = drives(&libraries, &self.spaces);
        let note = div().mb(px(GAP)).text_color(theme(cx).colors.text_muted).child(t("storage.note"));
        let mut content = div()
            .w_full()
            .max_w(px(WIDTH))
            .child(heading(t("storage.drives"), cx))
            .children(drives.iter().enumerate().map(|(index, drive)| drive_row(index, drive, cx)))
            .child(heading(t("storage.libraries"), cx));
        content = match &self.stored {
            // Zeros would be wrong until everything is added up.
            None => content.child(note),
            Some(Err(text)) => content.child(
                div()
                    .debug_selector(|| "stored-not".into())
                    .text_color(theme(cx).colors.warn)
                    .child(format!("{}. {text}", t("storage.not_loaded"))),
            ),
            Some(Ok(stored)) => content.child(note).children(libraries.iter().enumerate().map(|(index, library)| {
                let stored: Vec<_> = stored.iter().filter(|stored| stored.library == library.id).collect();
                library_block(index, library, &stored, cx)
            })),
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("storage")
                    .debug_selector(|| "storage".into())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(PADDING))
                    .pb(px(PADDING))
                    .child(content),
            )
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }
}

impl Focusable for StoragePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for StoragePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .focus_area("storage-page", t("storage.drives"), &self.focus)
            .on_action(cx.listener(|page, _: &MoveDown, _, cx| page.scroll_by(STEP, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, _, cx| page.scroll_by(-STEP, cx)))
            .size_full()
            .flex()
            .flex_col()
            .child(crumb(t("common.back")))
            .child(self.body(cx))
    }
}

fn libraries(cx: &App) -> Vec<(Library, Option<Trouble>)> {
    let data = LibraryData::global(cx);
    data.libraries().iter().map(|library| (library.clone(), data.trouble(library.id).cloned())).collect()
}

/// One drive, or a folder whose drive is not known.
struct Drive<'a> {
    /// `None` while it is asked.
    space: Option<FolderSpace>,
    /// The library and the path of each folder.
    folders: Vec<(&'a str, &'a Path)>,
}

/// Folders on the same drive come together, so its free space is there once.
fn drives<'a>(libraries: &[&'a Library], spaces: &HashMap<RootId, FolderSpace>) -> Vec<Drive<'a>> {
    let id = |space: Option<FolderSpace>| match space {
        Some(FolderSpace::Known(space)) => Some(space.drive),
        _ => None,
    };
    let mut drives: Vec<Drive> = Vec::new();
    for library in libraries {
        for root in &library.roots {
            let space = spaces.get(&root.id).copied();
            let folder = (library.name.as_str(), root.path.as_path());
            match drives.iter_mut().find(|drive| id(space).is_some() && id(drive.space) == id(space)) {
                Some(drive) => drive.folders.push(folder),
                None => drives.push(Drive { space, folders: vec![folder] }),
            }
        }
    }
    drives
}

fn heading(text: &'static str, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    div()
        .id(text)
        .role(Role::Heading)
        .aria_label(text)
        .pt(px(PADDING))
        .pb(px(8.))
        .font_family(theme.font_title.clone())
        .font_weight(theme.title_weight)
        .text_size(theme.text.h2 * theme.title_scale)
        .line_height(relative(1.1))
        .child(theme.title_case(text))
}

fn line(is_first: bool, cx: &App) -> Div {
    let line = div().flex().w_full().items_start().gap(px(GAP)).py(px(10.)).line_height(px(20.));
    if is_first { line } else { line.border_t_1().border_color(theme(cx).colors.line) }
}

fn drive_row(index: usize, drive: &Drive, cx: &App) -> impl IntoElement + use<> {
    let colors = &theme(cx).colors;
    let (text, color, state) = match drive.space {
        Some(FolderSpace::Known(space)) => {
            let sizes = [("free", &size(space.free) as &dyn std::fmt::Display), ("total", &size(space.total))];
            (tr("storage.space", &sizes), colors.text, "known")
        }
        Some(FolderSpace::NotConnected) => (t("storage.not_connected").to_owned(), colors.warn, "away"),
        Some(FolderSpace::NoAnswer) => (t("storage.no_answer").to_owned(), colors.warn, "silent"),
        None => (t("storage.asking").to_owned(), colors.text_muted, "asking"),
    };
    let folders = drive.folders.iter().map(|(library, path)| format!("{library} · {}", path.display()));
    let folders: Vec<String> = folders.collect();
    line(index == 0, cx)
        .id(("drive", index))
        .debug_selector(|| format!("drive-{index}-{state}"))
        .role(Role::ListItem)
        .aria_label(format!("{text}: {}", folders.join(", ")))
        .child(div().flex_none().pt(px(2.)).child(icon("hard-drive", px(MARK)).text_color(colors.text_muted)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).text_color(color).child(text))
                .children(folders.into_iter().map(|folder| div().text_color(colors.text_muted).child(folder))),
        )
}

/// The sum of a library, and what is in it by resolution.
fn library_block(index: usize, library: &Library, stored: &[&StoredFiles], cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let count = if library.kind == LibraryKind::Music { "storage.tracks" } else { "storage.videos" };
    let count = |files: usize| tr(count, &[("n", &number(files))]);
    let files = count(stored.iter().map(|stored| stored.files).sum());
    let bytes = size(stored.iter().map(|stored| stored.size).sum());
    let row = |name: String, files: String, size: String| {
        div()
            .flex()
            .gap(px(GAP))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(div().flex_none().child(files))
            .child(div().flex_none().w(px(SIZE)).text_right().child(size))
    };
    let parts = stored.iter().filter(|_| library.kind != LibraryKind::Music).map(|stored| {
        let name = stored.resolution.map_or(t("storage.unknown"), resolution_text);
        (name.to_owned(), number(stored.files), size(stored.size))
    });
    let parts: Vec<_> = parts.collect();
    let spoken = parts.iter().map(|(name, files, size)| format!("{name}: {files}, {size}"));
    let spoken: Vec<String> = std::iter::once(format!("{}: {files}, {bytes}", library.name)).chain(spoken).collect();
    let icon = icon(&library.icon, px(MARK)).text_color(theme.library_color(&library.color));
    line(index == 0, cx)
        .id(("library", index))
        .debug_selector(|| format!("stored-{}", library.id.0))
        .role(Role::ListItem)
        .aria_label(spoken.join(". "))
        .child(div().flex_none().pt(px(2.)).child(icon))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(row(library.name.clone(), files, bytes).font_weight(FontWeight::MEDIUM))
                .child(
                    div()
                        .text_color(theme.colors.text_muted)
                        .children(parts.into_iter().map(|(name, files, size)| row(name, files, size))),
                ),
        )
}

#[cfg(test)]
mod tests {
    use mm_app::DriveSpace;
    use mm_domain::ids::LibraryId;

    use super::*;

    #[test]
    fn folders_of_one_drive_are_one_row() {
        let library = |id, roots: &[i64]| Library {
            id: LibraryId(id),
            name: format!("Library {id}"),
            kind: LibraryKind::Movies,
            color: "red".to_owned(),
            icon: "film".to_owned(),
            roots: roots.iter().map(|id| LibraryRoot { id: RootId(*id), path: format!("/{id}").into() }).collect(),
            metadata_language: "en".to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        let (films, series) = (library(1, &[1, 2, 3]), library(2, &[4, 5, 6]));
        let on = |drive| FolderSpace::Known(DriveSpace { free: 1, total: 2, drive });
        let spaces = [
            (RootId(1), on(7)),
            (RootId(2), on(8)),
            (RootId(3), FolderSpace::NotConnected),
            (RootId(4), on(7)),
            (RootId(5), FolderSpace::NotConnected),
        ];
        let drives = drives(&[&films, &series], &spaces.into());
        let folders = |drive: &Drive| {
            drive.folders.iter().map(|(_, path)| path.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let found: Vec<_> = drives.iter().map(|drive| (drive.space, folders(drive))).collect();
        let away = Some(FolderSpace::NotConnected);
        let expected = [(Some(on(7)), "/1 /4"), (Some(on(8)), "/2"), (away, "/3"), (away, "/5"), (None, "/6")];
        assert_eq!(found, expected.map(|(space, folders)| (space, folders.to_owned())));
    }
}
