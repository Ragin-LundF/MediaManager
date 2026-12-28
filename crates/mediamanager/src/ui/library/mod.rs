//! A library: its titles as posters, spines or table, filtered by what they lack.

mod bar;
mod rows;
mod strip;
mod table;
mod titles;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, BorrowAppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Pixels, Render, ScrollStrategy, Styled as _,
    Subscription, Window, div, px,
};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::Library;

use crate::app::actions::{Back, Go, MoveDown, MoveLeft, MoveRight, MoveUp, Open, Primary, SelectAll, ToggleSelected};
use crate::app::arrange::{Filter, arrange};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, LibraryLook};
use crate::app::route::{Route, Show};
use crate::app::title::{Gap, Title};
use crate::ui::RAIL_WIDTH;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::shelf::board;
use crate::ui::widgets::{empty, toast};
use rows::Rows;

/// Space around the titles, and on the right for the scroll bar and the letters.
const SIDE: f32 = 20.;
const RIGHT: f32 = 22.;

pub struct LibraryView {
    library: LibraryId,
    filter: Filter,
    titles: Arc<[Title]>,
    /// Indices into `titles`, as filtered and sorted.
    shown: Vec<usize>,
    selected: HashSet<ItemRef>,
    /// Position in `shown` that the arrow keys start from.
    cursor: usize,
    rows: Option<Rc<Rows>>,
    scroll: VirtualListScrollHandle,
    size_slider: Entity<SliderState>,
    /// The page has the focus until the arrow keys move to the titles.
    focus: FocusHandle,
    titles_focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl LibraryView {
    pub fn new(library: LibraryId, filter: Filter, cx: &mut Context<Self>) -> Self {
        let size_slider = cx.new(|cx| {
            SliderState::new()
                .min(LibraryLook::MIN_COVER)
                .max(LibraryLook::MAX_COVER)
                .step(1.)
                .default_value(cx.global::<LibraryLook>().cover_width)
        });
        let subscriptions = [
            cx.observe_global::<LibraryData>(Self::load),
            cx.observe_global::<LibraryLook>(|_, cx| cx.notify()),
            cx.subscribe(&size_slider, |_, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(width) = event {
                    cx.update_global::<LibraryLook, _>(|look, _| look.cover_width = width.end());
                }
            }),
        ];
        let mut view = Self {
            library,
            filter,
            titles: Arc::new([]),
            shown: Vec::new(),
            selected: HashSet::new(),
            cursor: 0,
            rows: None,
            scroll: VirtualListScrollHandle::new(),
            size_slider,
            focus: cx.focus_handle(),
            titles_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.load(cx);
        view
    }

    /// Replaces what the library is filtered by.
    pub fn show(&mut self, show: Show, cx: &mut Context<Self>) {
        self.set_filter(Filter { gap: show.gap, text: show.text, ..self.filter.clone() }, cx);
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.arrange(cx);
            self.cursor = 0;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.titles = LibraryData::global(cx)
            .shelf(self.library)
            .map_or_else(|| Arc::from([]), |shelf| Arc::clone(&shelf.titles));
        let known: HashSet<ItemRef> = self.titles.iter().map(Title::item).collect();
        self.selected.retain(|item| known.contains(item));
        self.arrange(cx);
    }

    /// shortcut: runs on the UI thread, 5,000 titles take about 3 ms; move it to a worker for libraries above 50,000.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.shown = arrange(&self.titles, &self.filter);
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
        self.rows = None;
        cx.notify();
    }

    fn title(&self, position: usize) -> Option<&Title> {
        self.shown.get(position).map(|index| &self.titles[*index])
    }

    /// Lays the rows out anew after a change of width, look or titles, and keeps the top title in place.
    fn lay_out(&mut self, window: &Window, cx: &App) -> Rc<Rows> {
        let look = *cx.global::<LibraryLook>();
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * SIDE - RIGHT;
        #[expect(clippy::float_cmp, reason = "any change counts")]
        if let Some(rows) = self.rows.as_ref().filter(|rows| rows.look == look && rows.width == width) {
            return Rc::clone(rows);
        }
        let titles = self.shown.iter().map(|index| &self.titles[*index]);
        let rows = Rc::new(Rows::new(titles, width, look));
        let top = self.rows.as_ref().and_then(|old| old.title_at(-self.scroll.base_handle().offset().y));
        if let Some(top) = top.filter(|top| *top > 0) {
            self.scroll.scroll_to_item(rows.row_of(top), ScrollStrategy::Top);
        }
        self.rows = Some(Rc::clone(&rows));
        rows
    }

