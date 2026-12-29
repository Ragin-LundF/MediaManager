//! Compares with another service, says what would change, and changes it only when the user agrees.

use std::ops::Range;

use gpui_kit::{
    ClipboardItem, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, px, uniform_list,
};
use mm_app::{App, Error, NotFound, ProviderError, Reply, StopComparing, SyncPlan, WhyNotFound};
use mm_domain::profile::MediaServer;

use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::settings::edits::settings;
use crate::ui::settings::row::SettingRow;
use crate::ui::theme::theme;
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::PushButton;

/// More than these titles need scrolling.
const MOST_LINES: u16 = 8;

/// The server does not know whose watched state is meant.
pub struct UserWanted;

type Compare = Box<dyn Fn(&App, StopComparing, &gpui_kit::App) -> Reply<SyncPlan>>;

pub struct SyncRow {
    row: &'static str,
    detail: &'static str,
    /// Text key: what to do when the service does not let the app in.
    refused: &'static str,
    compare: Compare,
    /// `None` for Trakt.
    server: Option<MediaServer>,
    /// Ends the comparison that is under way.
    stop: StopComparing,
    is_comparing: bool,
    /// What is compared now is about another account or server than the one that is set.
    is_outdated: bool,
    /// What the other side has and the library has not.
    not_found: Vec<String>,
    is_list_open: bool,
    news: Option<String>,
    problem: Option<String>,
}

impl SyncRow {
    pub fn new(
        row: &'static str,
        detail: &'static str,
        refused: &'static str,
        compare: impl Fn(&App, StopComparing, &gpui_kit::App) -> Reply<SyncPlan> + 'static,
    ) -> Self {
        Self {
            row,
            detail,
            refused,
            compare: Box::new(compare),
            server: None,
            stop: StopComparing::default(),
            is_comparing: false,
            is_outdated: false,
            not_found: Vec::new(),
            is_list_open: false,
            news: None,
            problem: None,
        }
    }

    /// What a media server knows to be watched.
    pub fn from_server(server: MediaServer, row: &'static str, detail: &'static str) -> Self {
        let compare = move |app: &App, stop, cx: &gpui_kit::App| {
            if server == MediaServer::Kodi {
                return app.plan_kodi_import();
            }
            let connection = settings(cx).servers.get(&server).cloned().unwrap_or_default();
            app.plan_server_import(server, connection, stop)
        };
        let mut import = Self::new(row, detail, "error.unauthorized", compare);
        import.server = Some(server);
        import
    }

    /// Jellyfin, Emby or Plex, whose long lists can be cancelled.
    fn is_import(&self) -> bool {
        self.server.is_some_and(|server| server != MediaServer::Kodi)
    }

