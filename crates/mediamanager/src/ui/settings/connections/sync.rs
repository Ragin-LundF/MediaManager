//! Compares with another service, says what would change, and changes it only when the user agrees.

use gpui_kit::{Context, IntoElement, Render, Window};
use mm_app::{App, Error, ProviderError, Reply, SyncPlan};

use crate::app::backend::{Backend, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::PushButton;

pub struct SyncRow {
    row: &'static str,
    detail: &'static str,
    /// Text key: what to do when the service does not let the app in.
    refused: &'static str,
    compare: fn(&App) -> Reply<SyncPlan>,
    is_comparing: bool,
    news: Option<String>,
    problem: Option<String>,
}

impl SyncRow {
    pub fn new(
        row: &'static str,
        detail: &'static str,
        refused: &'static str,
        compare: fn(&App) -> Reply<SyncPlan>,
    ) -> Self {
        Self { row, detail, refused, compare, is_comparing: false, news: None, problem: None }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.news, self.problem) = (None, None);
        cx.notify();
        let Some(app) = Backend::app(cx) else {
            self.problem = Some(t("command.demo").to_owned());
            return;
        };
        self.is_comparing = true;
        let plan = (self.compare)(&app);
        cx.spawn_in(window, async move |row, cx| {
            let plan = plan.await;
            let _ = row.update_in(cx, |row, window, cx| {
                row.is_comparing = false;
                match plan {
                    Ok(plan) if plan.is_empty() => {
                        let same = t("connect.same").to_owned();
                        row.news = Some([same].into_iter().chain(differing(&plan)).collect::<Vec<_>>().join(" "));
                    }
                    Ok(plan) => Self::ask(plan, window, cx),
                    Err(Error::Provider(ProviderError::MissingKey | ProviderError::RejectedKey)) => {
                        row.problem = Some(t(row.refused).to_owned());
                    }
                    Err(error) => row.problem = Some(error_text(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(plan: SyncPlan, window: &mut Window, cx: &mut Context<Self>) {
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
        confirm(t("connect.ask"), text, t("connect.start"), false, start, window, cx);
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
    lines.chain(differing(plan)).chain([t("connect.keeps").to_owned()]).collect::<Vec<_>>().join("\n")
}

fn differing(plan: &SyncPlan) -> Option<String> {
    let count = plan.counts().differing;
    (count > 0).then(|| tr("connect.differing", &[("n", &count)]))
}

impl Render for SyncRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let detail = match &self.news {
            _ if self.is_comparing => t("connect.comparing").to_owned(),
            Some(news) => news.clone(),
            None => t(self.detail).to_owned(),
        };
        let compare = PushButton::new("compare", t("connect.compare"))
            .disabled(self.is_comparing)
            .on_click(cx.listener(|row, _, window, cx| row.start(window, cx)));
        SettingRow::new(self.row).detail(detail).problem(self.problem.clone()).control(compare)
    }
}
