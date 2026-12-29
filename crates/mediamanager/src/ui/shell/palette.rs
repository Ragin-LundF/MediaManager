//! ⌘K: finds titles in all libraries and runs commands.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{
    Action, App, AppContext as _, Entity, FontWeight, Hsla, ParentElement as _, Pixels, SharedString, Styled as _,
    Window, div, px, relative,
};
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;

use super::Workspace;
use crate::app::actions::{
    AddLibrary, CheckVideos, ExportList, Go, OpenSettings, SaveView, ScanLibrary, SetTheme, ShowDuplicates, ShowLog,
    ShowMatch, ShowRename, ShowStorage, SwitchMode, UpdateRatings, theme_name,
};
use crate::app::arrange;
use crate::app::commands::read_only;
use crate::app::folders::{Place, search_start};
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::{Route, Show};
use crate::app::saved_views::SavedViews;
use crate::app::title::{Gap, Title};
use crate::ui::library::RunBulk;
use crate::ui::theme::{THEMES, theme};
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::shelf::poster_or_sleeve;

const WIDTH: f32 = 640.;
/// With the padding of the list this makes rows of 42.
const ROW: f32 = 32.;
/// Titles shown before "Show all".
const TITLES: usize = 6;

type Actions = Vec<Vec<Box<dyn Action>>>;
/// Icon, label and what it does.
type Offer = (&'static str, String, Box<dyn Action>);

pub fn open(workspace: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let state = cx.new(|cx| CommandState::new(window, cx));
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            state.update(cx, |state, cx| state.focus(window, cx));
        }
        let (state, workspace) = (state.clone(), workspace.clone());
        let theme = theme(cx);
        dialog
            .close_button(false)
            .p_0()
            .w(px(WIDTH))
            .margin_top(window.viewport_size().height * 0.12)
            .rounded(theme.radius_panel)
            .border_1()
            .border_color(theme.colors.line_strong)
            .bg(theme.colors.surface_raised)
            .shadow(theme.shadow_pop.clone())
            .content(move |content, _, cx| content.child(palette(&state, &workspace, cx)))
    });
}

fn palette(state: &Entity<CommandState>, workspace: &Entity<Workspace>, cx: &App) -> Command {
    let query = state.read(cx).query(cx).trim().to_owned();
    let mut actions: Actions = Vec::new();
    let mut command = Command::new(state)
        .bordered(false)
        .large()
        .filterable(false)
        .max_h(px(420.))
        .placeholder(t("shell.search"))
        .aria_label(t("palette.title"));

    let library = workspace.read(cx).library;
    if let Some(library) = library.filter(|_| !query.is_empty()) {
        let (items, targets) = title_items(&query, library, workspace.read(cx).open_folder(library, cx), cx);
        if !targets.is_empty() {
            command = command.group(CommandGroup::new().label(t("palette.titles")).items(items));
            actions.push(targets);
        }
    }
    let page = workspace.read(cx).library_page();
    let mut groups = Vec::new();
    if let Some((count, offers)) = page.and_then(|page| page.read(cx).offers(cx)) {
        let label = match count {
            1 => t("palette.selected_one").to_owned(),
            count => tr("palette.selected", &[("n", &number(count))]),
        };
        let offers =
            offers.into_iter().map(|bulk| -> Offer { (bulk.icon(), bulk.text().to_owned(), Box::new(RunBulk(bulk))) });
        groups.push((label, offers.collect()));
    }
    groups.push((t("palette.views").to_owned(), library.map_or_default(|library| views(library, cx))));
    let kind = library.and_then(|library| LibraryData::global(cx).library(library)).map(|library| library.kind);
    let is_music = kind == Some(LibraryKind::Music);
    let offers = commands(library, is_music, page.is_some(), read_only(cx).is_some());
    groups.push((t("palette.actions").to_owned(), offers));
    for (label, offers) in groups {
        let (items, targets): (Vec<_>, Vec<_>) = offers
            .into_iter()
            .filter(|(_, label, _)| label.to_lowercase().contains(&query.to_lowercase()))
            .map(|(name, label, action)| (command_item(name, label.into()), action))
            .unzip();
        if !targets.is_empty() {
            command = command.group(CommandGroup::new().label(label).items(items));
            actions.push(targets);
        }
    }

    let nothing = SharedString::from(tr("palette.nothing", &[("q", &query)]));
    let (actions, workspace) = (Rc::new(actions), workspace.clone());
    command.empty(move |_, _, _| div().p(px(18.)).child(nothing.clone())).on_confirm(move |index, window, cx| {
        let Some(action) = actions.get(index.section).and_then(|section| section.get(index.row)) else { return };
        let action = action.boxed_clone();
        window.close_dialog(cx);
        // The action starts at the page, not at the dialog that is closing.
        workspace.update(cx, |workspace, cx| workspace.focus_page(window, cx));
        window.dispatch_action(action, cx);
    })
}

