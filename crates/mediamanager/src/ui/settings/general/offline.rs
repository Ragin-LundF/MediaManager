//! The offline library: where it is kept, and how to open one.

use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyElement, App, AppContext as _, AsyncWindowContext, Context, IntoElement, ParentElement as _, PathPromptOptions,
    Render, Styled as _, Subscription, Task, Window, div, px,
};
use mm_app::{Error, OfflineFolder, OfflineState, has_offline_library};
use mm_domain::ids::JobId;
use mm_domain::jobs::JobKind;

use crate::app::backend::{self, Backend, error_text, has_ended};
use crate::app::commands::locked;
use crate::app::i18n::{moment, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{confirm, toast_problem};

pub struct OfflineRows {
    /// The folder that was looked at, and what was there.
    seen: Option<(PathBuf, OfflineState)>,
    /// The last update that ended before that.
    last_job: Option<JobId>,
    looking: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl OfflineRows {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe_global::<SettingsModel>(|rows, cx| {
                if rows.seen.as_ref().map(|(folder, _)| folder) != settings(cx).offline.folder.as_ref() {
                    rows.look(cx);
                }
                cx.notify();
            }),
            cx.observe_global::<LibraryData>(|rows, cx| {
                let last = last_job(cx);
                if std::mem::replace(&mut rows.last_job, last) != last {
                    rows.look(cx);
                }
            }),
        ];
        let mut rows =
            Self { seen: None, last_job: last_job(cx), looking: Task::ready(()), _subscriptions: subscriptions };
        rows.look(cx);
        rows
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Some((app, folder)) = Backend::app(cx).zip(settings(cx).offline.folder.clone()) else {
            self.seen = None;
            return;
        };
        let state = app.offline_library_state(folder.clone());
        self.looking = cx.spawn(async move |rows, cx| {
            let state = state.await.unwrap_or(OfflineState::Away);
            let _ = rows.update(cx, |rows, cx| {
                rows.seen = Some((folder, state));
                cx.notify();
            });
        });
    }

    fn folder_row(&self, cx: &App) -> SettingRow {
        let row = SettingRow::new("settings.offline_folder");
        let blocked = locked(cx);
        let Some(folder) = settings(cx).offline.folder.clone() else {
            let choose = PushButton::new("offline-choose", t("settings.choose"))
                .hint(blocked)
                .on_click(|_, window, cx| choose_folder(window, cx));
            return row.detail(t("settings.offline_folder_detail")).control(choose);
        };
        let state = match &self.seen {
            Some((_, OfflineState::Written(time))) => tr("offline.written", &[("time", &moment(*time))]),
            Some((_, OfflineState::Away)) => t("offline.away").to_owned(),
            Some((_, OfflineState::Foreign)) => t("offline.foreign").to_owned(),
            None => String::new(),
        };
        let is_foreign = matches!(self.seen, Some((_, OfflineState::Foreign)));
        let update_blocked = blocked.or_else(|| is_foreign.then(|| t("offline.foreign")));
        let update = PushButton::new("offline-update", t("offline.update")).hint(update_blocked).on_click({
            let folder = folder.clone();
            move |_, _, cx| {
                if let Some(app) = Backend::app(cx) {
                    app.update_offline_library(folder.clone());
                }
            }
        });
        let choose = PushButton::new("offline-choose", t("offline.other"))
            .quiet()
            .hint(blocked)
            .on_click(|_, window, cx| choose_folder(window, cx));
        let off = PushButton::new("offline-off", t("offline.turn_off")).quiet().hint(blocked).on_click(|_, _, cx| {
            backend::stop_updates(cx);
            change_settings(cx, |settings| settings.offline.folder = None);
        });
        let detail = format!("{}\n{state}\n{}", folder.display(), t("offline.off_text"));
        row.detail(detail).control(div().flex().gap(px(8.)).child(off).child(choose).child(update))
    }
}

impl Render for OfflineRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = SettingRow::new("settings.offline_open")
            .detail(t("settings.offline_open_detail"))
            .control(div().flex().gap(px(8.)).children(open_offline_buttons(cx)));
        div().child(self.folder_row(cx)).child(open)
    }
}

/// The last update that ended.
fn last_job(cx: &App) -> Option<JobId> {
    let jobs = LibraryData::global(cx).jobs().iter();
    jobs.filter(|job| job.progress.kind == JobKind::Offline && has_ended(job)).map(|job| job.progress.id).max()
}

/// The library that was opened last, and any other one.
pub fn open_offline_buttons(cx: &App) -> Vec<AnyElement> {
    let last = settings(cx).offline.last_opened.clone().map(|folder| {
        let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned();
        PushButton::new("offline-open-last", tr("offline.open_last", &[("name", &name)]))
            .quiet()
            .hint(locked(cx))
            .on_click(move |_, window, cx| open(folder.clone(), window, cx))
            .into_any_element()
    });
    let any = PushButton::new("offline-open", t("offline.open"))
        .hint(locked(cx))
        .on_click(|_, window, cx| {
            ask_for_folder(window, cx, async |folder, cx| {
                let _ = cx.update(|window, cx| open(folder, window, cx));
                Ok(())
            });
        })
        .into_any_element();
    last.into_iter().chain([any]).collect()
}

/// In a second window, which is a process of its own.
fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let place = folder.clone();
            // The drive may be a slow one.
            let result = cx.background_spawn(async move { start(&place) }).await;
            let _ = cx.update(|window, cx| match result {
                Ok(()) => change_settings(cx, |settings| settings.offline.last_opened = Some(folder)),
                Err(error) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
}

fn start(folder: &Path) -> mm_app::Result<()> {
    if !has_offline_library(folder) {
        return Err(Error::NoOfflineLibrary);
    }
    backend::start_offline(folder).map_err(|error| {
        tracing::error!(%error, "no second process");
        Error::Internal
    })
}

fn choose_folder(window: &mut Window, cx: &mut App) {
    ask_for_folder(window, cx, async |folder, cx| {
        let Ok(Some(app)) = cx.update(|_, cx| Backend::app(cx)) else { return Ok(()) };
        if app.check_offline_folder(folder.clone()).await? != OfflineFolder::HasLibrary {
            return backend::accept_offline_folder(folder, cx).await;
        }
        let _ = cx.update(|window, cx| {
            let on_confirm = move |window: &mut Window, cx: &mut App| {
                let folder = folder.clone();
                then_tell(window, cx, async move |cx| backend::accept_offline_folder(folder, cx).await);
            };
            let text = t("offline.replace_text");
            confirm(t("offline.replace_title"), text, t("offline.replace"), true, on_confirm, window, cx);
        });
        Ok(())
    });
}

fn ask_for_folder(
    window: &mut Window,
    cx: &mut App,
    then: impl AsyncFnOnce(PathBuf, &mut AsyncWindowContext) -> mm_app::Result<()> + 'static,
) {
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("add_library.choose").into()),
    };
    let chosen = cx.prompt_for_paths(options);
    then_tell(window, cx, async move |cx| {
        // No answer means the same as cancelling.
        let chosen = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
        match chosen {
            Some(folder) => then(folder, cx).await,
            None => Ok(()),
        }
    });
}

/// Says what went wrong.
fn then_tell(
    window: &mut Window,
    cx: &mut App,
    work: impl AsyncFnOnce(&mut AsyncWindowContext) -> mm_app::Result<()> + 'static,
) {
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = work(cx).await {
                let _ = cx.update(|window, cx| toast_problem(error_text(&error), window, cx));
            }
        })
        .detach();
}
