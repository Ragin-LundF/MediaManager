//! The titles by folder: the way to the open folder, the folders in it, and moving between them.

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_app::ScanFolder;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::Library;

use super::facts::albums_text;
use super::rows::{Rows, WALL_TOP};
use super::{LibraryView, side};
use crate::app::commands::Command;
use crate::app::folders::{Folder, Place};
use crate::app::i18n::{number, t, tr};
use crate::app::title::Title;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, focus_ring, icon};

impl LibraryView {
    /// `None` when the titles are not shown by folder.
    pub fn open_folder(&self) -> Option<&Place> {
        self.by_folder.then_some(&self.open)
    }

    pub(super) fn folders(&self) -> &[Folder] {
        self.arranged.level.as_ref().map_or(&[], |level| &level.folders)
    }

    pub(super) fn open_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.open = place;
        self.starts_at_top = true;
        self.arrange(cx);
    }

    pub(super) fn folder_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.open_folder().map_or_default(|open| open.path(&self.roots));
        let [.., above, _] = &path[..] else { return cx.propagate() };
        self.go_up_to(above, window, cx);
    }

    /// Opens a folder above the open one, with the cursor on the way back.
    fn go_up_to(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        self.left = self.open.path(&self.roots).into_iter().skip_while(|above| above != place).nth(1);
        // Shows the cursor.
        self.titles_focus.focus(window, cx);
        self.open_place(place.clone(), cx);
    }

    /// Goes up as far as needed to have all selected titles in the open folder.
    pub(super) fn open_selection(&mut self) {
        let selected: Vec<_> =
            self.fitting_titles().filter(|title| self.selection.contains(title.item())).map(Title::home).collect();
        let holds_all = |place: &Place| selected.iter().all(|home| place.holds(home.root, &home.folder));
        let above = self.open.path(&self.roots).into_iter().rev().find(holds_all);
        self.open = above.unwrap_or_default();
    }

    /// Adds the titles of a folder to the selection, or takes them out when it has them all.
    fn toggle_folder(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(folder) = self.folders().get(position) else { return };
        let items: Vec<ItemRef> = folder.titles.iter().map(|index| self.titles[*index].item()).collect();
        self.selection.toggle_all(&items);
        self.cursor = position;
        cx.notify();
    }

    /// Reads a folder on the page again with everything below it.
    pub(super) fn scan_of(&self, place: &Place) -> Option<(LibraryId, Command)> {
        let root = self.roots.iter().find(|root| Some(root.id) == place.root)?;
        let is_root = place.folder.as_os_str().is_empty();
        let path = if is_root { root.path.clone() } else { root.path.join(&place.folder) };
        Some((self.library, Command::ScanFolders(self.library, vec![ScanFolder { path, is_loose: false }])))
    }

    /// Selects the titles that fit the filter, at any depth.
    pub(super) fn select_folder(&mut self, place: &Place, cx: &mut Context<Self>) {
        let Some(folder) = self.folders().iter().find(|folder| folder.place == *place) else { return };
        let items: Vec<ItemRef> = folder.titles.iter().map(|index| self.titles[*index].item()).collect();
        self.selection.set(items);
        cx.notify();
    }

    /// The way back up, above the titles.
    pub(super) fn path_line(&self, library: &Library, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let level = self.arranged.level.as_ref()?;
        let path = level.open.path(&library.roots);
        let last = path.len().saturating_sub(1);
        let parts = path.into_iter().enumerate().map(|(index, place)| {
            let name = place.name(&library.roots).filter(|_| index > 0).unwrap_or_else(|| library.name.clone());
            let part = div().flex().flex_none().items_center().gap(px(2.));
            let part = part.when(index > 0, |part| part.child(icon("chevron-right", px(14.))));
            if index == last {
                part.child(div().px(px(8.)).font_weight(FontWeight::SEMIBOLD).child(name))
            } else {
                part.debug_selector(|| format!("folder-path-{index}")).child(
                    PushButton::new(("folder-path", index), name)
                        .quiet()
                        .on_click(cx.listener(move |view, _, window, cx| view.go_up_to(&place, window, cx))),
                )
            }
        });
        Some(
            div()
                .id("folder-path")
                .debug_selector(|| "folder-path".into())
                .role(Role::Navigation)
                .aria_label(t("folders.path"))
                .flex()
                .flex_none()
                .items_center()
                .h(px(34.))
                .px(px(12.))
                .overflow_x_scroll()
                .children(parts),
        )
    }

    pub(super) fn folder_row(&self, rows: &Rows, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let is_music = self.listing(cx).is_music();
        let folders = rows.ranges[row].clone().filter_map(|position| Some((position, self.folders().get(position)?)));
        let folders = folders.map(|(position, folder)| {
            let selected = if self.selection.is_empty() {
                0
            } else {
                let items = folder.titles.iter().map(|index| Title::item(&self.titles[*index]));
                items.filter(|item| self.selection.contains(*item)).count()
            };
            let count = match folder.titles.len() {
                all if selected > 0 => tr("folders.selected", &[("a", &number(selected)), ("b", &number(all))]),
                all if is_music => albums_text(u32::try_from(all).unwrap_or(u32::MAX)),
                1 => t("folders.count_one").to_owned(),
                all => tr("folders.count", &[("n", &number(all))]),
            };
            let is_root = folder.place.folder.as_os_str().is_empty();
            let name = div().overflow_hidden().whitespace_nowrap().font_weight(FontWeight::SEMIBOLD);
            // The end of a path says more than its start.
            let name = if is_root { name.text_ellipsis_start() } else { name.text_ellipsis() };
            let (place, for_menu) = (folder.place.clone(), folder.place.clone());
            div()
                .debug_selector(|| format!("folder-{position}"))
                .flex_none()
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |view, _, _, _| view.menu_folder = Some(for_menu.clone())),
                )
                .child(
                    Button::new(("folder", position))
                        // Like the covers: the arrow keys go through them.
                        .focusable(false)
                        .accessibility_label(format!("{}, {count}", folder.name))
                        .w(px(rows.folder_width))
                        .h(px(56.))
                        .px(px(12.))
                        .gap(px(10.))
                        .rounded(theme.radius_control)
                        .border_1()
                        .border_color(if selected > 0 { theme.colors.accent } else { theme.colors.line_strong })
                        .bg(theme.colors.surface)
                        .hover(|style| style.bg(theme.colors.hover))
                        .when(self.shows_cursor && self.cursor == position, |button| button.shadow(focus_ring(&theme)))
                        .child(icon(if is_root { "hard-drive" } else { "folder" }, px(20.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(relative(1.35))
                                .child(name.child(folder.name.clone()))
                                .child(
                                    div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(count),
                                ),
                        )
                        .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                            // As on the titles. A range over folders would say little, so Shift adds one as well.
                            if event.modifiers().platform || event.modifiers().shift {
                                view.toggle_folder(position, cx);
                            } else {
                                view.open_place(place.clone(), cx);
                            }
                        })),
                )
        });
        div()
            .flex()
            .gap(px(20.))
            .px(side())
            .when(row == 0, |line| line.pt(px(WALL_TOP)))
            .children(folders.collect::<Vec<_>>())
            .into_any_element()
    }
}
