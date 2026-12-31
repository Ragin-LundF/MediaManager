//! Saves decisions in the background. The last one is held for a moment: until then nothing has happened and Undo is
//! free. Later, Undo takes back what was stored.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::{Action, AnyWindowHandle, App, Context, Task, WeakEntity, Window};
use mm_app::{Files, ScrapeOptions};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ItemError;

use super::page::MatchPage;
use super::queue::{Entry, Fate};
use crate::app::backend::{self, Decision, Stored, code_text, error_text};
use crate::app::i18n::{t, tr};
use crate::ui::confirm::{Asked, Question, choose};
use crate::ui::widgets::{problem_anywhere, toast, undo_anywhere};

const HOLD: Duration = Duration::from_secs(5);
/// How long quitting waits for the last matches.
const PATIENCE: Duration = Duration::from_secs(8);

pub(super) struct Saving {
    /// Decided, but nothing has happened yet.
    held: Option<(usize, Task<()>)>,
    /// What was saved last, to take it back.
    stored: HashMap<usize, Stored>,
    /// What each decision may do to files, as the user answered.
    files: HashMap<usize, Files>,
    /// Being saved.
    busy: HashSet<usize>,
    /// The user wants to take this back while it is still being saved. What that does to files is known afterwards.
    then_undo: Option<usize>,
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
            files: HashMap::new(),
            busy: HashSet::new(),
            then_undo: None,
            again: HashSet::new(),
            leaving: None,
            window: window.window_handle(),
        }
    }

    pub fn holds(&self, index: usize) -> bool {
        self.held.as_ref().is_some_and(|(held, _)| *held == index)
    }

    pub fn is_busy(&self, index: usize) -> bool {
        self.busy.contains(&index)
    }

    /// `true` if taking back this decision can change files.
    pub fn is_match(&self, index: usize) -> bool {
        self.stored.get(&index).is_some_and(Stored::is_match)
    }

    pub fn allow(&mut self, index: usize, files: Files) {
        self.files.insert(index, files);
    }

    pub fn undo_afterwards(&mut self, index: usize) {
        self.then_undo = Some(index);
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
            self.start(index, cx.weak_entity(), cx);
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
        } else if let Err(error) = &result {
            let problem = error_text(error);
            problem_anywhere(failure(entry, &problem), cx);
            self.queue.reopen(index, problem.into());
            self.prefetch(cx);
            // Whoever wants to quit should see this first.
            self.saving.leaving = None;
        } else {
            report_files(entry, result, cx);
        }
        // Whoever decided about another file meanwhile does not mean that one.
        if self.saving.then_undo.take_if(|wanted| *wanted == index).is_some()
            && self.queue.last_decided() == Some(index)
        {
            let (page, window) = (cx.weak_entity(), self.saving.window);
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| page.update(cx, |page, cx| page.undo(window, cx)));
            });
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

    /// The page is gone: what was held back is saved without it, after what is being saved.
    pub(super) fn let_go(&mut self, cx: &mut App) {
        let held = self.saving.held.take().map(|(index, _)| index);
        let mut open = std::mem::take(&mut self.saving.again);
        open.extend(held);
        for index in open {
            self.start(index, WeakEntity::new_invalid(), cx);
        }
    }

    /// Takes back what was stored, then stores the decision.
    fn start(&mut self, index: usize, page: WeakEntity<Self>, cx: &mut App) {
        let Entry { title, fate, .. } = self.queue.entry(index);
        let entry = Entry { title: title.clone(), fate: fate.clone(), problem: None, was_unknown: true };
        let decision = match fate {
            Fate::Taken(result) => {
                let title = result.music.as_ref().and_then(|music| music.edition_title.clone());
                Decision::Match(result.id.clone(), ScrapeOptions { title, ..self.options.clone() })
            }
            Fate::Dismissed => Decision::Hide,
            Fate::Open | Fate::Skipped | Fate::Matched => Decision::Open,
        };
        let before = self.saving.stored.remove(&index);
        // Nothing is written that nobody agreed to.
        let files = self.saving.files.remove(&index).unwrap_or(Files::AppOnly);
        let (stored, work) = backend::decide(title.item(), before, decision, files, cx);
        self.saving.stored.insert(index, stored.clone());
        cx.spawn(async move |cx| {
            let result = work.await;
            cx.update(|cx| match page.upgrade() {
                Some(page) => page.update(cx, |page, cx| page.saved(index, result, cx)),
                // The decision after it has the last word.
                None if result.is_ok() && !stored.is_last() => {}
                None => match result {
                    Err(error) => problem_anywhere(failure(&entry, &error_text(&error)), cx),
                    Ok(problems) if problems.is_empty() => offer_undo(&entry, stored, cx),
                    result => report_files(&entry, result, cx),
                },
            });
        })
        .detach();
    }
}

/// The page is gone, so its Undo is as well.
fn offer_undo(entry: &Entry, stored: Stored, cx: &mut App) {
    let text = match &entry.fate {
        Fate::Taken(result) => tr("match.taken", &[("name", &result.title)]),
        Fate::Dismissed => tr("match.dismissed", &[("name", &entry.title.name())]),
        Fate::Open | Fate::Skipped | Fate::Matched => return,
    };
    let (title, is_match) = (entry.title.clone(), stored.is_match());
    let undo = move |window: &mut Window, cx: &mut App| {
        let (item, stored, name) = (title.item(), stored.clone(), title.name().to_owned());
        let files = if is_match { ask_to_undo(item, &name, window, cx) } else { Task::ready(Some(Ok(Files::AppOnly))) };
        cx.spawn(async move |cx| {
            let Some(files) = files.await else { return };
            let undone = async {
                let files = files?;
                cx.update(|cx| backend::decide(item, Some(stored), Decision::Open, files, cx).1).await
            };
            if let Err(error) = undone.await {
                let values: [(&str, &dyn std::fmt::Display); 2] = [("name", &name), ("cause", &error_text(&error))];
                cx.update(|cx| problem_anywhere(tr("match.not_undone", &values), cx));
            }
        })
        .detach();
    };
    undo_anywhere(text, undo, cx);
}

/// Shows what taking back a match does to files.
pub(super) fn ask_to_undo(item: ItemRef, name: &str, window: &Window, cx: &App) -> Asked<Files> {
    let question = Question::new(tr("confirm.undo_match", &[("name", &name)])).can_keep_files();
    choose(question, move |files, cx| backend::preview_undo(item, files, cx), window, cx)
}

fn failure(entry: &Entry, problem: &str) -> String {
    tr("match.not_saved", &[("name", &entry.title.name()), ("cause", &problem)])
}

/// The match is stored, but a file next to the video could not be written.
fn report_files(entry: &Entry, result: mm_app::Result<Vec<ItemError>>, cx: &mut App) {
    if let Some(problem) = result.ok().and_then(|problems| problems.into_iter().next()) {
        let values: [(&str, &dyn std::fmt::Display); 2] =
            [("name", &entry.title.name()), ("cause", &code_text(problem.code))];
        problem_anywhere(tr("match.files_not_written", &values), cx);
    }
}
