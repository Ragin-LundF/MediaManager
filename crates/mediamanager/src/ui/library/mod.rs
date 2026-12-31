//! A library: its titles as posters, spines, table or by folder, filtered by what they lack.

mod bar;
mod columns;
mod export;
mod facts;
mod filters;
mod folders;
mod letters;
mod menu;
mod navigation;
mod rows;
pub mod selection;
mod states;
mod strip;
mod table;
mod titles;
mod unassigned;
mod views;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, BorrowAppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::library::{Library, LibraryRoot};

use crate::app::actions::{
    Back, ExportList, ExtendDown, ExtendLeft, ExtendRight, ExtendUp, FolderUp, MoveDown, MoveLeft, MoveRight, MoveUp,
    Open, OpenFilter, Primary, SaveView, SelectAll, ToggleSelected,
};
use crate::app::arrange::{Arranged, Filter, arrange};
use crate::app::field::Field;
use crate::app::folders::{Place, search_start};
use crate::app::i18n::t;
use crate::app::library_data::{LibraryData, Shelf};
use crate::app::library_look::{Layout, Looks, Order};
use crate::app::listing::Listing;
use crate::app::route::Show;
use crate::app::title::Title;
use crate::ui::RAIL_WIDTH;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::FocusArea as _;
use crate::ui::widgets::shelf::{Shape, board};
pub use bar::RunBulk;
pub use facts::{albums_text, play_time, tag_problem_text};
use rows::Rows;
use selection::Selection;
pub use states::drive_notice;
pub use titles::music_caption;

/// Space around the titles, and on the right for the scroll bar and the letters.
const SIDE: f32 = 20.;
const RIGHT: f32 = 22.;

#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct LibraryView {
    library: LibraryId,
    /// Shows the artists of a library with music instead of its albums.
    of_artists: bool,
    filter: Filter,
    filter_open: bool,
    /// Narrows the artists of the filter. Made when it opens for the first time.
    artist_search: Option<(Entity<InputState>, Subscription)>,
    /// `arranged` belongs to these titles; both change together.
    titles: Arc<[Title]>,
    arranged: Arranged,
    /// `false` until the titles are sorted for the first time.
    is_arranged: bool,
    order: Order,
    /// The titles are wanted by folder. `arranged` follows a moment later.
    by_folder: bool,
    /// The open folder, kept while another layout or page is shown.
    open: Place,
    roots: Vec<LibraryRoot>,
    /// The folder that was left upwards; the cursor goes there.
    left: Option<Place>,
    /// Scroll to the cursor once the rows are laid out.
    reveals_cursor: bool,
    /// Sorts and filters on a worker. A newer one replaces it.
    arranging: Option<Task<()>>,
    /// Show the first title once the titles are arranged.
    starts_at_top: bool,
    /// Instead of the titles.
    wants_unassigned: bool,
    selection: Selection,
    /// Position on the page that the arrow keys start from. Folders come before the titles.
    cursor: usize,
    rows: Option<Rc<Rows>>,
    scroll: VirtualListScrollHandle,
    /// Of a table that is wider than the window.
    table_scroll: ScrollHandle,
    /// The header that was clicked for its menu.
    menu_column: Option<Field>,
    /// The folder that was clicked for its menu.
    menu_folder: Option<Place>,
    size_slider: Entity<SliderState>,
    /// The page has the focus until the arrow keys move to the titles.
    focus: FocusHandle,
    titles_focus: FocusHandle,
    /// The arrow keys are in use.
    shows_cursor: bool,
    _subscriptions: [Subscription; 3],
}