    /// The user, the address or the key is another one now: what was found belongs to the one before.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.is_outdated = true;
        self.stop.stop();
        (self.news, self.problem) = (None, None);
        (self.not_found, self.is_list_open) = (Vec::new(), false);
        cx.notify();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.news, self.problem) = (None, None);
        (self.not_found, self.is_list_open) = (Vec::new(), false);
        cx.notify();
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            return;
        };
        (self.is_comparing, self.is_outdated) = (true, false);
        self.stop = StopComparing::default();
        let plan = (self.compare)(&app, self.stop.clone(), cx);
        cx.spawn_in(window, async move |row, cx| {
            let plan = plan.await;
            let _ = row.update_in(cx, |row, window, cx| {
                row.is_comparing = false;
                cx.notify();
                if row.is_outdated {
                    return;
                }
                row.not_found = plan.as_ref().map_or_default(|plan| plan.not_found().iter().map(line_of).collect());
                match plan {
                    Ok(plan) if plan.is_empty() => {
                        let same = t(if row.is_import() { "connect.nothing_new" } else { "connect.same" }).to_owned();
                        row.news = Some([same].into_iter().chain(left(&plan)).collect::<Vec<_>>().join(" "));
                    }
                    Ok(plan) => row.ask(plan, window, cx),
                    Err(Error::Provider(ProviderError::MissingKey | ProviderError::RejectedKey)) => {
                        row.problem = Some(t(row.refused).to_owned());
                    }
                    Err(Error::Stopped) => {}
                    Err(Error::NoServerUser) => cx.emit(UserWanted),
                    Err(error) => row.problem = Some(error_text(&error)),
                }
            });
        })
        .detach();
    }

    /// Names whose watched titles they are.
    fn question(&self, cx: &gpui_kit::App) -> String {
        match self.server {
            None => t("connect.ask").to_owned(),
            Some(MediaServer::Kodi) => t("connect.ask_kodi").to_owned(),
            Some(MediaServer::Plex) => t("connect.ask_plex").to_owned(),
            Some(server) => {
                let user = settings(cx).servers.get(&server).and_then(|known| known.user.as_ref());
                let user = user.map_or("", |user| user.name.as_str());
                let server = if server == MediaServer::Emby { "Emby" } else { "Jellyfin" };
                tr("connect.ask_user", &[("name", &user), ("server", &server)])
            }
        }
    }

    /// The titles that the library has not, behind a button.
    fn missing(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.not_found.len();
        let text = if self.is_list_open {
            t("connect.hide_missing").to_owned()
        } else {
            tr("connect.show_missing", &[("n", &count)])
        };
        let toggle = PushButton::new("show-missing", text).quiet().on_click(cx.listener(|row, _, _, cx| {
            row.is_list_open = !row.is_list_open;
            cx.notify();
        }));
        let copy = PushButton::new("copy-missing", t("connect.copy_missing")).quiet().on_click(cx.listener(
            |row, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(row.not_found.join("\n")));
                row.news = Some(t("common.copied").to_owned());
                cx.notify();
            },
        ));
        let list = self.is_list_open.then(|| {
            let line = theme(cx).text.body * 1.7;
            let titles = cx.processor(move |row, lines: Range<usize>, _, _| {
                let titles = row.not_found.get(lines).unwrap_or_default().iter();
                titles.map(|title| div().h(line).truncate().child(title.clone())).collect::<Vec<_>>()
            });
            let shown = u16::try_from(count).unwrap_or(MOST_LINES).min(MOST_LINES);
            div()
                .debug_selector(|| "missing titles".into())
                .text_size(theme(cx).text.body)
                .child(uniform_list("missing", count, titles).h(line * f32::from(shown)))
        });
        let buttons = div().flex().gap(px(8.)).child(toggle).children(self.is_list_open.then_some(copy));
        div().flex().flex_col().gap(px(8.)).child(buttons).children(list)
    }

    fn ask(&self, plan: SyncPlan, window: &mut Window, cx: &mut Context<Self>) {
        let (row, text) = (cx.weak_entity(), plan_text(&plan));
        let start = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let Some(app) = Backend::app(cx) else { return };
            let started = app.start_sync(plan.clone());
            let _ = row.update(cx, |row, cx| {
                match started {
                    Ok(_) => row.news = Some(t("connect.started").to_owned()),
                    Err(error) => row.problem = Some(error_text(&error)),
                }
                cx.notify();
            });
        };
        confirm(self.question(cx), text, t("connect.start"), false, start, window, cx);
    }
}

/// Only what changes; that nothing is removed is always said.
fn plan_text(plan: &SyncPlan) -> String {
    let counts = plan.counts();
    let lines = [
        ("connect.watched_here", counts.watched_here),
        ("connect.rated_here", counts.rated_here),
        ("connect.replaced_here", counts.replaced_here),
        ("connect.watched_there", counts.watched_there),
        ("connect.rated_there", counts.rated_there),
        ("connect.replaced_there", counts.replaced_there),
        ("connect.collected_there", counts.collected_there),
    ];
    let lines = lines.into_iter().filter(|(_, count)| *count > 0).map(|(key, count)| tr(key, &[("n", &count)]));
    lines.chain(left(plan)).chain([t("connect.keeps").to_owned()]).collect::<Vec<_>>().join("\n")
}

/// What stays as it is.
fn left(plan: &SyncPlan) -> impl Iterator<Item = String> + use<> {
    let lines = [("connect.differing", plan.counts().differing), ("connect.not_found", plan.not_found().len())];
    lines.into_iter().filter(|(_, count)| *count > 0).map(|(key, count)| tr(key, &[("n", &count)]))
}

fn line_of(missing: &NotFound) -> String {
    let why = match missing.why {
        WhyNotFound::Missing => return missing.title.clone(),
        WhyNotFound::OtherIds => "connect.other_ids",
        WhyNotFound::UnsureNumber => "connect.unsure_number",
    };
    tr(why, &[("title", &missing.title)])
}

impl EventEmitter<UserWanted> for SyncRow {}

impl Drop for SyncRow {
    fn drop(&mut self) {
        // Nobody waits any more.
        self.stop.stop();
    }
}

impl Render for SyncRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let detail = match &self.news {
            _ if self.is_comparing => t("connect.comparing").to_owned(),
            Some(news) => news.clone(),
            None => t(self.detail).to_owned(),
        };
        let button = if self.is_comparing && self.is_import() {
            PushButton::new("stop-comparing", t("common.cancel")).on_click(cx.listener(|row, _, _, _| row.stop.stop()))
        } else {
            PushButton::new("compare", t("connect.compare"))
                .disabled(self.is_comparing)
                .on_click(cx.listener(|row, _, window, cx| row.start(window, cx)))
        };
        let row = SettingRow::new(self.row).detail(detail).problem(self.problem.clone()).control(button);
        if self.not_found.is_empty() { row } else { row.below(self.missing(cx)) }
    }
}
