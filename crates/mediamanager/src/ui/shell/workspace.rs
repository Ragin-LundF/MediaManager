//! The content of the main window: title bar, rail and the current page.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyView, App, AppContext as _, BorrowAppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, px,
};
use mm_domain::ids::{ArtistId, ItemRef, LibraryId};
use mm_domain::library::LibraryKind;

use super::{Page, palette, rail, title_bar};
use crate::app::actions::{
    AddLibrary, Back, CheckVideos, CloseWindow, Go, LargerCovers, NextLayout, OpenLibrary, OpenPalette, Quit,
    ScanLibrary, ShowDuplicates, ShowFolders, ShowHistory, ShowLog, ShowMatch, ShowPosters, ShowRename, ShowSets,
    ShowShelf, ShowStorage, ShowTable, SmallerCovers, ToggleActivity, UpdateRatings,
};
use crate::app::add_library;
use crate::app::arrange::Filter;
use crate::app::backend::Backend;
use crate::app::commands::{self, Command};
use crate::app::folders::Place;
use crate::app::i18n::{moment, tr};
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, Looks};
use crate::app::listing::Listing;
use crate::app::route::Route;
use crate::ui::library::LibraryView;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::toast_problem;
use crate::ui::{artwork, cleanup, firstrun, log, movie, music, rename, scrape, sets, storage, tv, versions};

/// The second part: of its artists instead of its titles.
type LibraryViews = HashMap<(LibraryId, bool), Entity<LibraryView>>;

/// Points that one key press changes the covers by.
const COVER_STEP: f32 = 16.;

pub struct Workspace {
    route: Route,
    page: Page,
    /// The pages below the current one. They live on, so `Back` finds them as they were.
    history: Vec<(Route, Page)>,
    /// Kept while the app runs, with their filter and scroll position.
    libraries: LibraryViews,
    /// The library that the page belongs to.
    pub(super) library: Option<LibraryId>,
    pub(super) activity_open: bool,
    _subscriptions: [Subscription; 2],
}

impl Workspace {
    pub fn new(route: Route, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut libraries = HashMap::new();
        let page = build_page(&route, None, &mut libraries, window, cx);
        page.focus.focus(window, cx);
        let subscriptions = [
            cx.observe_global_in::<LibraryData>(window, Self::data_changed),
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

    fn data_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = LibraryData::global(cx);
        let exists = |id: &LibraryId| data.library(*id).is_some();
        if self.library.is_some_and(|id| !exists(&id)) {
            let home = data.libraries().first().map_or(Route::FirstRun, |first| Route::library(first.id));
            self.library = None;
            self.libraries.retain(|(id, _), _| LibraryData::global(cx).library(*id).is_some());
            self.show(home, window, cx);
        }
        cx.notify();
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    /// The folder that the library has open, also while another page is on screen.
    pub(super) fn open_folder<'a>(&self, library: LibraryId, cx: &'a App) -> Option<&'a Place> {
        self.libraries.get(&(library, false))?.read(cx).open_folder()
    }

    /// The library on screen, unless another page is.
    pub(super) fn library_page(&self) -> Option<&Entity<LibraryView>> {
        match &self.route {
            Route::Library { id, .. } => self.libraries.get(&(*id, false)),
            Route::Artists(id) => self.libraries.get(&(*id, true)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn library_view(&self, library: LibraryId) -> &Entity<LibraryView> {
        &self.libraries[&(library, false)]
    }

    #[cfg(test)]
    pub fn artists_view(&self, library: LibraryId) -> &Entity<LibraryView> {
        &self.libraries[&(library, true)]
    }

    pub fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reason) = commands::read_only(cx).filter(|_| route.is_for_changes()) {
            return toast_problem(reason, window, cx);
        }
        // Whatever else changes titles knows movies and series only.
        let is_music =
            |id| LibraryData::global(cx).library(id).is_some_and(|library| library.kind == LibraryKind::Music);
        let is_for_others = route.is_for_changes()
            && !matches!(
                route,
                Route::Match(..) | Route::Edit(_) | Route::Artwork(..) | Route::Rename(..) | Route::WriteTags(..)
            )
            || matches!(route, Route::Sets(_) | Route::Set(..));
        if is_for_others && library_of(&route, cx).is_some_and(is_music) {
            return;
        }
        let next = route.clone();
        let go_on = move |workspace: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            workspace.show(next.clone(), window, cx);
        };
        if self.may_leave(go_on, window, cx) {
            self.show(route, window, cx);
        }
    }

