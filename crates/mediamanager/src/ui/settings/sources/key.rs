//! The key for a source: goes into the keychain and never comes back; the app only shows whether there is one.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div, px,
};
use mm_app::{DISCOGS_TOKEN_URL, OPENSUBTITLES_KEY_URL, Secret};
use mm_domain::metadata::Provider;

use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::settings::row::SettingRow;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

/// A source or server that needs a key.
pub struct Service {
    pub secret: Secret,
    pub name: &'static str,
    pub row: &'static str,
    /// Text key: what is missing without the key.
    pub not_set: &'static str,
    pub placeholder: &'static str,
    /// Where users get their keys.
    pub page: Option<&'static str>,
}

/// The keychain answered, or has another key now.
pub struct KeyChanged {
    pub is_another: bool,
}

impl EventEmitter<KeyChanged> for KeyField {}

pub static TMDB: Service = Service {
    secret: Secret::Source(Provider::Tmdb),
    name: "TMDB",
    row: "settings.tmdb_key",
    not_set: "settings.key_not_set",
    placeholder: "settings.key_placeholder",
    page: Some("https://www.themoviedb.org/settings/api"),
};
pub static TVDB: Service = Service {
    secret: Secret::Source(Provider::Tvdb),
    name: "TheTVDB",
    row: "settings.tvdb_key",
    not_set: "settings.tvdb_not_set",
    placeholder: "settings.tvdb_placeholder",
    page: Some("https://www.thetvdb.com/dashboard/account/apikey"),
};
pub static FANART_TV: Service = Service {
    secret: Secret::Source(Provider::FanartTv),
    name: "fanart.tv",
    row: "settings.fanart_key",
    not_set: "settings.fanart_not_set",
    placeholder: "settings.fanart_placeholder",
    page: Some("https://fanart.tv/get-an-api-key/"),
};
pub static OMDB: Service = Service {
    secret: Secret::Source(Provider::Omdb),
    name: "OMDb",
    row: "settings.omdb_key",
    not_set: "settings.omdb_not_set",
    placeholder: "settings.plain_key_placeholder",
    page: Some("https://www.omdbapi.com/apikey.aspx"),
};
pub static THEAUDIODB: Service = Service {
    secret: Secret::Source(Provider::TheAudioDb),
    name: "TheAudioDB",
    row: "settings.audiodb_key",
    not_set: "settings.audiodb_not_set",
    placeholder: "settings.plain_key_placeholder",
    page: Some("https://www.theaudiodb.com/pricing"),
};
pub static DISCOGS: Service = Service {
    secret: Secret::Source(Provider::Discogs),
    name: "Discogs",
    row: "settings.discogs_key",
    not_set: "settings.discogs_not_set",
    placeholder: "settings.discogs_placeholder",
    page: Some(DISCOGS_TOKEN_URL),
};

pub static SUBTITLES: Service = Service {
    secret: Secret::Subtitles,
    name: "OpenSubtitles.com",
    row: "settings.subtitle_key",
    not_set: "settings.subtitle_key_not_set",
    placeholder: "settings.plain_key_placeholder",
    page: Some(OPENSUBTITLES_KEY_URL),
};
pub static SUBTITLE_ACCOUNT: Service = Service {
    secret: Secret::SubtitleAccount,
    name: "OpenSubtitles.com",
    row: "settings.subtitle_account",
    not_set: "settings.subtitle_account_not_set",
    placeholder: "settings.subtitle_account_placeholder",
    page: None,
};

/// Whether the source accepts the key.
#[derive(PartialEq, Eq)]
enum Test {
    None,
    Running,
    Passed,
}

pub struct KeyField {
    service: &'static Service,
    /// `None` until the keychain answered.
    is_set: Option<bool>,
    input: Entity<InputState>,
    /// The account has a name in front of its password.
    user: Option<Entity<InputState>>,
    /// The field is open although there is a key.
    is_replacing: bool,
    is_busy: bool,
    problem: Option<String>,
    test: Test,
    _subscriptions: Vec<Subscription>,
}

