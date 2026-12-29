//! App-wide actions with their shortcuts and menus. Actions of one page belong to its feature.

use gpui_kit::{Action, App, KeyBinding, Menu, MenuItem, actions};
use mm_domain::settings::{ColorMode, UiLanguage};

use super::commands::read_only;
use super::i18n::{t, tr};
use super::library_data::LibraryData;
use super::route::Route;
use super::settings_model::SettingsModel;
use crate::ui::theme::{self, THEMES};
use crate::ui::widgets::form;

actions!(
    mediamanager,
    [
        Quit,
        CloseWindow,
        MinimizeWindow,
        OpenSettings,
        /// The search field with titles and commands.
        OpenPalette,
        ToggleActivity,
        ShowLog,
        /// Clears the selection or the filter, or returns to the page before.
        Back,
        ShowSets,
        ShowMatch,
        ShowRename,
        ShowHistory,
        ShowDuplicates,
        ShowStorage,
        NextLayout,
        ShowPosters,
        ShowShelf,
        ShowTable,
        ShowFolders,
        LargerCovers,
        SmallerCovers,
        SwitchMode,
        /// The one main action of the page, shown in the counter.
        Primary,
        SelectAll,
        ToggleSelected,
        Open,
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        ExtendLeft,
        ExtendRight,
        ExtendUp,
        ExtendDown,
        /// The folder above, when folders are shown.
        FolderUp,
        OpenFilter,
        AddLibrary,
        /// Reads the folders of the current library again.
        ScanLibrary,
        /// Gives the filter, search and order of the library a name.
        SaveView,
        /// Writes titles of the library into a file for others.
        ExportList,
        /// Gets new ratings for the current library.
        UpdateRatings,
        /// Looks for damaged videos in the current library.
        CheckVideos,
        // On the page of a title.
        EditTitle,
        ShowArtwork,
        MatchAgain,
        Play,
    ]
);

/// Shows a page in the main window.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct Go(pub Route);

/// Opens the library at this place on the rail, counted from 0.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct OpenLibrary(pub usize);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct SetTheme(pub &'static str);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct SetMode(pub ColorMode);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct SetLanguage(pub UiLanguage);

/// As many as have a shortcut.
const MENU_LIBRARIES: usize = 9;

/// Single letters must not fire while a text field has the focus.
const PAGE: Option<&str> = Some("Page && !Input");

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-k", OpenPalette, Some("Workspace")),
        KeyBinding::new("/", OpenPalette, PAGE),
        KeyBinding::new("escape", Back, PAGE),
        KeyBinding::new("enter", Primary, PAGE),
        KeyBinding::new("v", NextLayout, PAGE),
        KeyBinding::new("+", LargerCovers, PAGE),
        KeyBinding::new("-", SmallerCovers, PAGE),
        KeyBinding::new("cmd-a", SelectAll, PAGE),
        KeyBinding::new("x", ToggleSelected, PAGE),
        KeyBinding::new("space", ToggleSelected, PAGE),
        KeyBinding::new("enter", Open, Some("Titles")),
        KeyBinding::new("left", MoveLeft, PAGE),
        KeyBinding::new("right", MoveRight, PAGE),
        KeyBinding::new("up", MoveUp, PAGE),
        KeyBinding::new("down", MoveDown, PAGE),
        KeyBinding::new("shift-left", ExtendLeft, PAGE),
        KeyBinding::new("shift-right", ExtendRight, PAGE),
        KeyBinding::new("shift-up", ExtendUp, PAGE),
        KeyBinding::new("shift-down", ExtendDown, PAGE),
        KeyBinding::new("backspace", FolderUp, PAGE),
        KeyBinding::new("cmd-up", FolderUp, PAGE),
        KeyBinding::new("f", OpenFilter, PAGE),
        KeyBinding::new("cmd-r", ScanLibrary, Some("Workspace")),
        KeyBinding::new("e", EditTitle, PAGE),
        KeyBinding::new("a", ShowArtwork, PAGE),
        KeyBinding::new("m", MatchAgain, PAGE),
        KeyBinding::new("p", Play, PAGE),
    ]);
    form::init(cx);
    let libraries = ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9"];
    let libraries = libraries.into_iter().enumerate();
    cx.bind_keys(libraries.map(|(place, keys)| KeyBinding::new(keys, OpenLibrary(place), Some("Workspace"))));

    cx.on_action(|_: &Quit, cx| crate::app::backend::quit(cx));
    // Deferred: during dispatch the window is leased and cannot be updated.
    cx.on_action(|_: &CloseWindow, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
    });
    cx.on_action(|_: &MinimizeWindow, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.minimize_window());
            }
        });
    });
    cx.on_action(|_: &OpenSettings, cx| crate::ui::settings::open(cx));
    cx.on_action(|action: &SetTheme, cx| {
        let name = action.0;
        theme::change(cx, |appearance| name.clone_into(&mut appearance.theme));
        set_menus(cx);
    });
    cx.on_action(|action: &SetMode, cx| {
        let mode = action.0;
        theme::change(cx, |appearance| appearance.color_mode = mode);
        set_menus(cx);
    });
    cx.on_action(|_: &SwitchMode, cx| {
        let mode = if theme::theme(cx).dark { ColorMode::Light } else { ColorMode::Dark };
        theme::change(cx, |appearance| appearance.color_mode = mode);
        set_menus(cx);
    });
    cx.on_action(|action: &SetLanguage, cx| {
        let language = action.0;
        theme::change(cx, |appearance| appearance.language = language);
        set_menus(cx);
    });
    let mut shown = menu_content(cx);
    cx.observe_global::<LibraryData>(move |cx| {
        // New menus close an open one, and a running scan changes the data all the time.
        let content = menu_content(cx);
        if content != shown {
            shown = content;
            set_menus(cx);
        }
    })
    .detach();
    set_menus(cx);
}

