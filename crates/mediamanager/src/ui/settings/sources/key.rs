//! The TMDB key: goes into the keychain and never comes back; the app only shows whether there is one.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, Window, div, px,
};
use mm_domain::metadata::Provider;

use crate::app::backend::{Backend, error_text};
use crate::app::i18n::t;
use crate::ui::settings::row::{SettingRow, explanation};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

/// Where TMDB shows its users their keys.
const KEY_PAGE: &str = "https://www.themoviedb.org/settings/api";

/// Whether TMDB accepts the key.
#[derive(PartialEq, Eq)]
enum Test {
    None,
    Running,
    Passed,
}

pub struct KeyField {
    /// `None` until the keychain answered.
    is_set: Option<bool>,
    input: Entity<InputState>,
    /// The field is open although there is a key.
    is_replacing: bool,
    is_busy: bool,
    problem: Option<String>,
    test: Test,
    _subscription: Subscription,
}

impl KeyField {
    /// Asks the keychain, which can bring up a dialog of the system: create it only when it is about to be shown.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t("settings.key_placeholder")));
        let subscription = cx.subscribe_in(&input, window, |field, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => field.save(window, cx),
            InputEvent::Change => {
                field.problem = None;
                cx.notify();
            }
            _ => {}
        });
        let app = Backend::app(cx);
        let is_set = app.is_none().then_some(false);
        if let Some(app) = app {
            cx.spawn(async move |field, cx| {
                let answer = app.has_api_key(Provider::Tmdb).await;
                let _ = field.update(cx, |field, cx| {
                    field.is_set = Some(*answer.as_ref().unwrap_or(&false));
                    field.problem = answer.err().map(|error| error_text(&error));
                    cx.notify();
                });
            })
            .detach();
        }
        Self {
            is_set,
            input,
            is_replacing: false,
            is_busy: false,
            problem: None,
            test: Test::None,
            _subscription: subscription,
        }
    }

    pub fn is_set(&self) -> bool {
        self.is_set == Some(true)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.input.read(cx).value().trim().to_owned();
        if !key.is_empty() {
            self.store(key, window, cx);
        }
    }

    /// An empty key removes the one there is.
    fn store(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            cx.notify();
            return;
        };
        let is_set = !key.is_empty();
        self.is_busy = true;
        self.problem = None;
        self.test = Test::None;
        cx.notify();
        cx.spawn_in(window, async move |field, cx| {
            let result = app.set_api_key(Provider::Tmdb, key).await;
            let _ = field.update_in(cx, |field, window, cx| {
                field.is_busy = false;
                match result {
                    Ok(()) => {
                        field.is_set = Some(is_set);
                        field.is_replacing = false;
                        field.input.update(cx, |input, cx| input.set_value("", window, cx));
                        if is_set {
                            field.test(cx);
                        }
                    }
                    Err(error) => field.problem = Some(error_text(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks TMDB whether it accepts the stored key.
    fn test(&mut self, cx: &mut Context<Self>) {
        let Some(app) = Backend::app(cx) else { return };
        self.is_busy = true;
        self.problem = None;
        self.test = Test::Running;
        cx.notify();
        cx.spawn(async move |field, cx| {
            let result = app.test_api_key(Provider::Tmdb).await;
            let _ = field.update(cx, |field, cx| {
                field.is_busy = false;
                field.test = if result.is_ok() { Test::Passed } else { Test::None };
                field.problem = result.err().map(|error| error_text(&error));
                cx.notify();
            });
        })
        .detach();
    }

    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = PushButton::new("key-page", t("settings.get_key")).quiet().with_icon("external-link").on_click(
            |_, _, cx| {
                cx.open_url(KEY_PAGE);
            },
        );
        let replace =
            PushButton::new("replace-key", t("settings.replace_key")).on_click(cx.listener(|field, _, window, cx| {
                field.is_replacing = true;
                field.input.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }));
        let remove = PushButton::new("remove-key", t("settings.remove_key"))
            .quiet()
            .disabled(self.is_busy)
            .on_click(cx.listener(|field, _, window, cx| field.store(String::new(), window, cx)));
        let test = PushButton::new("test-key", t("settings.test_key"))
            .disabled(self.is_busy)
            .on_click(cx.listener(|field, _, _, cx| field.test(cx)));
        div().flex().gap(px(8.)).map(|row| {
            if self.is_set() && !self.is_replacing {
                row.child(remove).child(replace).child(test)
            } else {
                row.child(page)
            }
        })
    }
}

impl Render for KeyField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let is_open = self.is_set.is_some() && (!self.is_set() || self.is_replacing);
        let is_empty = self.input.read(cx).value().trim().is_empty();
        let entry = is_open.then(|| {
            let save = PushButton::new("save-key", t("settings.save_key"))
                .disabled(is_empty || self.is_busy)
                .on_click(cx.listener(|field, _, window, cx| field.save(window, cx)));
            let cancel = self.is_replacing.then(|| {
                PushButton::new("cancel-key", t("common.cancel")).quiet().on_click(cx.listener(
                    |field, _, window, cx| {
                        field.is_replacing = false;
                        field.input.update(cx, |input, cx| input.set_value("", window, cx));
                        cx.notify();
                    },
                ))
            });
            div()
                .debug_selector(|| "key entry".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().child(input(&self.input, cx).aria_label(t("settings.tmdb_key"))))
                .children(cancel)
                .child(save)
        });
        let row = SettingRow::new("settings.tmdb_key").problem(self.problem.clone()).control(self.buttons(cx));
        let row = match self.is_set {
            Some(true) if self.test == Test::Running => row.detail(t("settings.key_testing")),
            Some(true) if self.test == Test::Passed => row.detail(t("settings.key_works")),
            Some(true) => row.detail(t("settings.key_set")),
            Some(false) => row.detail(t("settings.key_not_set")),
            None => row.detail(t("settings.key_loading")),
        };
        let note = div().mt(px(6.)).child(explanation(t("settings.keychain"), cx));
        row.below(div().font_weight(FontWeight::NORMAL).text_size(theme.text.body).children(entry).child(note))
    }
}
