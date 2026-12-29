//! A media server: where it is, its key, and how it calls the folders of the libraries.

use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use mm_app::{Secret, server_address};
use mm_domain::profile::MediaServer;
use mm_domain::servers::{PathMapping, ServerConnection, ServerUser};

use super::sync::{SyncRow, UserWanted};
use super::user::UserRow;
use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::{SettingRow, explanation};
use crate::ui::settings::sources::{KeyChanged, KeyField, Service};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

pub struct Server {
    kind: MediaServer,
    /// Row of the address.
    row: &'static str,
    detail: &'static str,
    /// Row that takes over what was watched there, with its explanation.
    import: (&'static str, &'static str),
    /// Row of the user, for servers whose key belongs to none.
    user: Option<&'static str>,
    example: &'static str,
    key: Service,
}

pub static SERVERS: [Server; 4] = [
    Server {
        kind: MediaServer::Jellyfin,
        row: "connect.jellyfin",
        import: ("connect.jellyfin_import", "connect.server_import_detail"),
        user: Some("connect.jellyfin_user"),
        detail: "connect.address_detail",
        example: "http://192.168.1.10:8096",
        key: Service {
            secret: Secret::Server(MediaServer::Jellyfin),
            name: "Jellyfin",
            row: "connect.jellyfin_key",
            not_set: "connect.jellyfin_not_set",
            placeholder: "settings.plain_key_placeholder",
            page: None,
        },
    },
    Server {
        kind: MediaServer::Emby,
        row: "connect.emby",
        import: ("connect.emby_import", "connect.server_import_detail"),
        user: Some("connect.emby_user"),
        detail: "connect.address_detail",
        example: "http://192.168.1.10:8096",
        key: Service {
            secret: Secret::Server(MediaServer::Emby),
            name: "Emby",
            row: "connect.emby_key",
            not_set: "connect.emby_not_set",
            placeholder: "settings.plain_key_placeholder",
            page: None,
        },
    },
    Server {
        kind: MediaServer::Plex,
        row: "connect.plex",
        import: ("connect.plex_import", "connect.plex_import_detail"),
        user: None,
        detail: "connect.address_detail",
        example: "http://192.168.1.10:32400",
        key: Service {
            secret: Secret::Server(MediaServer::Plex),
            name: "Plex",
            row: "connect.plex_key",
            not_set: "connect.plex_not_set",
            placeholder: "connect.plex_placeholder",
            page: Some("https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/"),
        },
    },
    Server {
        kind: MediaServer::Kodi,
        row: "connect.kodi",
        import: ("connect.kodi_import", "connect.kodi_import_detail"),
        user: None,
        detail: "connect.kodi_detail",
        example: "http://192.168.1.10:8080",
        key: Service {
            secret: Secret::Server(MediaServer::Kodi),
            name: "Kodi",
            row: "connect.kodi_key",
            not_set: "connect.kodi_not_set",
            placeholder: "connect.kodi_placeholder",
            page: None,
        },
    },
];

/// An address and the user there.
type Account = (String, Option<ServerUser>);

fn account(server: MediaServer, cx: &App) -> Account {
    settings(cx).servers.get(&server).map_or_default(|known| (known.address.clone(), known.user.clone()))
}

/// A folder of a library, and the field for its path on the server.
struct PathField {
    here: PathBuf,
    input: Entity<InputState>,
    _subscription: Subscription,
}

pub struct ServerRows {
    server: &'static Server,
    address: Entity<InputState>,
    /// What is in the field.
    typed: SharedString,
    /// Asks the keychain, so it is only there when there is an address.
    key: Option<(Entity<KeyField>, Subscription)>,
    paths: Vec<PathField>,
    user: Option<Entity<UserRow>>,
    watched: Entity<SyncRow>,
    /// Whose watched titles they are.
    account: Account,
    is_testing: bool,
    found: Option<String>,
    problem: Option<String>,
    _subscriptions: [Subscription; 4],
}

