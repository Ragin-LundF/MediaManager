//! What the app does when it cannot use its data: it says why, offers the way out if there is one, and quits.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, PathPromptOptions, PromptLevel};
use mm_app::Error;
use mm_domain::settings::Settings;

use crate::app::backend::{self, Refused, error_text};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::library_look::Looks;
use crate::app::route::Route;
use crate::ui::shell::window::{DEFAULT_SIZE, open_main_window};

pub enum Failure {
    Refused(Refused),
    /// The library in this folder cannot be opened.
    Unopened(Error, PathBuf),
    Offline(Error),
}

impl Failure {
    fn title(&self) -> &'static str {
        match self {
            Self::Refused(Refused::Unconfirmed(_)) => t("portable.title"),
            Self::Offline(_) => t("offline.not_opened"),
            _ => t("start.failed"),
        }
    }

    fn reason(&self) -> String {
        match self {
            Self::Refused(Refused::Unconfirmed(folder)) => tr("portable.text", &[("path", &folder.display())]),
            Self::Refused(Refused::Foreign(folder)) => tr("portable.foreign", &[("path", &folder.display())]),
            Self::Unopened(error, _) if self.way_out().is_some() => {
                format!("{}\n\n{}", error_text(error), t("start.restore_detail"))
            }
            Self::Unopened(error, _) | Self::Offline(error) => error_text(error),
        }
    }

    fn way_out(&self) -> Option<&'static str> {
        match self {
            Self::Refused(Refused::Unconfirmed(_)) => Some(t("portable.use")),
            Self::Unopened(Error::Database(_) | Error::NewerDatabase, _) => Some(t("start.restore")),
            _ => None,
        }
    }

    /// `None` when the user thought better of it.
    async fn solve(&self, cx: &mut AsyncApp) -> Option<mm_app::Result<()>> {
        match self {
            Self::Refused(Refused::Unconfirmed(folder) | Refused::Foreign(folder)) => {
                Some(backend::confirm_folder(folder))
            }
            Self::Offline(_) => None,
            Self::Unopened(_, data) => {
                let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
                let chosen = cx.update(|cx| cx.prompt_for_paths(options)).await.ok()?.ok()??;
                let (source, data) = (chosen.into_iter().next()?, data.clone());
                Some(cx.background_spawn(async move { mm_app::restore_damaged(&data, &source) }).await)
            }
        }
    }
}

/// `settings` say in which language, as those of the user cannot be read.
pub fn show(failure: Failure, settings: Settings, cx: &mut App) {
    crate::prepare(settings, Looks::default(), cx);
    cx.set_global(LibraryData::new(Arc::new(|_, _| None)));
    crate::app::actions::init(cx);
    let window = open_main_window(Route::FirstRun, DEFAULT_SIZE, cx);
    cx.spawn(async move |cx| {
        let (window, _) = window.await.expect("open the main window");
        if ask(&failure, window, cx).await {
            // Everything from the beginning, also the log.
            backend::start_again();
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Whether the next start can work.
async fn ask(failure: &Failure, window: AnyWindowHandle, cx: &mut AsyncApp) -> bool {
    let mut reason = failure.reason();
    // The first one is the answer to Enter.
    let buttons: Vec<&str> = std::iter::once(t("menu.quit")).chain(failure.way_out()).collect();
    loop {
        let answer = window.update(cx, |_, window, cx| {
            window.prompt(PromptLevel::Critical, failure.title(), Some(&reason), &buttons, cx)
        });
        let Ok(answer) = answer else { return false };
        if answer.await != Ok(1) {
            return false;
        }
        match failure.solve(cx).await {
            Some(Ok(())) => return true,
            Some(Err(error)) => reason = error_text(&error),
            None => {}
        }
    }
}
