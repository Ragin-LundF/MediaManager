//! A new library: first its folder, then what the app guessed from it, to be corrected.

use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};

use super::folders::{choose_folder, guess_kind};
use super::kind_text;
use super::looks::COLORS;
use crate::app::add_library::first_icon;
use crate::app::backend::{self, Backend, error_text};
use crate::app::i18n::{self, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::settings::row::{explanation, result_box, section, trouble};
use crate::ui::settings::sources::language_choices;
use crate::ui::widgets::controls::{PushButton, Segment, field, input, segments, select};

/// The library is stored and among the others.
pub struct Added;

struct Draft {
    folder: PathBuf,
    kind: LibraryKind,
    language: &'static str,
}

/// A button, and after a folder was chosen a small form.
pub struct NewLibrary {
    draft: Option<Draft>,
    name: Entity<InputState>,
    /// Reads the library as soon as it exists.
    scan: bool,
    is_saving: bool,
    problem: Option<String>,
    _subscription: Subscription,
}

impl EventEmitter<Added> for NewLibrary {}

impl NewLibrary {
    pub fn new(scan: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&name, window, |new, _, event, _, cx| match event {
            InputEvent::PressEnter { .. } => new.save(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self { draft: None, name, scan, is_saving: false, problem: None, _subscription: subscription }
    }

    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    fn choose(window: &mut Window, cx: &mut Context<Self>) {
        let chosen = choose_folder(cx);
        cx.spawn_in(window, async move |new, cx| {
            let Some(folder) = chosen.await else { return };
            let path = folder.clone();
            let kind = cx.background_spawn(async move { guess_kind(&path) }).await;
            let _ = new.update_in(cx, |new, window, cx| {
                let name = folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
                new.name.update(cx, |input, cx| {
                    input.set_value(name, window, cx);
                    input.focus(window, cx);
                });
                new.problem = None;
                new.draft = Some(Draft { folder, kind, language: if i18n::is_german() { "de" } else { "en" } });
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let Some(draft) = self.draft.as_ref().filter(|_| !name.is_empty() && !self.is_saving) else { return };
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            cx.notify();
            return;
        };
        let known = LibraryData::global(cx).libraries();
        let color = COLORS.iter().find(|(color, _)| known.iter().all(|library| library.color != *color));
        let library = Library {
            id: LibraryId::NEW,
            name,
            kind: draft.kind,
            color: color.unwrap_or(&COLORS[known.len() % COLORS.len()]).0.to_owned(),
            icon: first_icon(draft.kind).to_owned(),
            roots: vec![LibraryRoot { id: RootId::NEW, path: draft.folder.clone() }],
            metadata_language: draft.language.to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        let scan = self.scan;
        self.is_saving = true;
        cx.notify();
        cx.spawn(async move |new, cx| {
            let result = app.save_library(library).await;
            if let Ok(id) = result {
                backend::reload_libraries(&app, cx).await;
                if scan {
                    app.start_scan(id);
                }
            }
            let _ = new.update(cx, |new, cx| {
                new.is_saving = false;
                match result {
                    Ok(_) => {
                        new.draft = None;
                        new.problem = None;
                        cx.emit(Added);
                    }
                    Err(error) => new.problem = Some(error_text(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn form(&self, draft: &Draft, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let kind = |text, kind| {
            let view = view.clone();
            Segment::new(text, draft.kind == kind, move |_, cx| {
                view.update(cx, |new, cx| {
                    new.draft.iter_mut().for_each(|draft| draft.kind = kind);
                    cx.notify();
                });
            })
        };
        let kinds = [LibraryKind::Movies, LibraryKind::Tv, LibraryKind::Mixed, LibraryKind::Music];
        let kinds = kinds.map(|of| kind(kind_text(of), of)).into();
        let languages = {
            let view = view.clone();
            language_choices(draft.language, move |code, cx| {
                view.update(cx, |new, cx| {
                    new.draft.iter_mut().for_each(|draft| draft.language = code);
                    cx.notify();
                });
            })
        };
        let is_nameless = self.name.read(cx).value().trim().is_empty();
        let cancel = PushButton::new("cancel", t("common.cancel")).quiet().on_click(cx.listener(|new, _, _, cx| {
            new.draft = None;
            new.problem = None;
            cx.notify();
        }));
        let other = PushButton::new("other-folder", t("settings.other_folder"))
            .on_click(cx.listener(|_, _, window, cx| Self::choose(window, cx)));
        let save = PushButton::new("save-library", t("settings.add_library"))
            .primary()
            .disabled(is_nameless || self.is_saving)
            .on_click(cx.listener(|new, _, _, cx| new.save(cx)));
        let folder = tr("settings.folder", &[("path", &draft.folder.display())]);
        let hint: SharedString = match draft.kind {
            LibraryKind::Music => format!("{} {}", t("music.kind_hint"), t("music.read_only")).into(),
            _ => t("settings.kind_hint").into(),
        };
        let language = select("language", t("settings.metadata_language"), languages, cx);
        result_box(cx)
            .debug_selector(|| "new library".into())
            .child(section(t("settings.new_library"), cx).mt(px(0.)))
            .child(explanation(folder, cx).mb(px(12.)))
            .children(self.problem.clone().map(|problem| trouble(problem, cx).mb(px(12.))))
            .child(field(t("settings.name"), input(&self.name, cx).aria_label(t("settings.name")), None, cx))
            .child(field(
                t("settings.content"),
                div().flex().child(segments("kind", t("settings.content"), kinds, cx)),
                Some(hint),
                cx,
            ))
            .child(field(t("settings.metadata_language"), div().flex().child(language), None, cx))
            .child(div().flex().gap(px(8.)).mt(px(14.)).child(other).child(div().flex_1()).child(cancel).child(save))
    }
}

impl Render for NewLibrary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.draft {
            Some(draft) => div().child(self.form(draft, cx)),
            None => div().flex().child(
                PushButton::new("add-library", t("settings.add_library"))
                    .large()
                    .with_icon("folder-plus")
                    .on_click(cx.listener(|_, _, window, cx| Self::choose(window, cx))),
            ),
        }
    }
}