/// What the menus show of the library data: the names of the libraries, and whether they can be changed.
pub fn menu_content(cx: &App) -> (Vec<String>, bool) {
    let libraries = LibraryData::global(cx).libraries().iter().take(MENU_LIBRARIES);
    (libraries.map(|library| library.name.clone()).collect(), read_only(cx).is_none())
}

/// Call again after a change of the language, the look or the libraries.
pub fn set_menus(cx: &mut App) {
    let appearance = &cx.global::<SettingsModel>().0.appearance;
    let current = theme::theme(cx).name;
    let menu = |name: &'static str, items| Menu { name: name.into(), items, disabled: false };
    let themes = THEMES
        .into_iter()
        .map(|name| MenuItem::action(theme_name(name), SetTheme(name)).checked(name == current))
        .collect();
    let modes =
        [(ColorMode::System, "theme.system"), (ColorMode::Light, "theme.light"), (ColorMode::Dark, "theme.dark")]
            .into_iter()
            .map(|(mode, key)| MenuItem::action(t(key), SetMode(mode)).checked(mode == appearance.color_mode))
            .collect();
    let languages = [
        (UiLanguage::System, "language.system"),
        (UiLanguage::English, "language.english"),
        (UiLanguage::German, "language.german"),
    ]
    .into_iter()
    .map(|(language, key)| MenuItem::action(t(key), SetLanguage(language)).checked(language == appearance.language))
    .collect();
    let (libraries, can_change) = menu_content(cx);
    let libraries = libraries.into_iter().enumerate();
    let mut go: Vec<MenuItem> = libraries.map(|(place, name)| MenuItem::action(name, OpenLibrary(place))).collect();
    go.push(MenuItem::separator());
    if can_change {
        go.extend([
            MenuItem::action(t("menu.scan"), ScanLibrary),
            MenuItem::action(t("menu.ratings"), UpdateRatings),
            MenuItem::action(t("menu.check"), CheckVideos),
            MenuItem::action(t("menu.add_library"), AddLibrary),
        ]);
    }
    go.extend([
        MenuItem::action(t("menu.export"), ExportList),
        MenuItem::separator(),
        MenuItem::action(t("menu.sets"), ShowSets),
    ]);
    if can_change {
        go.extend([
            MenuItem::action(t("menu.match"), ShowMatch),
            MenuItem::action(t("menu.rename"), ShowRename),
            MenuItem::action(t("menu.history"), ShowHistory),
            MenuItem::action(t("menu.cleanup"), Go(Route::CleanUp)),
        ]);
    }
    go.extend([
        MenuItem::action(t("menu.duplicates"), ShowDuplicates),
        MenuItem::action(t("menu.storage"), ShowStorage),
        MenuItem::separator(),
        MenuItem::action(t("menu.back"), Back),
    ]);
    let menus = vec![
        menu(
            "MediaManager",
            vec![
                MenuItem::action(t("menu.settings"), OpenSettings),
                MenuItem::separator(),
                MenuItem::action(t("menu.quit"), Quit),
            ],
        ),
        menu(
            t("menu.view"),
            vec![
                MenuItem::action(t("menu.search"), OpenPalette),
                MenuItem::action(t("menu.activity"), ToggleActivity),
                MenuItem::action(t("menu.log"), ShowLog),
                MenuItem::separator(),
                MenuItem::action(t("menu.layout_posters"), ShowPosters),
                MenuItem::action(t("menu.layout_shelf"), ShowShelf),
                MenuItem::action(t("menu.layout_table"), ShowTable),
                MenuItem::action(t("menu.layout_folders"), ShowFolders),
                MenuItem::separator(),
                MenuItem::action(t("menu.larger"), LargerCovers),
                MenuItem::action(t("menu.smaller"), SmallerCovers),
                MenuItem::separator(),
                MenuItem::submenu(menu(t("menu.theme"), themes)),
                MenuItem::submenu(menu(t("menu.mode"), modes)),
                MenuItem::submenu(menu(t("menu.language"), languages)),
            ],
        ),
        menu(t("menu.go"), go),
        menu(
            t("menu.window"),
            vec![
                MenuItem::action(t("menu.minimize"), MinimizeWindow),
                MenuItem::action(t("menu.close_window"), CloseWindow),
            ],
        ),
    ];
    cx.set_menus(menus);
}

/// The theme's name with its idea: "Depot: steel shelves, yellow can labels".
pub fn theme_name(name: &str) -> &'static str {
    match name {
        "videothek" => t("theme.videothek"),
        "lichtspiel" => t("theme.lichtspiel"),
        "testbild" => t("theme.testbild"),
        "vorspann" => t("theme.vorspann"),
        _ => t("theme.depot"),
    }
}

/// "Library 3" for the tooltip of a spine.
pub fn library_shortcut(place: usize) -> Option<String> {
    (place < MENU_LIBRARIES).then(|| tr("menu.library", &[("n", &(place + 1))]))
}