fn title_items(
    query: &str,
    library: mm_domain::ids::LibraryId,
    open: Option<&Place>,
    cx: &App,
) -> (Vec<CommandItem>, Vec<Box<dyn Action>>) {
    let data = LibraryData::global(cx);
    // The current library first.
    let mut libraries: Vec<_> = data.libraries().iter().collect();
    libraries.sort_by_key(|other| other.id != library);
    let shelves =
        libraries.iter().flat_map(|library| data.artists(library.id).into_iter().chain(data.shelf(library.id)));
    let titles = shelves.flat_map(|shelf| shelf.titles.iter());
    let (found, count) = arrange::search(titles, query, TITLES);

    let mut items = Vec::new();
    let mut actions: Vec<Box<dyn Action>> = Vec::new();
    let open = open.cloned().unwrap_or_default();
    let in_library = data.shelf(library).map_or(0, |shelf| search_start(&shelf.titles, query, &open).1);
    if count > TITLES && in_library > 0 {
        let label = tr("palette.show_all", &[("n", &number(in_library)), ("q", &query)]);
        items.push(command_item("library", label.into()));
        let show = Show { text: query.to_owned(), ..Show::default() };
        actions.push(Box::new(Go(Route::Library { id: library, show: Some(show) })));
    }
    for title in found {
        let Some(route) = route_of(title) else { continue };
        let Some(home) = data.find(title.item()).and_then(|(id, _)| data.library(id)) else { continue };
        items.push(title_item(title.clone(), home.name.clone().into(), theme(cx).library_color(&home.color)));
        actions.push(Box::new(Go(route)));
    }
    (items, actions)
}

fn route_of(title: &Title) -> Option<Route> {
    match title.item() {
        ItemRef::Movie(id) => Some(Route::Movie(id)),
        ItemRef::Show(id) => Some(Route::Show(id)),
        ItemRef::Album(id) => Some(Route::Album(id)),
        ItemRef::Artist(id) => Some(Route::Artist(id)),
        _ => None,
    }
}

fn title_item(title: Title, library: SharedString, color: Hsla) -> CommandItem {
    CommandItem::new().label(title.name().to_owned()).child(move |window, cx| {
        let theme = theme(cx);
        let muted = theme.colors.text_muted;
        row()
            .child(poster_or_sleeve(&title, color, px(22.), window, cx))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title.name().to_owned()))
            .children(
                title
                    .artist()
                    .map(|(_, name)| div().max_w(relative(0.35)).truncate().text_color(muted).child(name.to_owned())),
            )
            .children(title.year().map(|year| div().text_color(muted).child(year.to_string())))
            .child(div().text_color(muted).child(library.clone()))
    })
}

fn command_item(name: &'static str, label: SharedString) -> CommandItem {
    CommandItem::new().label(label.clone()).child(move |_, _| {
        row().child(icon(name, ICON)).child(div().flex_1().min_w_0().truncate().child(label.clone()))
    })
}

const ICON: Pixels = px(16.);

fn row() -> gpui_kit::Div {
    div().flex().w_full().items_center().gap(px(12.)).h(px(ROW)).px(px(4.))
}

fn views(library: mm_domain::ids::LibraryId, cx: &App) -> Vec<Offer> {
    let views = SavedViews::of(library, cx).iter();
    views.map(|view| -> Offer { ("bookmark", view.name.clone(), Box::new(Go(view.route(library)))) }).collect()
}

/// Music gets nothing that is for movies and series. `on_page`: the library is on screen. `is_read_only`: nothing that
/// changes something is offered.
fn commands(
    library: Option<mm_domain::ids::LibraryId>,
    is_music: bool,
    on_page: bool,
    is_read_only: bool,
) -> Vec<Offer> {
    let mut commands: Vec<Offer> = Vec::new();
    if is_music && !is_read_only {
        commands.push(("list-checks", t("palette.review").to_owned(), Box::new(ShowMatch)));
        commands.push(("refresh-cw", t("palette.scan").to_owned(), Box::new(ScanLibrary)));
        commands.push(("text-cursor-input", t("palette.rename").to_owned(), Box::new(ShowRename)));
    }
    if let Some(id) = library.filter(|_| !is_read_only && !is_music) {
        let show = Show { gap: Some(Gap::Poster), ..Show::default() };
        commands.push(("list-checks", t("palette.review").to_owned(), Box::new(ShowMatch)));
        commands.push(("refresh-cw", t("palette.scan").to_owned(), Box::new(ScanLibrary)));
        commands.push(("star", t("palette.ratings").to_owned(), Box::new(UpdateRatings)));
        commands.push(("scan-search", t("palette.check").to_owned(), Box::new(CheckVideos)));
        commands.push(("text-cursor-input", t("palette.rename").to_owned(), Box::new(ShowRename)));
        commands.push((
            "image",
            t("palette.posters").to_owned(),
            Box::new(Go(Route::Library { id, show: Some(show) })),
        ));
    }
    commands.push(("clapperboard", t("palette.duplicates").to_owned(), Box::new(ShowDuplicates)));
    commands.push(("hard-drive", t("palette.storage").to_owned(), Box::new(ShowStorage)));
    commands.push(("scroll-text", t("palette.log").to_owned(), Box::new(ShowLog)));
    if on_page && !is_music {
        commands.push(("bookmark-plus", t("views.save").to_owned(), Box::new(SaveView)));
        commands.push(("file-output", t("menu.export").to_owned(), Box::new(ExportList)));
    }
    if !is_read_only {
        commands.push(("trash", t("palette.cleanup").to_owned(), Box::new(Go(Route::CleanUp))));
        commands.push(("plus", t("shell.add_library").to_owned(), Box::new(AddLibrary)));
    }
    commands.push(("settings", t("shell.settings").to_owned(), Box::new(OpenSettings)));
    commands.push(("palette", t("palette.mode").to_owned(), Box::new(SwitchMode)));
    commands.extend(THEMES.into_iter().map(|name| {
        let action: Box<dyn Action> = Box::new(SetTheme(name));
        ("palette", tr("palette.theme", &[("name", &theme_name(name))]), action)
    }));
    commands
}
