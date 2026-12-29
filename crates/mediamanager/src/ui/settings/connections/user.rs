//! Whose watched state is taken over from Jellyfin or Emby. The key of the app belongs to no user there.

use gpui_kit::{Context, IntoElement, Render, Window};
use mm_domain::profile::MediaServer;
use mm_domain::servers::{ServerConnection, ServerUser};

use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::{PushButton, Segment, select};

pub struct UserRow {
    server: MediaServer,
    row: &'static str,
    /// Those of the server at this address.
    users: Option<(String, Vec<ServerUser>)>,
    is_asking: bool,
    is_wanted: bool,
    problem: Option<String>,
}

impl UserRow {
    pub fn new(server: MediaServer, row: &'static str) -> Self {
        Self { server, row, users: None, is_asking: false, is_wanted: false, problem: None }
    }

    fn connection(&self, cx: &Context<Self>) -> ServerConnection {
        settings(cx).servers.get(&self.server).cloned().unwrap_or_default()
    }

    fn choose(&mut self, user: Option<ServerUser>, cx: &mut Context<Self>) {
        self.problem = None;
        let server = self.server;
        change_settings(cx, |settings| {
            if let Some(connection) = settings.servers.get_mut(&server) {
                connection.user = user;
            }
        });
        cx.notify();
    }

    /// For work that cannot go on without a user.
    pub fn want(&mut self, cx: &mut Context<Self>) {
        self.is_wanted = true;
        self.ask(cx);
    }

    /// Asks the server for its users. Forgets the chosen one when it is gone.
    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.is_asking {
            return;
        }
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            return cx.notify();
        };
        (self.is_asking, self.problem) = (true, None);
        cx.notify();
        let connection = self.connection(cx);
        let answer = app.server_users(self.server, connection.clone());
        cx.spawn(async move |row, cx| {
            let answer = answer.await;
            let _ = row.update(cx, |row, cx| {
                row.is_asking = false;
                let is_wanted = std::mem::take(&mut row.is_wanted);
                cx.notify();
                // The answer is about what was there when it was asked.
                if row.connection(cx) != connection {
                    return;
                }
                let users = match answer {
                    Ok(users) => users,
                    Err(error) => return row.problem = Some(error_text(&error)),
                };
                if is_wanted && connection.user.is_none() {
                    row.problem = Some(t("connect.user_none").to_owned());
                }
                let gone = connection.user.filter(|user| !users.iter().any(|known| known.id == user.id));
                if let Some(user) = gone {
                    row.choose(None, cx);
                    row.problem = Some(tr("connect.user_gone", &[("name", &user.name)]));
                }
                row.users = Some((connection.address, users));
            });
        })
        .detach();
    }
}

impl Render for UserRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ServerConnection { address, user, .. } = self.connection(cx);
        let detail = match &user {
            _ if self.is_asking => t("connect.asking_users").to_owned(),
            Some(user) => tr("connect.user_chosen", &[("name", &user.name)]),
            None => t("connect.user_none").to_owned(),
        };
        let row = SettingRow::new(self.row).detail(detail).problem(self.problem.clone());
        let Some((_, users)) = self.users.as_ref().filter(|(known, _)| *known == address) else {
            let ask = PushButton::new("ask-users", t("connect.choose_user"))
                .disabled(self.is_asking)
                .on_click(cx.listener(|row, _, _, cx| row.ask(cx)));
            return row.control(ask);
        };
        let choices = users.iter().map(|known| {
            let (view, chosen) = (cx.weak_entity(), known.clone());
            Segment::new(known.name.clone(), user.as_ref().is_some_and(|user| user.id == known.id), move |_, cx| {
                let _ = view.update(cx, |row, cx| row.choose(Some(chosen.clone()), cx));
            })
        });
        row.control(select(self.row, t("connect.choose_user"), choices.collect(), cx))
    }
}