impl KeyField {
    /// Asks the keychain, which can bring up a dialog of the system: create it only when it is about to be shown.
    pub fn new(service: &'static Service, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t(service.placeholder)));
        let subscription = cx.subscribe_in(&input, window, |field, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => field.save(window, cx),
            InputEvent::Change => {
                field.problem = None;
                cx.notify();
            }
            _ => {}
        });
        let user = (service.secret == Secret::SubtitleAccount)
            .then(|| cx.new(|cx| InputState::new(window, cx).placeholder(t("settings.subtitle_user"))));
        let mut subscriptions = vec![subscription];
        subscriptions.extend(user.as_ref().map(|user| {
            cx.subscribe_in(user, window, |field, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => field.input.update(cx, |input, cx| input.focus(window, cx)),
                InputEvent::Change => {
                    field.problem = None;
                    cx.notify();
                }
                _ => {}
            })
        }));
        let app = Backend::app(cx);
        let is_set = app.is_none().then_some(false);
        if let Some(app) = app {
            cx.spawn(async move |field, cx| {
                let answer = app.has_api_key(service.secret.clone()).await;
                let _ = field.update(cx, |field, cx| {
                    field.is_set = Some(*answer.as_ref().unwrap_or(&false));
                    field.problem = answer.err().map(|error| error_text(&error));
                    cx.emit(KeyChanged { is_another: false });
                    cx.notify();
                });
            })
            .detach();
        }
        Self {
            service,
            is_set,
            input,
            user,
            is_replacing: false,
            is_busy: false,
            problem: None,
            test: Test::None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_set(&self) -> bool {
        self.is_set == Some(true)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_incomplete(cx) {
            return;
        }
        let mut key = self.input.read(cx).value().trim().to_owned();
        if let Some(user) = &self.user {
            let user = user.read(cx).value().trim().to_owned();
            // The first space divides them.
            if user.contains(char::is_whitespace) {
                self.problem = Some(t("settings.subtitle_user_spaces").to_owned());
                return cx.notify();
            }
            key = format!("{user} {key}");
        }
        self.store(key, window, cx);
    }

    fn is_incomplete(&self, cx: &Context<Self>) -> bool {
        self.inputs().any(|input| input.read(cx).value().trim().is_empty())
    }

    fn inputs(&self) -> impl Iterator<Item = &Entity<InputState>> {
        self.user.iter().chain([&self.input])
    }

    fn clear(&self, window: &mut Window, cx: &mut Context<Self>) {
        for input in self.inputs() {
            input.update(cx, |input, cx| input.set_value("", window, cx));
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
        let secret = self.service.secret.clone();
        cx.spawn_in(window, async move |field, cx| {
            let result = app.set_api_key(secret, key).await;
            let _ = field.update_in(cx, |field, window, cx| {
                field.is_busy = false;
                match result {
                    Ok(()) => {
                        field.is_set = Some(is_set);
                        field.is_replacing = false;
                        field.clear(window, cx);
                        cx.emit(KeyChanged { is_another: true });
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

    /// Asks the source whether it accepts the stored key. A server is tested with its address, elsewhere.
    fn test(&mut self, cx: &mut Context<Self>) {
        let (Some(app), Secret::Source(provider)) = (Backend::app(cx), self.service.secret.clone()) else { return };
        self.is_busy = true;
        self.problem = None;
        self.test = Test::Running;
        cx.notify();
        cx.spawn(async move |field, cx| {
            let result = app.test_api_key(provider).await;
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
        let page = self.service.page.map(|page| {
            PushButton::new("key-page", t("settings.get_key"))
                .quiet()
                .with_icon("external-link")
                .on_click(move |_, _, cx| cx.open_url(page))
        });
        let replace =
            PushButton::new("replace-key", t("settings.replace_key")).on_click(cx.listener(|field, _, window, cx| {
                field.is_replacing = true;
                let first = field.user.as_ref().unwrap_or(&field.input);
                first.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }));
        let remove = PushButton::new("remove-key", t("settings.remove_key"))
            .quiet()
            .disabled(self.is_busy)
            .on_click(cx.listener(|field, _, window, cx| field.store(String::new(), window, cx)));
        let test = matches!(self.service.secret, Secret::Source(_)).then(|| {
            PushButton::new("test-key", t("settings.test_key"))
                .disabled(self.is_busy)
                .on_click(cx.listener(|field, _, _, cx| field.test(cx)))
        });
        div().flex().gap(px(8.)).map(|row| {
            if self.is_set() && !self.is_replacing {
                row.child(remove).child(replace).children(test)
            } else {
                row.children(page)
            }
        })
    }
}

impl Render for KeyField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, service) = (theme(cx), self.service);
        let is_open = self.is_set.is_some() && (!self.is_set() || self.is_replacing);
        let is_incomplete = self.is_incomplete(cx);
        let label = t(if self.user.is_some() { service.placeholder } else { service.row });
        let entry = is_open.then(|| {
            let save = PushButton::new("save-key", t("settings.save_key"))
                .disabled(is_incomplete || self.is_busy)
                .on_click(cx.listener(|field, _, window, cx| field.save(window, cx)));
            let cancel = self.is_replacing.then(|| {
                PushButton::new("cancel-key", t("common.cancel")).quiet().on_click(cx.listener(
                    |field, _, window, cx| {
                        field.is_replacing = false;
                        field.clear(window, cx);
                        cx.notify();
                    },
                ))
            });
            div()
                .debug_selector(|| format!("entry {}", service.row))
                .flex()
                .items_center()
                .gap(px(8.))
                .children(self.user.as_ref().map(|user| {
                    div()
                        .debug_selector(|| "subtitle-user".into())
                        .flex_1()
                        .child(input(user, cx).aria_label(t("settings.subtitle_user")))
                }))
                .child(div().flex_1().child(input(&self.input, cx).aria_label(label)))
                .children(cancel)
                .child(save)
        });
        let row = SettingRow::new(service.row).problem(self.problem.clone()).control(self.buttons(cx));
        let row = match self.is_set {
            Some(true) if self.test == Test::Running => {
                row.detail(tr("settings.key_testing", &[("name", &service.name)]))
            }
            Some(true) if self.test == Test::Passed => row.detail(tr("settings.key_works", &[("name", &service.name)])),
            Some(true) => row.detail(t("settings.key_set")),
            Some(false) => row.detail(t(service.not_set)),
            None => row.detail(t("settings.key_loading")),
        };
        let body = theme.text.body;
        match entry {
            Some(entry) => row.below(div().font_weight(FontWeight::NORMAL).text_size(body).child(entry)),
            None => row,
        }
    }
}