    fn move_cursor(&mut self, step: impl FnOnce(&Rows, usize) -> usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rows) = self.rows.clone().filter(|rows| !rows.ranges.is_empty()) else { return };
        // The first key press shows where the cursor is.
        if self.titles_focus.is_focused(window) {
            self.cursor = step(&rows, self.cursor).min(self.shown.len() - 1);
        }
        self.titles_focus.focus(window, cx);
        self.scroll.scroll_to_item(rows.row_of(self.cursor), ScrollStrategy::Nearest);
        cx.notify();
    }

    fn click(&mut self, position: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if modifiers.shift {
            let range = self.cursor.min(position)..=self.cursor.max(position);
            let items: Vec<ItemRef> = range.filter_map(|position| Some(self.title(position)?.item())).collect();
            self.selected.extend(items);
        } else if modifiers.platform || !self.selected.is_empty() {
            self.toggle(position);
        } else {
            self.cursor = position;
            self.open(window, cx);
            return;
        }
        self.cursor = position;
        cx.notify();
    }

    fn toggle(&mut self, position: usize) {
        let Some(item) = self.title(position).map(Title::item) else { return };
        if !self.selected.remove(&item) {
            self.selected.insert(item);
        }
    }

    fn open(&self, window: &mut Window, cx: &mut App) {
        let Some(title) = self.title(self.cursor) else { return };
        let route = match title.item() {
            _ if title.has(Gap::Match) => Route::Match(self.library),
            ItemRef::Movie(id) => Route::Movie(id),
            ItemRef::Show(id) => Route::Show(id),
            _ => return,
        };
        window.dispatch_action(Box::new(Go(route)), cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.selected.clear();
            cx.notify();
        } else if self.filter.gap.is_some() || !self.filter.text.is_empty() {
            self.show(Show::default(), cx);
        } else {
            cx.propagate();
        }
    }

    fn primary(&self, window: &mut Window, cx: &mut App) {
        if !self.selected.is_empty() {
            window.dispatch_action(Box::new(Go(Route::Match(self.library))), cx);
            return;
        }
        let Some(gap) = self.filter.gap.filter(|_| !self.shown.is_empty()) else { return };
        match gap {
            Gap::Match => window.dispatch_action(Box::new(Go(Route::Match(self.library))), cx),
            Gap::Name => window.dispatch_action(Box::new(Go(Route::Rename(self.library))), cx),
            // B14: start the job.
            _ => toast(tr("fix.started", &[("what", &bar::fix_button(gap, self.shown.len()))]), window, cx),
        }
    }

    fn content(&mut self, library: &Library, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.shown.is_empty() {
            return self.nothing(library, cx);
        }
        let rows = self.lay_out(window, cx);
        let layout = rows.look.layout;
        let sizes = Rc::clone(&rows.sizes);
        let color = theme(cx).library_color(&library.color);
        let list = v_virtual_list(cx.entity(), "titles", sizes, move |view, range, window, cx| {
            range
                .map(|row| match layout {
                    Layout::Posters => view.poster_row(&rows, row, color, window, cx),
                    Layout::Shelf => view.shelf_row(&rows, row, color, window, cx),
                    Layout::Table => view.table_row(row, cx),
                })
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.scroll);
        div()
            .debug_selector(|| "titles".into())
            .relative()
            .flex_1()
            .min_h_0()
            .key_context("Titles")
            .track_focus(&self.titles_focus)
            .child(list)
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
            .into_any_element()
    }

    fn nothing(&self, library: &Library, cx: &mut Context<Self>) -> AnyElement {
        let show_all = PushButton::new("show-all", t("library.show_all"))
            .on_click(cx.listener(|view, _, _, cx| view.show(Show::default(), cx)))
            .into_any_element();
        let name: &str = &library.name;
        if LibraryData::global(cx).shelf(self.library).is_none() {
            empty(t("library.loading"), "", true, Vec::new(), cx).into_any_element()
        } else if self.titles.is_empty() {
            empty(t("library.empty"), t("library.empty_text"), true, Vec::new(), cx).into_any_element()
        } else if self.filter.text.is_empty() {
            let text = tr("library.no_gaps_text", &[("name", &name)]);
            empty(t("library.no_gaps"), &text, false, vec![show_all], cx).into_any_element()
        } else {
            let text = tr("library.none_fits_text", &[("name", &name), ("q", &self.filter.text)]);
            empty(t("library.none_fits"), &text, false, vec![show_all], cx).into_any_element()
        }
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
            return div().size_full();
        };
        let is_table = cx.global::<LibraryLook>().layout == Layout::Table;
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|view, _: &MoveLeft, window, cx| {
                view.move_cursor(|_, position| position.saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(|view, _: &MoveRight, window, cx| {
                view.move_cursor(|_, position| position + 1, window, cx);
            }))
            .on_action(cx.listener(|view, _: &MoveUp, window, cx| {
                view.move_cursor(|rows, position| rows.step(position, -1), window, cx);
            }))
            .on_action(cx.listener(|view, _: &MoveDown, window, cx| {
                view.move_cursor(|rows, position| rows.step(position, 1), window, cx);
            }))
            .on_action(cx.listener(|view, _: &Open, window, cx| view.open(window, cx)))
            .on_action(cx.listener(|view, _: &ToggleSelected, _, cx| {
                view.toggle(view.cursor);
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &SelectAll, _, cx| {
                view.selected = view.shown.iter().map(|index| view.titles[*index].item()).collect();
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &Primary, window, cx| view.primary(window, cx)))
            .on_action(cx.listener(|view, _: &Back, _, cx| view.back(cx)))
            .child(self.strip(&library, window, cx))
            .when(is_table && !self.shown.is_empty(), |page| {
                page.child(board(cx)).child(self.table_header(&library, cx))
            })
            .child(self.content(&library, window, cx))
            .children(self.bar(cx))
    }
}

/// Where the titles start.
fn side() -> Pixels {
    px(SIDE)
}