    /// Whether the page lets go. If it has to ask first, `go_on` runs when the answer allows it.
    fn may_leave(
        &self,
        go_on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(guard) = self.page.guard.clone() else { return true };
        let workspace = cx.entity().downgrade();
        let go_on = move |window: &mut Window, cx: &mut App| {
            let _ = workspace.update(cx, |workspace, cx| go_on(workspace, window, cx));
        };
        guard(Rc::new(go_on), window, cx)
    }

    fn show(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        // An album takes the place of another, so what is below stays where the user came from.
        let from = if matches!(self.route, Route::Album(_)) {
            self.history.last().map(|last| &last.0)
        } else {
            Some(&self.route)
        };
        let artist = if let Some(Route::Artist(id)) = from { Some(*id) } else { None };
        let page = build_page(&route, artist, &mut self.libraries, window, cx);
        let old_route = std::mem::replace(&mut self.route, route);
        let old_page = std::mem::replace(&mut self.page, page);
        if matches!(self.route, Route::Library { .. } | Route::Artists(_)) {
            self.history.clear();
        } else if self.route != old_route && !takes_the_place(&self.route, &old_route) {
            self.history.push((old_route, old_page));
        }
        self.arrived(window, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_leave(Self::show_last, window, cx) {
            self.show_last(window, cx);
        }
    }

    fn show_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((route, page)) = self.history.pop() {
            (self.route, self.page) = (route, page);
            self.arrived(window, cx);
        } else if let Some(library) =
            self.library.filter(|_| !matches!(self.route, Route::Library { .. } | Route::FirstRun))
        {
            self.show(Route::library(library), window, cx);
        }
    }

