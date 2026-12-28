//! The content of the main window: title bar, rail and the current page.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyView, App, AppContext as _, BorrowAppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div,
};
use mm_domain::ids::{ItemRef, LibraryId};

use super::{Page, palette, rail, title_bar};
use crate::app::actions::{
    Back, Go, LargerCovers, NextLayout, OpenLibrary, OpenPalette, ShowHistory, ShowMatch, ShowPosters, ShowRename,
    ShowSets, ShowShelf, ShowTable, SmallerCovers, ToggleActivity,
};
use crate::app::arrange::Filter;
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, LibraryLook};
use crate::app::route::Route;
use crate::ui::library::LibraryView;
use crate::ui::theme::theme;
use crate::ui::{artwork, firstrun, movie, rename, scrape, sets, tv};

/// Points that one key press changes the covers by.
const COVER_STEP: f32 = 16.;

pub struct Workspace {
    route: Route,
    page: Page,
    /// The pages below the current one. They live on, so `Back` finds them as they were.
    history: Vec<(Route, Page)>,
    /// Kept while the app runs, with their filter and scroll position.
    libraries: HashMap<LibraryId, Entity<LibraryView>>,
    /// The library that the page belongs to.
    pub(super) library: Option<LibraryId>,
    pub(super) activity_open: bool,
    _subscriptions: [Subscription; 2],
}

impl Workspace {
    pub fn new(route: Route, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut libraries = HashMap::new();
        let page = build_page(&route, &mut libraries, window, cx);
        page.focus.focus(window, cx);
        let subscriptions = [
            cx.observe_global::<LibraryData>(|_, cx| cx.notify()),
            // Without a focus no shortcut of the page works.
            cx.on_focus_lost(window, |workspace, window, cx| workspace.page.focus.focus(window, cx)),
        ];
        let library =
            library_of(&route, cx).or_else(|| LibraryData::global(cx).libraries().first().map(|first| first.id));
        Self {
            route,
            page,
            history: Vec::new(),
            libraries,
            library,
            activity_open: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    pub fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        let page = build_page(&route, &mut self.libraries, window, cx);
        let old_route = std::mem::replace(&mut self.route, route);
        let old_page = std::mem::replace(&mut self.page, page);
        if matches!(self.route, Route::Library { .. }) {
            self.history.clear();
        } else if self.route != old_route {
            self.history.push((old_route, old_page));
        }
        self.arrived(window, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((route, page)) = self.history.pop() {
            (self.route, self.page) = (route, page);
            self.arrived(window, cx);
        } else if let Some(library) =
            self.library.filter(|_| !matches!(self.route, Route::Library { .. } | Route::FirstRun))
        {
            self.go(Route::library(library), window, cx);
        }
    }

    fn arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.library = library_of(&self.route, cx).or(self.library);
        self.activity_open = false;
        self.focus_page(window, cx);
        cx.notify();
    }

    pub(super) fn focus_page(&self, window: &mut Window, cx: &mut App) {
        self.page.focus.focus(window, cx);
    }

    /// Shows another page of the current library.
    fn go_in_library(&mut self, route: fn(LibraryId) -> Route, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(library) = self.library {
            self.go(route(library), window, cx);
        }
    }

    pub(crate) fn set_activity_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.activity_open = open;
        if !open {
            self.focus_page(window, cx);
        }
        cx.notify();
    }
}

fn library_of(route: &Route, cx: &App) -> Option<LibraryId> {
    let item = match route {
        Route::Library { id, .. } | Route::Sets(id) | Route::Match(id) | Route::Rename(id) => return Some(*id),
        Route::Movie(id) => ItemRef::Movie(*id),
        Route::Show(id) => ItemRef::Show(*id),
        Route::Edit(item) | Route::Artwork(item, _) => *item,
        Route::RenameHistory | Route::FirstRun => return None,
    };
    LibraryData::global(cx).find(item).map(|(library, _)| library)
}

/// The one place that knows which feature shows a route.
fn build_page(
    route: &Route,
    libraries: &mut HashMap<LibraryId, Entity<LibraryView>>,
    window: &mut Window,
    cx: &mut App,
) -> Page {
    match route {
        Route::Library { id, show } => {
            let view = libraries
                .entry(*id)
                .or_insert_with(|| cx.new(|cx| LibraryView::new(*id, Filter::default(), cx)))
                .clone();
            if let Some(show) = show {
                view.update(cx, |view, cx| view.show(show.clone(), cx));
            }
            Page::new(&view, cx)
        }
        Route::Movie(id) => movie::page(*id, window, cx),
        Route::Show(id) => tv::page(*id, window, cx),
        Route::Sets(library) => sets::page(*library, window, cx),
        Route::Match(library) => scrape::page(*library, window, cx),
        Route::Edit(ItemRef::Movie(id)) => movie::edit_page(*id, window, cx),
        Route::Edit(item) => tv::edit_page(*item, window, cx),
        Route::Artwork(item, kind) => artwork::page(*item, *kind, window, cx),
        Route::Rename(library) => rename::page(*library, window, cx),
        Route::RenameHistory => rename::history_page(window, cx),
        Route::FirstRun => firstrun::page(window, cx),
    }
}

fn set_look(cx: &mut App, change: impl FnOnce(&mut LibraryLook)) {
    cx.update_global::<LibraryLook, _>(|look, _| change(look));
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let page = div()
            .key_context("Page")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(AnyView::clone(&self.page.view));
        let bare = self.route == Route::FirstRun;
        div()
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.colors.bg)
            .text_color(theme.colors.text)
            .font_family(theme.font_ui.clone())
            .text_size(theme.text.body)
            .on_action(cx.listener(|workspace, action: &Go, window, cx| workspace.go(action.0.clone(), window, cx)))
            .on_action(cx.listener(|workspace, _: &Back, window, cx| workspace.back(window, cx)))
            .on_action(cx.listener(|workspace, action: &OpenLibrary, window, cx| {
                if let Some(library) = LibraryData::global(cx).libraries().get(action.0) {
                    workspace.go(Route::library(library.id), window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &OpenPalette, window, cx| palette::open(cx.entity(), window, cx)))
            .on_action(cx.listener(|workspace, _: &ToggleActivity, window, cx| {
                workspace.set_activity_open(!workspace.activity_open, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowSets, window, cx| {
                workspace.go_in_library(Route::Sets, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowMatch, window, cx| {
                workspace.go_in_library(Route::Match, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowRename, window, cx| {
                workspace.go_in_library(Route::Rename, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowHistory, window, cx| {
                workspace.go(Route::RenameHistory, window, cx);
            }))
            .on_action(|_: &NextLayout, _, cx| set_look(cx, LibraryLook::next_layout))
            .on_action(|_: &ShowPosters, _, cx| set_look(cx, |look| look.layout = Layout::Posters))
            .on_action(|_: &ShowShelf, _, cx| set_look(cx, |look| look.layout = Layout::Shelf))
            .on_action(|_: &ShowTable, _, cx| set_look(cx, |look| look.layout = Layout::Table))
            .on_action(|_: &LargerCovers, _, cx| set_look(cx, |look| look.resize(COVER_STEP)))
            .on_action(|_: &SmallerCovers, _, cx| set_look(cx, |look| look.resize(-COVER_STEP)))
            .child(title_bar::title_bar(self, bare, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!bare, |row| row.child(rail::rail(self.library, window, cx)))
                    .child(page),
            )
    }
}
