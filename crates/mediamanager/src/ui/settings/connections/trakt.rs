//! Trakt: the user's own app there, the login, and what is compared in which direction.

use std::time::Duration;

use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Task, Window, div, px,
};
use mm_app::{DeviceCode, Error, LoginState, Secret, TRAKT_APPS_URL};
use mm_domain::jobs::ErrorCode;
use mm_domain::metadata::Provider;
use mm_domain::servers::SyncDirection;

use super::sync::SyncRow;
use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::SettingRow;
use crate::ui::settings::sources::{KeyChanged, KeyField, Service};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, segments};

/// What Trakt wants when the questions came too fast.
const SLOWER: Duration = Duration::from_secs(5);

static TRAKT: Service = Service {
    secret: Secret::Source(Provider::Trakt),
    name: "Trakt",
    row: "connect.trakt_key",
    not_set: "connect.trakt_not_set",
    placeholder: "connect.trakt_placeholder",
    page: Some(TRAKT_APPS_URL),
};

enum LoginStep {
    /// The keychain has not answered yet.
    Unknown,
    Out,
    /// Waits for Trakt.
    Busy,
    /// The user has to confirm the code. Dropping the task stops the questions.
    Code(DeviceCode, #[expect(dead_code, reason = "it runs as long as it is kept")] Task<()>),
    In,
}

pub struct TraktRows {
    key: Entity<KeyField>,
    sync: Entity<SyncRow>,
    login: LoginStep,
    problem: Option<String>,
    _subscription: Subscription,
}

impl TraktRows {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| KeyField::new(&TRAKT, window, cx));
        let subscription = cx.subscribe(&key, |rows, _, _: &KeyChanged, cx| rows.ask_login(cx));
        let sync = cx.new(|_| {
            SyncRow::new("connect.trakt_sync", "connect.trakt_sync_detail", "connect.log_in_first", |app, _, _| {
                app.plan_trakt_sync()
            })
        });
        Self { key, sync, login: LoginStep::Unknown, problem: None, _subscription: subscription }
    }

    fn ask_login(&mut self, cx: &mut Context<Self>) {
        self.login = LoginStep::Unknown;
        let Some(app) = Backend::app(cx) else { return };
        cx.spawn(async move |rows, cx| {
            let answer = app.is_logged_in_at_trakt().await;
            let _ = rows.update(cx, |rows, cx| {
                rows.login = if matches!(answer, Ok(true)) { LoginStep::In } else { LoginStep::Out };
                rows.problem = answer.err().map(|error| error_text(&error));
                cx.notify();
            });
        })
        .detach();
    }

    fn log_in(&mut self, cx: &mut Context<Self>) {
        let Some(app) = Backend::app(cx) else { return };
        (self.login, self.problem) = (LoginStep::Busy, None);
        cx.notify();
        cx.spawn(async move |rows, cx| {
            let code = app.trakt_code().await;
            let _ = rows.update(cx, |rows, cx| {
                match code {
                    Ok(code) => {
                        cx.open_url(&code.url);
                        rows.login = LoginStep::Code(code.clone(), Self::wait_for_user(code, cx));
                    }
                    Err(error) => rows.fail(error_text(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn wait_for_user(code: DeviceCode, cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |rows, cx| {
            let (mut pause, end) = (code.interval, cx.background_executor().now() + code.valid_for);
            let problem = loop {
                cx.background_executor().timer(pause).await;
                if cx.background_executor().now() >= end {
                    break Some(t("connect.login_ended").to_owned());
                }
                let Ok(Some(app)) = rows.update(cx, |_, cx| Backend::app(cx)) else { return };
                match app.try_trakt_login(code.clone()).await {
                    Ok(LoginState::Waiting) => {}
                    Ok(LoginState::SlowDown) => pause += SLOWER,
                    Ok(LoginState::Done) => break None,
                    Ok(LoginState::Ended) => break Some(t("connect.login_ended").to_owned()),
                    // The connection may be back before the code ends.
                    Err(Error::Provider(error)) if error.code() == ErrorCode::Network => {}
                    Err(error) => break Some(error_text(&error)),
                }
            };
            let _ = rows.update(cx, |rows, cx| {
                match problem {
                    Some(problem) => rows.fail(problem),
                    None => rows.login = LoginStep::In,
                }
                cx.notify();
            });
        })
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some(app) = Backend::app(cx) else { return };
        self.login = LoginStep::Busy;
        cx.notify();
        cx.spawn(async move |rows, cx| {
            let _ = app.cancel_trakt_login().await;
            // The user may have confirmed just before.
            let _ = rows.update(cx, Self::ask_login);
        })
        .detach();
    }

    fn fail(&mut self, problem: String) {
        (self.login, self.problem) = (LoginStep::Out, Some(problem));
    }

    fn log_out(&mut self, cx: &mut Context<Self>) {
        let Some(app) = Backend::app(cx) else { return };
        self.login = LoginStep::Busy;
        cx.notify();
        cx.spawn(async move |rows, cx| {
            let result = app.leave_trakt().await;
            let _ = rows.update(cx, |rows, cx| {
                rows.login = if result.is_ok() { LoginStep::Out } else { LoginStep::In };
                rows.problem = result.err().map(|error| error_text(&error));
                cx.notify();
            });
        })
        .detach();
    }

    fn login_row(&self, cx: &Context<Self>) -> SettingRow {
        let row = SettingRow::new("connect.trakt_login").problem(self.problem.clone());
        let log_in = |is_ready: bool| {
            PushButton::new("log-in", t("connect.log_in"))
                .disabled(!is_ready)
                .on_click(cx.listener(|rows, _, _, cx| rows.log_in(cx)))
        };
        match &self.login {
            LoginStep::Unknown => row.detail(t("settings.key_loading")),
            LoginStep::Busy => row.detail(tr("settings.key_testing", &[("name", &TRAKT.name)])).control(log_in(false)),
            LoginStep::Out => row.detail(t("connect.logged_out")).control(log_in(true)),
            LoginStep::In => row.detail(t("connect.logged_in")).control(
                PushButton::new("log-out", t("connect.log_out"))
                    .quiet()
                    .on_click(cx.listener(|rows, _, _, cx| rows.log_out(cx))),
            ),
            LoginStep::Code(code, _) => {
                let (url, theme) = (code.url.clone(), theme(cx));
                let cancel = PushButton::new("cancel-login", t("common.cancel"))
                    .quiet()
                    .on_click(cx.listener(|rows, _, _, cx| rows.cancel(cx)));
                let open = PushButton::new("open-login", t("connect.open_page"))
                    .with_icon("external-link")
                    .on_click(move |_, _, cx| cx.open_url(&url));
                let shown = div()
                    .debug_selector(|| "trakt code".into())
                    .text_size(theme.text.h2)
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(code.user_code.clone()));
                row.detail(tr("connect.enter_code", &[("url", &code.url)]))
                    .control(div().flex().gap(px(8.)).child(cancel).child(open))
                    .below(shown)
            }
        }
    }
}

fn direction(cx: &Context<TraktRows>) -> SettingRow {
    let (row, current) = ("connect.trakt_direction", settings(cx).trakt_direction);
    let choices = [
        (SyncDirection::FromTrakt, "connect.from_trakt"),
        (SyncDirection::ToTrakt, "connect.to_trakt"),
        (SyncDirection::Both, "connect.both_ways"),
    ];
    let choices = choices.map(|(direction, text)| {
        Segment::new(t(text), direction == current, move |_, cx| {
            change_settings(cx, |settings| settings.trakt_direction = direction);
        })
    });
    SettingRow::new(row).detail(t("connect.trakt_direction_detail")).control(segments(
        "trakt-direction",
        t(row),
        choices.into(),
        cx,
    ))
}

impl Render for TraktRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let login = self.key.read(cx).is_set().then(|| self.login_row(cx));
        div().child(self.key.clone()).children(login).child(direction(cx)).child(self.sync.clone())
    }
}