    /// Lets the window close, or the app quit, unless the page has to ask first.
    fn leave_by(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        let again = action.boxed_clone();
        let go_on = move |_: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            window.dispatch_action(again.boxed_clone(), cx);
        };
        if self.may_leave(go_on, window, cx) {
            cx.propagate();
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

    fn listing(&self, cx: &App) -> Option<Listing> {
        let library = LibraryData::global(cx).library(self.library?)?;
        Some(Listing::of(library.kind, matches!(self.route, Route::Artists(_))))
    }

    /// Shows the library in the layout that `choose` picks, if it has that one.
    fn set_layout(&self, cx: &mut App, choose: impl FnOnce(Listing, Layout) -> Layout) {
        let Some((library, listing)) = self.library.zip(self.listing(cx)) else { return };
        let layout = choose(listing, Looks::of(library, cx).layout);
        if listing.layouts().contains(&layout) {
            Looks::change(library, cx, |look| look.layout = layout);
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

/// Pages that `Back` does not return to: the last neighbour of a title, and a form that was left.
fn takes_the_place(route: &Route, old: &Route) -> bool {
    matches!(
        (route, old),
        (Route::Movie(_), Route::Movie(_))
            | (Route::Show(_), Route::Show(_))
            | (Route::Album(_), Route::Album(_))
            | (_, Route::Edit(_) | Route::EditMany(..) | Route::EditSet(..) | Route::WriteTags(..))
    )
}

fn library_of(route: &Route, cx: &App) -> Option<LibraryId> {
    let item = match route {
        Route::Library { id, .. }
        | Route::Artists(id)
        | Route::Sets(id)
        | Route::Set(id, _)
        | Route::EditSet(id, _)
        | Route::Match(id, _)
        | Route::EditMany(id, _)
        | Route::Rename(id, _) => return Some(*id),
        Route::Movie(id) => ItemRef::Movie(*id),
        Route::Show(id) => ItemRef::Show(*id),
        Route::Album(id) | Route::WriteTags(id, _) => ItemRef::Album(*id),
        Route::Artist(id) => ItemRef::Artist(*id),
        Route::Edit(item) | Route::Artwork(item, _) => *item,
        Route::RenameHistory | Route::Duplicates | Route::Storage | Route::CleanUp | Route::Log | Route::FirstRun => {
            return None;
        }
    };
    LibraryData::global(cx).find(item).map(|(library, _)| library)
}

/// The one place that knows which feature shows a route. `artist`: whose page an album is opened from.
fn build_page(
    route: &Route,
    artist: Option<ArtistId>,
    libraries: &mut LibraryViews,
    window: &mut Window,
    cx: &mut App,
) -> Page {
    match route {
        Route::Library { id, show } => {
            let view = library_view(*id, false, libraries, cx);
            if let Some(show) = show {
                view.update(cx, |view, cx| view.show(show.clone(), cx));
            }
            Page::new(&view, cx)
        }
        Route::Artists(id) => Page::new(&library_view(*id, true, libraries, cx), cx),
        Route::Album(id) => {
            let library = library_of(route, cx).map(|library| library_view(library, false, libraries, cx));
            music::album_page(*id, library, artist, window, cx)
        }
        Route::Artist(id) => music::artist_page(*id, window, cx),
        Route::Movie(id) => {
            let library = library_of(route, cx).map(|library| library_view(library, false, libraries, cx));
            movie::page(*id, library, window, cx)
        }
        Route::Show(id) => {
            let library = library_of(route, cx).map(|library| library_view(library, false, libraries, cx));
            tv::page(*id, library, window, cx)
        }
        Route::Sets(library) => sets::page(*library, window, cx),
        Route::Set(library, set) => sets::set_page(*library, *set, window, cx),
        Route::EditSet(library, set) => sets::edit_page(*library, *set, window, cx),
        Route::Match(library, titles) => scrape::page(*library, titles.as_deref(), window, cx),
        Route::Edit(ItemRef::Movie(id)) => movie::edit_page(*id, window, cx),
        Route::Edit(item @ (ItemRef::Album(_) | ItemRef::Artist(_))) => music::edit_page(*item, window, cx),
        Route::Edit(item) => tv::edit_page(*item, window, cx),
        Route::EditMany(library, items) => movie::bulk_edit_page(*library, items, window, cx),
        Route::Artwork(item, kind) => artwork::page(*item, *kind, window, cx),
        Route::WriteTags(album, tracks) => music::tags_page(*album, tracks.clone(), window, cx),
        Route::Rename(library, titles) => rename::page(*library, titles.as_deref(), window, cx),
        Route::RenameHistory => rename::history_page(window, cx),
        Route::Duplicates => versions::duplicates_page(window, cx),
        Route::Storage => storage::page(window, cx),
        Route::CleanUp => cleanup::page(window, cx),
        Route::Log => log::page(window, cx),
        Route::FirstRun => firstrun::page(window, cx),
    }
}

fn library_view(id: LibraryId, of_artists: bool, libraries: &mut LibraryViews, cx: &mut App) -> Entity<LibraryView> {
    let view = libraries.entry((id, of_artists));
    view.or_insert_with(|| cx.new(|cx| LibraryView::new(id, of_artists, Filter::default(), cx))).clone()
}

/// Says above all pages that this is an offline library.
fn offline_line(cx: &App) -> Option<impl IntoElement + use<>> {
    let written = Backend::app(cx)?.offline_since()?;
    let theme = theme(cx);
    Some(
        div()
            .id("offline-line")
            .debug_selector(|| "offline-line".into())
            .role(Role::Status)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .py(px(6.))
            .px(px(20.))
            .bg(theme.colors.surface_sunken)
            .border_b_1()
            .border_color(theme.colors.line)
            .child(icon("wifi-off", px(16.)))
            .child(tr("offline.line", &[("time", &moment(written))])),
    )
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
            .on_action(
                cx.listener(|workspace, action: &CloseWindow, window, cx| workspace.leave_by(action, window, cx)),
            )
            .on_action(cx.listener(|workspace, action: &Quit, window, cx| workspace.leave_by(action, window, cx)))
            .on_action(cx.listener(|workspace, action: &OpenLibrary, window, cx| {
                if let Some(library) = LibraryData::global(cx).libraries().get(action.0) {
                    workspace.go(Route::library(library.id), window, cx);
                }
            }))
            .on_action(|_: &AddLibrary, window, cx| add_library::start(window, cx))
            .on_action(cx.listener(|workspace, _: &ScanLibrary, window, cx| {
                if let Some(library) = workspace.library {
                    commands::run(Command::Scan(library), window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &OpenPalette, window, cx| palette::open(cx.entity(), window, cx)))
            .on_action(cx.listener(|workspace, _: &ToggleActivity, window, cx| {
                workspace.set_activity_open(!workspace.activity_open, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowMatch, window, cx| {
                workspace.go_in_library(|library| Route::Match(library, None), window, cx);
            }))
            // For movies and series only; without a handler the menu bar shows them as disabled.
            .when(!self.listing(cx).is_some_and(Listing::is_music), |workspace| {
                workspace
                    .on_action(cx.listener(|workspace, _: &UpdateRatings, window, cx| {
                        if let Some(library) = workspace.library {
                            commands::update_ratings(library, window, cx);
                        }
                    }))
                    .on_action(cx.listener(|workspace, _: &CheckVideos, window, cx| {
                        if let Some(library) = workspace.library {
                            commands::check_videos(library, window, cx);
                        }
                    }))
                    .on_action(cx.listener(|workspace, _: &ShowSets, window, cx| {
                        workspace.go_in_library(Route::Sets, window, cx);
                    }))
            })
            .on_action(cx.listener(|workspace, _: &ShowRename, window, cx| {
                workspace.go_in_library(|library| Route::Rename(library, None), window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowHistory, window, cx| {
                workspace.go(Route::RenameHistory, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowDuplicates, window, cx| {
                workspace.go(Route::Duplicates, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowStorage, window, cx| {
                workspace.go(Route::Storage, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowLog, window, cx| workspace.go(Route::Log, window, cx)))
            .on_action(cx.listener(|workspace, _: &NextLayout, _, cx| {
                workspace.set_layout(cx, Listing::next_layout);
            }))
            .on_action(cx.listener(|workspace, _: &ShowPosters, _, cx| {
                workspace.set_layout(cx, |_, _| Layout::Posters);
            }))
            .on_action(cx.listener(|workspace, _: &ShowShelf, _, cx| {
                workspace.set_layout(cx, |_, _| Layout::Shelf);
            }))
            .on_action(cx.listener(|workspace, _: &ShowTable, _, cx| {
                workspace.set_layout(cx, |_, _| Layout::Table);
            }))
            .on_action(cx.listener(|workspace, _: &ShowFolders, _, cx| {
                workspace.set_layout(cx, |_, _| Layout::Folders);
            }))
            .on_action(|_: &LargerCovers, _, cx| cx.update_global::<Looks, _>(|looks, _| looks.resize(COVER_STEP)))
            .on_action(|_: &SmallerCovers, _, cx| cx.update_global::<Looks, _>(|looks, _| looks.resize(-COVER_STEP)))
            .child(title_bar::title_bar(self, bare, window, cx))
            .children(offline_line(cx))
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
