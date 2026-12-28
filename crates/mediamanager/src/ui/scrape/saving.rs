//! Saves decisions in the background. `mm-app` cannot take a match back, so the last decision is held for a moment:
//! until then nothing has happened and Undo is free.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::{Action, AnyWindowHandle, App, AppContext as _, Context, Task, WeakEntity, Window};
use mm_app::ScrapeOptions;
use mm_domain::jobs::ItemError;

use super::page::MatchPage;
use super::queue::{Entry, Fate};
use crate::app::backend::{self, code_text, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::widgets::{toast, toast_anywhere};

const HOLD: Duration = Duration::from_secs(5);
/// How long quitting waits for the last matches.
const PATIENCE: Duration = Duration::from_secs(8);

pub(super) struct Saving {
    /// Decided, but nothing has happened yet.
    held: Option<(usize, Task<()>)>,
    /// Being saved.
    busy: HashSet<usize>,
    /// Decided anew while the decision before was being saved: one after the other, so the last one wins.
    again: HashSet<usize>,
    /// The window closes or the app quits once everything is saved.
    leaving: Option<Leaving>,
    window: AnyWindowHandle,
}

struct Leaving {
    action: Box<dyn Action>,
    waited_enough: bool,
    _patience: Task<()>,
}

impl Saving {
    pub fn new(window: &Window) -> Self {
        Self { held: None, busy: HashSet::new(), again: HashSet::new(), leaving: None, window: window.window_handle() }
    }

    pub fn holds(&self, index: usize) -> bool {
        self.held.as_ref().is_some_and(|(held, _)| *held == index)
    }

    pub fn release(&mut self, index: usize) -> bool {
        let is_held = self.holds(index);
        if is_held {
            self.held = None;
        }
        self.again.remove(&index);
        is_held
    }
}

impl MatchPage {
    /// Saves the decision before, and this one in a moment.
    pub(super) fn hold(&mut self, index: usize, cx: &mut Context<Self>) {
        self.flush(cx);
        let timer = cx.spawn(async move |page, cx| {
            cx.background_executor().timer(HOLD).await;
            let _ = page.update(cx, |page, cx| {
                page.flush(cx);
                cx.notify();
            });
        });
        self.saving.held = Some((index, timer));
    }

    /// Nothing is held back any more.
    pub(super) fn flush(&mut self, cx: &mut Context<Self>) {
        if let Some((index, timer)) = self.saving.held.take() {
            // This may run within the timer.
            timer.detach();
            self.save(index, cx);
        }
    }

    fn save(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.saving.busy.insert(index) {
            start(index, self.queue.entry(index), &self.options, cx.weak_entity(), cx);
        } else {
            self.saving.again.insert(index);
        }
    }

    fn saved(&mut self, index: usize, result: mm_app::Result<Vec<ItemError>>, cx: &mut Context<Self>) {
        self.saving.busy.remove(&index);
        let is_outdated = self.saving.again.remove(&index);
        let entry = self.queue.entry(index);
        if is_outdated {
            self.save(index, cx);
        } else if entry.fate != Fate::Open
            && let Err(error) = &result
        {
            let problem = error_text(error);
            toast_anywhere(failure(entry, &problem), cx);
            self.queue.reopen(index, problem.into());
            self.prefetch(cx);
            // Whoever wants to quit should see this first.
            self.saving.leaving = None;
        } else {
            report_files(entry, result, cx);
        }
        if self.saving.busy.is_empty()
            && let Some(leaving) = self.saving.leaving.take()
        {
            self.leave_now(leaving.action, cx);
        }
        cx.notify();
    }

    /// For closing the window and quitting: waits for what is being saved.
    pub(super) fn leave_by(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        let waited_enough = self.saving.leaving.take().is_some_and(|leaving| leaving.waited_enough);
        if self.saving.busy.is_empty() || waited_enough {
            cx.propagate();
            return;
        }
        toast(t("match.saving_last"), window, cx);
        let patience = cx.spawn(async move |page, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = page.update(cx, |page, cx| {
                if let Some(leaving) = &mut page.saving.leaving {
                    leaving.waited_enough = true;
                    let action = leaving.action.boxed_clone();
                    page.leave_now(action, cx);
                }
            });
        });
        let action = action.boxed_clone();
        self.saving.leaving = Some(Leaving { action, waited_enough: false, _patience: patience });
    }

    fn leave_now(&self, action: Box<dyn Action>, cx: &mut Context<Self>) {
        let window = self.saving.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| window.dispatch_action(action, cx));
        });
    }

    /// The page is gone: what was held back is saved without it.
    pub(super) fn let_go(&mut self, cx: &mut App) {
        let held = self.saving.held.take().map(|(index, _)| index);
        for index in held.into_iter().chain(self.saving.again.drain()) {
            start(index, self.queue.entry(index), &self.options, WeakEntity::new_invalid(), cx);
        }
    }
}

fn start(index: usize, entry: &Entry, options: &ScrapeOptions, page: WeakEntity<MatchPage>, cx: &mut App) {
    let item = entry.title.item();
    let work = match &entry.fate {
        Fate::Taken(result) => backend::apply_match(item, result.id.clone(), options.clone(), cx),
        Fate::Dismissed => {
            let dismissed = backend::dismiss_review(item, cx);
            cx.background_spawn(async move { dismissed.await.map(|()| Vec::new()) })
        }
        Fate::Open | Fate::Skipped | Fate::Matched => Task::ready(Ok(Vec::new())),
    };
    let entry = Entry { title: entry.title.clone(), fate: entry.fate.clone(), problem: None, was_unknown: true };
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| match page.upgrade() {
            Some(page) => page.update(cx, |page, cx| page.saved(index, result, cx)),
            None => match result {
                Err(error) => toast_anywhere(failure(&entry, &error_text(&error)), cx),
                result => report_files(&entry, result, cx),
            },
        });
    })
    .detach();
}

fn failure(entry: &Entry, problem: &str) -> String {
    tr("match.not_saved", &[("name", &entry.title.name()), ("cause", &problem)])
}

/// The match is stored, but a file next to the video could not be written.
fn report_files(entry: &Entry, result: mm_app::Result<Vec<ItemError>>, cx: &mut App) {
    if let Some(problem) = result.ok().and_then(|problems| problems.into_iter().next()) {
        let values: [(&str, &dyn std::fmt::Display); 2] =
            [("name", &entry.title.name()), ("cause", &code_text(problem.code))];
        toast_anywhere(tr("match.files_not_written", &values), cx);
    }
}