impl ServerRows {
    pub fn new(server: &'static Server, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = settings(cx).servers.get(&server.kind).map_or_else(String::new, |known| known.address.clone());
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(server.example).default_value(address));
        let (import, import_detail) = server.import;
        let watched = cx.new(|_| SyncRow::from_server(server.kind, import, import_detail));
        let user = server.user.map(|row| cx.new(|_| UserRow::new(server.kind, row)));
        let subscriptions = [
            cx.subscribe_in(&address, window, |rows, _, event, _, cx| match event {
                // Half an address could be the one of somebody else, who would get the key.
                InputEvent::Change => rows.address_changed(cx),
                InputEvent::Blur => drop(rows.store_address(cx)),
                InputEvent::PressEnter { .. } => rows.test(cx),
                InputEvent::Focus => {}
            }),
            cx.observe_global_in::<LibraryData>(window, Self::follow_libraries),
            cx.observe_global::<SettingsModel>(Self::follow_account),
            cx.subscribe(&watched, |rows, _, _: &UserWanted, cx| {
                if let Some(user) = &rows.user {
                    user.update(cx, UserRow::want);
                }
            }),
        ];
        let mut rows = Self {
            server,
            typed: address.read(cx).value(),
            address,
            key: None,
            paths: Vec::new(),
            user,
            watched,
            account: account(server.kind, cx),
            is_testing: false,
            found: None,
            problem: None,
            _subscriptions: subscriptions,
        };
        rows.follow_libraries(window, cx);
        rows
    }

    fn connection(&self, cx: &Context<Self>) -> ServerConnection {
        settings(cx).servers.get(&self.server.kind).cloned().unwrap_or_default()
    }

    fn follow_account(&mut self, cx: &mut Context<Self>) {
        let account = account(self.server.kind, cx);
        if self.account != account {
            self.account = account;
            self.watched.update(cx, SyncRow::forget);
        }
    }

    /// One field for each folder of the libraries. Those there are keep what is typed.
    fn follow_libraries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let libraries = LibraryData::global(cx).libraries().iter();
        let folders: Vec<_> = libraries.flat_map(|library| &library.roots).map(|root| root.path.clone()).collect();
        if folders.iter().eq(self.paths.iter().map(|field| &field.here)) {
            return;
        }
        let known = self.connection(cx).paths;
        let field = |here: PathBuf| {
            let there = known.iter().find(|mapping| mapping.here == here).map(|mapping| mapping.there.clone());
            let placeholder = here.display().to_string();
            let input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(placeholder).default_value(there.unwrap_or_default())
            });
            let folder = here.clone();
            let subscription = cx.subscribe(&input, move |rows, input, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let there = input.read(cx).value().trim().to_owned();
                    rows.store(cx, |connection| {
                        connection.paths.retain(|mapping| mapping.here != folder);
                        if !there.is_empty() {
                            connection.paths.push(PathMapping { here: folder.clone(), there });
                        }
                    });
                }
            });
            PathField { here, input, _subscription: subscription }
        };
        self.paths = folders.into_iter().map(field).collect();
        cx.notify();
    }

    /// Whether there is an address now that can be used.
    fn store_address(&mut self, cx: &mut Context<Self>) -> bool {
        let address = self.address.read(cx).value().trim().to_owned();
        let is_none = address.is_empty();
        if !is_none && server_address(&address).is_err() {
            self.problem = Some(t("connect.bad_address").to_owned());
            cx.notify();
            return false;
        }
        self.store(cx, |connection| {
            if connection.address != address {
                // Another server, with other users.
                (connection.address, connection.user) = (address, None);
            }
        });
        !is_none
    }

    fn store(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ServerConnection)) {
        let (kind, known) = (self.server.kind, self.connection(cx));
        let mut connection = known.clone();
        change(&mut connection);
        if connection != known {
            change_settings(cx, |settings| drop(settings.servers.insert(kind, connection)));
            self.forget_test(cx);
        }
    }

    fn address_changed(&mut self, cx: &mut Context<Self>) {
        // The field also says so when nothing changed, right after Enter.
        let typed = self.address.read(cx).value();
        if self.typed != typed {
            self.typed = typed;
            self.forget_test(cx);
        }
    }

    fn forget_test(&mut self, cx: &mut Context<Self>) {
        (self.found, self.problem) = (None, None);
        cx.notify();
    }

    fn test(&mut self, cx: &mut Context<Self>) {
        if self.is_testing || !self.store_address(cx) {
            return;
        }
        self.forget_test(cx);
        let connection = self.connection(cx);
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            cx.notify();
            return;
        };
        self.is_testing = true;
        cx.notify();
        let test = app.test_server(self.server.kind, connection.clone());
        cx.spawn(async move |rows, cx| {
            let result = test.await;
            let _ = rows.update(cx, |rows, cx| {
                rows.is_testing = false;
                // The answer is about what was there when it was asked.
                if rows.connection(cx) == connection {
                    match result {
                        Ok(check) => {
                            rows.problem = check.unknown_folders.first().map(|(here, there)| {
                                tr("connect.unknown_folder", &[("path", &here.display()), ("there", there)])
                            });
                            rows.found = Some(tr("connect.works", &[("name", &check.name)]));
                        }
                        Err(error) => rows.problem = Some(error_text(&error)),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn path_rows(&self, cx: &Context<Self>) -> SettingRow {
        let (size, name) = (theme(cx).text.body, self.server.key.name);
        let fields =
            self.paths.iter().enumerate().map(|(index, field)| {
                let label = field.here.display().to_string();
                let selector = format!("path {name} {index}");
                div().flex().items_center().gap(px(8.)).child(explanation(label.clone(), cx).flex_1().min_w_0()).child(
                    div().debug_selector(move || selector).flex_1().child(input(&field.input, cx).aria_label(label)),
                )
            });
        let fields: Vec<_> = fields.collect();
        SettingRow::new("connect.paths")
            .detail(t("connect.paths_detail"))
            .below(div().flex().flex_col().gap(px(8.)).text_size(size).children(fields))
    }
}

impl Render for ServerRows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = theme(cx).text.body;
        let (server, row) = (self.server, self.server.row);
        let is_empty = self.address.read(cx).value().trim().is_empty();
        let is_on = !self.connection(cx).address.is_empty();
        if is_on && self.key.is_none() {
            let key = cx.new(|cx| KeyField::new(&server.key, window, cx));
            let subscription = cx.subscribe(&key, |rows, _, event: &KeyChanged, cx| {
                if event.is_another {
                    rows.watched.update(cx, SyncRow::forget);
                }
            });
            self.key = Some((key, subscription));
        }
        let test = PushButton::new("test-server", t("connect.test"))
            .disabled(is_empty || self.is_testing)
            .on_click(cx.listener(|rows, _, _, cx| rows.test(cx)));
        let detail = match &self.found {
            Some(found) => found.clone(),
            None if self.is_testing => tr("settings.key_testing", &[("name", &server.key.name)]),
            None => t(server.detail).to_owned(),
        };
        let entry = div()
            .debug_selector(move || format!("address {row}"))
            .font_weight(FontWeight::NORMAL)
            .text_size(size)
            .child(input(&self.address, cx).aria_label(t(row)));
        let address = SettingRow::new(row).detail(detail).problem(self.problem.clone()).control(test).below(entry);
        let rest = is_on.then(|| {
            let paths = (!self.paths.is_empty()).then(|| self.path_rows(cx));
            // Belongs to the address above.
            div()
                .pl(px(24.))
                .children(self.key.as_ref().map(|(key, _)| key.clone()))
                .children(paths)
                .children(self.user.clone())
                .child(self.watched.clone())
        });
        div().id(row).child(address).children(rest)
    }
}
