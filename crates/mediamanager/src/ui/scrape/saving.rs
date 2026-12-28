//! Saves decisions in the background. The last one is held for a moment: until then nothing has happened and Undo is
//! free. Later, Undo takes back what was stored.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::{Action, AnyWindowHandle, App, Context, Task, WeakEntity, Window};
use mm_app::ScrapeOptions;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ItemError;

use super::page::MatchPage;
use super::queue::{Entry, Fate};
use crate::app::backend::{self, code_text, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::widgets::{toast, toast_anywhere, undo_anywhere};

const HOLD: Duration = Duration::from_secs(5);
/// How long quitting waits for the last matches.
const PATIENCE: Duration = Duration::from_secs(8);

pub(super) struct Saving {
    /// Decided, but nothing has happened yet.
    held: Option<(usize, Task<()>)>,
    /// What the library knows of, to take it back.
    stored: HashMap<usize, Fate>,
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
        Self {
            held: None,
            stored: HashMap::new(),
            busy: HashSet::new(),
            again: HashSet::new(),
            leaving: None,
            window: window.window_handle(),
        }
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

    /// Makes the library match the decision. For an open file that means to take back what was stored.
    pub(super) fn save(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.saving.busy.insert(index) {
            let stored = self.saving.stored.remove(&index);
            start(index, self.queue.entry(index), stored, &self.options, cx.weak_entity(), cx);
        } else {
            self.saving.again.insert(index);
        }
    }

    fn saved(&mut self, index: usize, fate: Fate, result: mm_app::Result<Vec<ItemError>>, cx: &mut Context<Self>) {
        if result.is_ok() && matches!(fate, Fate::Taken(_) | Fate::Dismissed) {
            self.saving.stored.insert(index, fate);
        }
        self.saving.busy.remove(&index);
        let is_outdated = self.saving.again.remove(&index);
        let entry = self.queue.entry(index);
        if is_outdated {
            self.save(index, cx);
        } else if let Err(error) = &result {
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
            let stored = self.saving.stored.remove(&index);
            start(index, self.queue.entry(index), stored, &self.options, WeakEntity::new_invalid(), cx);
        }
    }
}

/// Takes back what is `stored`, then stores the decision.
fn start(
    index: usize,
    entry: &Entry,
    stored: Option<Fate>,
    options: &ScrapeOptions,
    page: WeakEntity<MatchPage>,
    cx: &mut App,
) {
    let item = entry.title.item();
    let (fate, options) = (entry.fate.clone(), options.clone());
    let store = move |cx: &mut App| match fate {
        Fate::Taken(result) => backend::apply_match(item, result.id, options, cx),
        Fate::Dismissed => backend::set_hidden(item, true, cx),
        Fate::Open | Fate::Skipped | Fate::Matched => Task::ready(Ok(Vec::new())),
    };
    let work = match stored {
        Some(stored) => {
            let undone = take_back(item, &stored, cx);
            cx.spawn(async move |cx| {
                let problems = undone.await?;
                let mut more = cx.update(store).await?;
                more.extend(problems);
                Ok(more)
            })
        }
        None => store(cx),
    };
    let entry = Entry { title: entry.title.clone(), fate: entry.fate.clone(), problem: None, was_unknown: true };
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| match page.upgrade() {
            Some(page) => page.update(cx, |page, cx| page.saved(index, entry.fate, result, cx)),
            None => match result {
                Err(error) => toast_anywhere(failure(&entry, &error_text(&error)), cx),
                Ok(problems) if problems.is_empty() => offer_undo(&entry, cx),
                result => report_files(&entry, result, cx),
            },
        });
    })
    .detach();
}

fn take_back(item: ItemRef, stored: &Fate, cx: &App) -> Task<mm_app::Result<Vec<ItemError>>> {
    match stored {
        Fate::Taken(_) => backend::undo_match(item, cx),
        Fate::Dismissed => backend::set_hidden(item, false, cx),
        Fate::Open | Fate::Skipped | Fate::Matched => Task::ready(Ok(Vec::new())),
    }
}

/// The page is gone, so its Undo is as well.
fn offer_undo(entry: &Entry, cx: &mut App) {
    let text = match &entry.fate {
        Fate::Taken(result) => tr("match.taken", &[("name", &result.title)]),
        Fate::Dismissed => tr("match.dismissed", &[("name", &entry.title.name())]),
        Fate::Open | Fate::Skipped | Fate::Matched => return,
    };
    let (title, fate) = (entry.title.clone(), entry.fate.clone());
    let undo = move |_: &mut Window, cx: &mut App| {
        let undone = take_back(title.item(), &fate, cx);
        let name = title.name().to_owned();
        cx.spawn(async move |cx| {
            if let Err(error) = undone.await {
                let values: [(&str, &dyn std::fmt::Display); 2] = [("name", &name), ("cause", &error_text(&error))];
                cx.update(|cx| toast_anywhere(tr("match.not_undone", &values), cx));
            }
        })
        .detach();
    };
    undo_anywhere(text, undo, cx);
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