impl LibraryView {
    pub fn new(library: LibraryId, of_artists: bool, filter: Filter, cx: &mut Context<Self>) -> Self {
        let size_slider = cx.new(|cx| {
            SliderState::new()
                .min(Looks::MIN_COVER)
                .max(Looks::MAX_COVER)
                .step(1.)
                .default_value(cx.global::<Looks>().cover_width)
        });
        let subscriptions = [
            cx.observe_global::<LibraryData>(Self::data_changed),
            cx.observe_global::<Looks>(Self::look_changed),
            cx.subscribe(&size_slider, |_, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(width) = event {
                    cx.update_global::<Looks, _>(|looks, _| looks.cover_width = width.end());
                }
            }),
        ];
        let listing = Self::listing_of(library, of_artists, cx);
        let look = Looks::of(library, cx);
        let mut view = Self {
            library,
            of_artists,
            filter,
            filter_open: false,
            artist_search: None,
            titles: Arc::new([]),
            arranged: Arranged::default(),
            is_arranged: false,
            order: look.order(listing),
            by_folder: listing.layout(look.layout) == Layout::Folders,
            open: Place::default(),
            roots: Vec::new(),
            left: None,
            reveals_cursor: false,
            arranging: None,
            starts_at_top: false,
            wants_unassigned: false,
            selection: Selection::default(),
            cursor: 0,
            rows: None,
            scroll: VirtualListScrollHandle::new(),
            table_scroll: ScrollHandle::new(),
            menu_column: None,
            menu_folder: None,
            size_slider,
            focus: cx.focus_handle(),
            titles_focus: cx.focus_handle(),
            shows_cursor: false,
            _subscriptions: subscriptions,
        };
        view.arrange(cx);
        view
    }

    fn listing_of(library: LibraryId, of_artists: bool, cx: &App) -> Listing {
        let library = LibraryData::global(cx).library(library);
        library.map_or(Listing::Movies, |library| Listing::of(library.kind, of_artists))
    }

    pub fn listing(&self, cx: &App) -> Listing {
        Self::listing_of(self.library, self.of_artists, cx)
    }

    fn shelf<'a>(&self, cx: &'a App) -> Option<&'a Shelf> {
        let data = LibraryData::global(cx);
        if self.of_artists { data.artists(self.library) } else { data.shelf(self.library) }
    }

    /// How many titles are listed and how many of them are selected.
    #[cfg(test)]
    pub fn counts(&self) -> (usize, usize) {
        (self.arranged.shown.len(), self.selection.len())
    }

    /// Folders, titles listed one by one and all fitting ones, and the open folder.
    #[cfg(test)]
    pub fn level(&self) -> (usize, usize, usize, Place) {
        let arranged = &self.arranged;
        (self.folders().len(), arranged.shown.len(), arranged.fitting().len(), self.open.clone())
    }

    /// Replaces what the library is filtered by, and its order if `show` has one.
    pub fn show(&mut self, show: Show, cx: &mut Context<Self>) {
        if let Some(order) = show.order {
            let listing = self.listing(cx);
            Looks::change(self.library, cx, |look| look.set_order(listing, order));
        }
        let is_search = !show.text.is_empty() && show.gap.is_none() && show.criteria.is_empty();
        if self.by_folder && is_search && self.filter.text != show.text {
            self.open = search_start(&self.titles, &show.text, &self.open).0;
        }
        self.set_filter(Filter { gap: show.gap, text: show.text, criteria: show.criteria }, cx);
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.wants_unassigned) {
            cx.notify();
        }
        if self.filter != filter {
            self.filter = filter;
            self.starts_at_top = true;
            self.arrange(cx);
        }
    }

    fn data_changed(&mut self, cx: &mut Context<Self>) {
        self.wants_unassigned &= !self.unassigned(cx).is_empty();
        let current = self.shelf(cx).map(|shelf| &shelf.titles);
        // Other libraries and jobs report here as well.
        let has_new_titles = current.is_some_and(|titles| !self.is_arranged || !Arc::ptr_eq(titles, &self.titles));
        let roots = LibraryData::global(cx).library(self.library).map(|library| &library.roots);
        if has_new_titles || self.by_folder && roots.is_some_and(|roots| *roots != self.roots) {
            self.arrange(cx);
        }
        cx.notify();
    }

    fn look_changed(&mut self, cx: &mut Context<Self>) {
        let (look, listing) = (Looks::of(self.library, cx), self.listing(cx));
        let (order, by_folder) = (look.order(listing), listing.layout(look.layout) == Layout::Folders);
        if self.order != order || self.by_folder != by_folder {
            if by_folder && !self.by_folder && !self.selection.is_empty() {
                self.open_selection();
            }
            (self.order, self.by_folder) = (order, by_folder);
            self.starts_at_top = true;
            self.arrange(cx);
        }
        cx.notify();
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(titles) = self.shelf(cx).map(|shelf| Arc::clone(&shelf.titles)) else {
            return;
        };
        let roots = LibraryData::global(cx).library(self.library).map(|library| library.roots.clone());
        self.roots = roots.unwrap_or_default();
        let (filter, order) = (self.filter.clone(), self.order);
        let place = self.by_folder.then(|| (self.roots.clone(), self.open.clone()));
        self.arranging = Some(cx.spawn(async move |view, cx| {
            let arranged = cx.background_spawn(async move {
                let arranged = arrange(&titles, &filter, order);
                let arranged = match place {
                    Some((roots, open)) => arranged.in_folder(&titles, &filter, order.by, &roots, &open),
                    None => arranged,
                };
                (arranged, titles)
            });
            let arranged = arranged.await;
            // The view is gone when its library was removed.
            let _ = view.update(cx, |view, cx| view.arranged(arranged, cx));
        }));
    }

    fn arranged(&mut self, (arranged, titles): (Arranged, Arc<[Title]>), cx: &mut Context<Self>) {
        (self.arranged, self.titles) = (arranged, titles);
        self.is_arranged = true;
        self.rows = None;
        if std::mem::take(&mut self.starts_at_top) {
            self.cursor = 0;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        if let Some(level) = &self.arranged.level {
            self.open = level.open.clone();
            if let Some(left) = self.left.take() {
                self.cursor = level.folders.iter().position(|folder| folder.place == left).unwrap_or(0);
                self.reveals_cursor = true;
            }
        }
        self.cursor = self.cursor.min(self.place_count().saturating_sub(1));
        let mut selection = std::mem::take(&mut self.selection);
        selection.keep(self.fitting_titles().map(Title::item));
        self.selection = selection;
        cx.notify();
    }

    /// The title at a position on the page, `None` for a folder.
    fn title(&self, position: usize) -> Option<&Title> {
        let listed = position.checked_sub(self.folders().len())?;
        self.arranged.shown.get(listed).map(|index| &self.titles[*index])
    }

    /// Folders and titles on the page.
    fn place_count(&self) -> usize {
        self.folders().len() + self.arranged.shown.len()
    }

    fn shown_titles(&self) -> impl ExactSizeIterator<Item = &Title> {
        self.arranged.shown.iter().map(|index| &self.titles[*index])
    }

    /// Also those in the folders on the page.
    fn fitting_titles(&self) -> impl ExactSizeIterator<Item = &Title> {
        self.arranged.fitting().iter().map(|index| &self.titles[*index])
    }

    /// What is on the page. A change to or from the folders waits until the titles are arranged for it.
    fn layout(&self, cx: &App) -> Layout {
        match self.listing(cx).layout(Looks::of(self.library, cx).layout) {
            _ if self.arranged.level.is_some() => Layout::Folders,
            Layout::Folders => Layout::Posters,
            layout => layout,
        }
    }

    /// Lays the rows out anew after a change of width, look or titles, and keeps the top title in place.
    fn lay_out(&mut self, window: &Window, cx: &App) -> Rc<Rows> {
        let (layout, cover_width) = (self.layout(cx), cx.global::<Looks>().cover_width);
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * SIDE - RIGHT;
        let shape = Shape::of(self.listing(cx), window);
        if let Some(rows) = self.rows.as_ref().filter(|rows| rows.fit(layout, width, cover_width, shape)) {
            return Rc::clone(rows);
        }
        let level = self.arranged.level.as_ref();
        let rows = Rc::new(Rows::new(self.shown_titles(), level, layout, width, cover_width, shape));
        let top = self.rows.as_ref().and_then(|old| old.title_at(-self.scroll.base_handle().offset().y));
        if let Some(top) = top.filter(|top| *top > 0) {
            self.scroll.scroll_to_item(rows.row_of(top), ScrollStrategy::Top);
        }
        if std::mem::take(&mut self.reveals_cursor) {
            self.scroll.scroll_to_item(rows.row_of(self.cursor), ScrollStrategy::Center);
        }
        self.rows = Some(Rc::clone(&rows));
        rows
    }

    fn content(&mut self, library: &Library, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.lists_unassigned(cx) {
            return self.unassigned_list(library, cx);
        }
        if self.place_count() == 0 || self.shelf(cx).is_none() {
            return self.nothing(library, cx);
        }
        let rows = self.lay_out(window, cx);
        let layout = rows.layout;
        let sizes = Rc::clone(&rows.sizes);
        let color = theme(cx).library_color(&library.color);
        let columns = Rc::new(Looks::columns(self.library, self.listing(cx), cx));
        let list = v_virtual_list(cx.entity(), "titles", sizes, {
            let columns = Rc::clone(&columns);
            move |view, range, window, cx| {
                range
                    .map(|row| match layout {
                        Layout::Folders if rows.ranges[row].start < view.folders().len() => {
                            view.folder_row(&rows, row, cx)
                        }
                        Layout::Posters | Layout::Folders => view.poster_row(&rows, row, color, window, cx),
                        Layout::Shelf => view.shelf_row(&rows, row, color, window, cx),
                        Layout::Table => view.table_row(row, &columns, cx),
                    })
                    .collect::<Vec<AnyElement>>()
            }
        })
        .track_scroll(&self.scroll);
        let body = if layout == Layout::Table {
            div()
                .id("table")
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.table_scroll)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .h_full()
                        .w_full()
                        .min_w(px(table::min_width(&columns)))
                        .child(self.table_header(&columns, cx))
                        .child(div().flex_1().min_h_0().child(list)),
                )
                .into_any_element()
        } else {
            div().flex_1().min_h_0().child(list).into_any_element()
        };
        let page = div()
            .focus_area("titles", t("shell.titles"), &self.titles_focus)
            .debug_selector(|| "titles".into())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .key_context("Titles")
            .capture_any_mouse_down(cx.listener(|view, _, _, _| (view.menu_column, view.menu_folder) = (None, None)))
            .child(body)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(layout == Layout::Table, |bar| bar.top(px(crate::ui::widgets::ROW_HEIGHT)))
                    .child(Scrollbar::vertical(&self.scroll)),
            )
            .children(self.letters(cx));
        let view = cx.entity();
        page.context_menu(move |menu, _, cx| menu::fill(menu, &view, cx)).into_any_element()
    }
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(library) = LibraryData::global(cx).library(self.library).cloned() else {
            return div().size_full().into_any_element();
        };
        self.shows_cursor = self.titles_focus.is_focused(window);
        let is_music = self.listing(cx).is_music();
        let is_table = self.layout(cx) == Layout::Table;
        let lists_unassigned = self.lists_unassigned(cx);
        div()
            .focus_area("library-page", library.name.clone(), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|view, _: &OpenFilter, window, cx| view.open_filter(true, window, cx)))
            .on_action(cx.listener(|view, _: &Back, _, cx| view.back(cx)))
            // Saved views and lists are for movies and series.
            .when(!is_music, |page| {
                page.on_action(cx.listener(|view, _: &SaveView, window, cx| view.name_view(None, window, cx)))
                    .on_action(cx.listener(|_, _: &ExportList, window, cx| export::open(&cx.entity(), window, cx)))
            })
            // They mean titles that nobody sees then.
            .when(!lists_unassigned, |page| {
                page.on_action(cx.listener(|view, _: &MoveLeft, window, cx| view.step(-1, 0, false, window, cx)))
                    .on_action(cx.listener(|view, _: &MoveRight, window, cx| view.step(1, 0, false, window, cx)))
                    .on_action(cx.listener(|view, _: &MoveUp, window, cx| view.step(0, -1, false, window, cx)))
                    .on_action(cx.listener(|view, _: &MoveDown, window, cx| view.step(0, 1, false, window, cx)))
                    .on_action(cx.listener(|view, _: &ExtendLeft, window, cx| view.step(-1, 0, true, window, cx)))
                    .on_action(cx.listener(|view, _: &ExtendRight, window, cx| view.step(1, 0, true, window, cx)))
                    .on_action(cx.listener(|view, _: &ExtendUp, window, cx| view.step(0, -1, true, window, cx)))
                    .on_action(cx.listener(|view, _: &ExtendDown, window, cx| view.step(0, 1, true, window, cx)))
                    .on_action(cx.listener(|view, _: &FolderUp, window, cx| view.folder_up(window, cx)))
                    .on_action(cx.listener(|view, _: &Open, window, cx| view.open(window, cx)))
                    .on_action(cx.listener(|view, _: &ToggleSelected, _, cx| view.toggle(view.cursor, cx)))
                    .on_action(cx.listener(|view, _: &SelectAll, _, cx| view.select_all(cx)))
                    .on_action(
                        cx.listener(|view, bulk: &RunBulk, window, cx| view.run_from_palette(bulk.0, window, cx)),
                    )
                    .on_action(cx.listener(|view, _: &Primary, window, cx| view.primary(window, cx)))
            })
            .children(states::drive_notice(self.library, cx))
            .child(self.strip(window, cx))
            .children(if lists_unassigned { None } else { self.chosen_filters(cx) })
            .children(if lists_unassigned { None } else { self.path_line(&library, cx) })
            .when(is_table && !lists_unassigned && !self.arranged.shown.is_empty(), |page| page.child(board(cx)))
            .child(self.content(&library, window, cx))
            .children(if lists_unassigned { None } else { self.bar(window, cx) })
            .into_any_element()
    }
}

/// Where the titles start.
fn side() -> Pixels {
    px(SIDE)
}
