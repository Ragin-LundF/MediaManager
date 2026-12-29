//! Everything about one library.

use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, Window, div, px,
};
use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::profile::Profile;

use super::folders::{choose_folder, lies_in};
use super::kind_text;
use super::looks::{color_choice, icon_choice};
use crate::app::backend::{Backend, error_text};
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::ui::settings::edits::{self, change_folders, change_library};
use crate::ui::settings::row::{SettingRow, trouble};
use crate::ui::settings::rules::shared;
use crate::ui::settings::sources::language_choices;
use crate::ui::settings::{Goal, Show};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon, input, select};
use crate::ui::widgets::{confirm, toast, toast_problem};

/// The rows that only show once a library is open; the search opens one for them.
pub const DETAILS: [&str; 8] = [
    "settings.name",
    "settings.color",
    "settings.icon",
    "settings.content",
    "settings.folders",
    "settings.metadata_language",
    "settings.set_folder",
    "settings.rules",
];

pub struct LibraryDetails {
    id: LibraryId,
    name: Entity<InputState>,
    /// The chosen folder for sets does not lie in the library.
    outside: Option<PathBuf>,
    show: Show,
    _subscription: Subscription,
}

impl LibraryDetails {
    pub fn new(library: &Library, show: Show, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(library.name.clone()));
        let subscription = cx.subscribe(&name, |details: &mut Self, name, event, cx| {
            if matches!(event, InputEvent::Change) {
                let name = name.read(cx).value().trim().to_owned();
                if !name.is_empty() {
                    change_library(details.id, move |library| name.clone_into(&mut library.name), cx);
                }
                cx.notify();
            }
        });
        Self { id: library.id, name, outside: None, show, _subscription: subscription }
    }

    pub fn exists(&self, cx: &App) -> bool {
        edits::library(self.id, cx).is_some()
    }

    fn add_folder(&self, cx: &App) {
        let id = self.id;
        let chosen = choose_folder(cx);
        cx.spawn(async move |cx| {
            let Some(path) = chosen.await else { return };
            let add = move |library: &mut Library| {
                library.roots.push(LibraryRoot { id: RootId::NEW, path: path.clone() });
            };
            cx.update(|cx| change_folders(id, add, cx));
        })
        .detach();
    }

    /// Media servers and scans see only what lies in the library, so the folder for sets has to.
    fn choose_set_folder(roots: Vec<LibraryRoot>, cx: &mut Context<Self>) {
        let chosen = choose_folder(cx);
        cx.spawn(async move |details, cx| {
            let Some(folder) = chosen.await else { return };
            let path = folder.clone();
            let real = cx
                .background_spawn(async move { lies_in(&path, &roots).then(|| path.canonicalize().ok()).flatten() })
                .await;
            let _ = details.update(cx, |details, cx| {
                details.outside = real.is_none().then_some(folder);
                if let Some(real) = real {
                    change_library(details.id, move |library| library.set_info_folder = Some(real.clone()), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn folders(&self, library: &Library, cx: &mut Context<Self>) -> SettingRow {
        let theme = theme(cx);
        let id = self.id;
        let can_remove = library.roots.len() > 1;
        let rows = library.roots.iter().enumerate().map(|(place, root)| {
            let path = root.path.display().to_string();
            let gone = root.path.clone();
            let remove =
                PushButton::icon(("remove-folder", place), "x", tr("settings.remove_folder", &[("path", &path)]))
                    .hint((!can_remove).then(|| t("settings.last_folder")))
                    .on_click(move |_, window, cx| ask_remove_folder(id, &gone, window, cx));
            div()
                .debug_selector(move || format!("folder {place}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(10.))
                .mt(px(4.))
                .rounded(theme.radius_control)
                .border_1()
                .border_color(theme.colors.line)
                .child(icon("folder", px(16.)))
                .child(div().flex_1().min_w_0().child(path))
                .child(remove)
        });
        let rows: Vec<_> = rows.collect();
        let add = PushButton::new("add-folder", t("settings.add_folder"))
            .with_icon("folder-plus")
            .on_click(cx.listener(|details, _, _, cx| details.add_folder(cx)));
        SettingRow::new("settings.folders")
            .detail(t("settings.folders_detail"))
            .control(add)
            .below(div().children(rows))
    }

    fn set_folder(&self, library: &Library, cx: &mut Context<Self>) -> SettingRow {
        let roots = library.roots.clone();
        let choose = PushButton::new("set-folder", t("settings.choose"))
            .on_click(cx.listener(move |_, _, _, cx| Self::choose_set_folder(roots.clone(), cx)));
        let clear = library.set_info_folder.as_ref().map(|_| {
            PushButton::new("no-set-folder", t("settings.do_not_write")).quiet().on_click(cx.listener(
                |details, _, _, cx| {
                    details.outside = None;
                    change_library(details.id, |library| library.set_info_folder = None, cx);
                },
            ))
        });
        let detail = match &library.set_info_folder {
            Some(folder) => folder.display().to_string(),
            None => t("settings.set_folder_detail").to_owned(),
        };
        let outside = self.outside.as_ref().map(|path| tr("settings.set_folder_outside", &[("path", &path.display())]));
        SettingRow::new("settings.set_folder")
            .detail(detail)
            .problem(outside)
            .control(div().flex().gap(px(8.)).children(clear).child(choose))
    }

    fn rules(&self, library: &Library, cx: &App) -> SettingRow {
        let id = self.id;
        let shared = shared(cx);
        let detail = library.profile.as_ref().map_or_else(
            || t("settings.uses_shared_rules_short").to_owned(),
            |own| {
                let files = |profile: &Profile| {
                    let nfo = (profile.write_nfo, profile.kodi_episode_nfos);
                    (profile.servers.clone(), nfo, profile.artwork.clone(), profile.actor_images)
                };
                let images = |profile: &Profile| {
                    let extra = (profile.extra_fanart_count, profile.extra_fanart_min_width);
                    (profile.artwork_names.clone(), extra, profile.max_image_side, profile.converts_to_jpeg)
                };
                let parts = [
                    (files(own) != files(&shared), t("settings.servers")),
                    (images(own) != images(&shared), t("settings.artwork")),
                    (own.templates != shared.templates, t("settings.renaming")),
                ];
                let parts: Vec<_> = parts.into_iter().filter_map(|(differs, name)| differs.then_some(name)).collect();
                if parts.is_empty() {
                    t("settings.own_rules_same").to_owned()
                } else {
                    tr("settings.own_rules_for", &[("parts", &parts.join(", "))])
                }
            },
        );
        let reset = library.profile.as_ref().map(|_| {
            PushButton::new("share-rules", t("settings.use_shared_rules"))
                .quiet()
                .on_click(move |_, _, cx| change_library(id, |library| library.profile = None, cx))
        });
        let show = std::rc::Rc::clone(&self.show);
        let edit = PushButton::new("edit-rules", t("settings.edit_rules"))
            .on_click(move |_, window, cx| show(Goal::RulesOf(id), window, cx));
        SettingRow::new("settings.rules").detail(detail).control(div().flex().gap(px(8.)).children(reset).child(edit))
    }
}

impl Render for LibraryDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(library) = edits::library(self.id, cx) else { return div() };
        let id = self.id;
        let is_nameless = self.name.read(cx).value().trim().is_empty();
        let languages = language_choices(&library.metadata_language, move |code, cx| {
            change_library(id, move |library| code.clone_into(&mut library.metadata_language), cx);
        });
        let language = select("language", t("settings.metadata_language"), languages, cx);
        let name = library.name.clone();
        let remove = PushButton::new("remove-library", t("settings.remove_library"))
            .with_icon("x")
            .on_click(move |_, window, cx| ask_remove(id, &name, window, cx));
        let scan = PushButton::new("scan", t("settings.scan_now"))
            .with_icon("refresh-cw")
            .hint(commands::obstacle(&Command::Scan(id), id, cx))
            .on_click(move |_, window, cx| commands::run(Command::Scan(id), window, cx));
        div()
            .debug_selector(|| "library details".into())
            .children(edits::problem(id, cx).map(|problem| trouble(problem.clone(), cx).py(px(10.))))
            .child(
                SettingRow::new("settings.name")
                    .problem(is_nameless.then(|| t("settings.name_missing")))
                    .control(div().w(px(260.)).child(input(&self.name, cx).aria_label(t("settings.name")))),
            )
            .child(SettingRow::new("settings.color").control(color_choice(&library, cx)))
            .child(SettingRow::new("settings.icon").control(icon_choice(&library, cx)))
            .child(kind(&library))
            .child(self.folders(&library, cx))
            .child(
                SettingRow::new("settings.metadata_language")
                    .detail(t("settings.metadata_language_detail"))
                    .control(language),
            )
            .when(library.kind.has_movies(), |rows| rows.child(self.set_folder(&library, cx)))
            .when(library.kind != LibraryKind::Music, |rows| rows.child(self.rules(&library, cx)))
            .child(div().flex().gap(px(8.)).mt(px(20.)).child(scan).child(div().flex_1()).child(remove))
    }
}

fn kind(library: &Library) -> SettingRow {
    let id = library.id;
    let mix = matches!(library.kind, LibraryKind::Movies | LibraryKind::Tv).then(|| {
        PushButton::new("mix", t("settings.mix")).on_click(move |_, window, cx| {
            confirm(
                t("settings.mix_title"),
                t("settings.mix_text"),
                t("settings.mix"),
                false,
                move |_, cx| change_folders(id, |library| library.kind = LibraryKind::Mixed, cx),
                window,
                cx,
            );
        })
    });
    SettingRow::new("settings.content").detail(kind_text(library.kind)).control(div().children(mix))
}

fn ask_remove_folder(id: LibraryId, path: &std::path::Path, window: &mut Window, cx: &mut App) {
    let path = path.to_owned();
    confirm(
        tr("settings.remove_folder", &[("path", &path.display())]),
        t("settings.remove_folder_text"),
        t("settings.remove"),
        false,
        move |_, cx| {
            let path = path.clone();
            let remove = move |library: &mut Library| {
                library.roots.retain(|root| root.path != path);
                library.set_info_folder.take_if(|folder| folder.starts_with(&path));
            };
            change_library(id, remove, cx);
        },
        window,
        cx,
    );
}

fn ask_remove(id: LibraryId, name: &str, window: &mut Window, cx: &mut App) {
    confirm(
        tr("settings.remove_library_title", &[("name", &name)]),
        t("settings.remove_library_text"),
        t("settings.remove"),
        true,
        move |window, cx| {
            let Some(app) = Backend::app(cx) else {
                toast_problem(t("command.demo"), window, cx);
                return;
            };
            window
                .spawn(cx, async move |cx| {
                    let removed = app.remove_library(id).await;
                    let _ = cx.update(|window, cx| match removed {
                        Ok(()) => toast(t("settings.library_removed"), window, cx),
                        Err(error) => toast_problem(error_text(&error), window, cx),
                    });
                })
                .detach();
        },
        window,
        cx,
    );
}
