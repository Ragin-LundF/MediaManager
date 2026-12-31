//! The preview. It is the only place that starts a rename, and only with what it shows.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, div,
};
use mm_domain::ids::{ItemRef, JobId, LibraryId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobState};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{RenameOperation, RenamePlan, RenameRun};

use super::list::{self, Row};
use super::model::{self, TitleChange};
use super::running::{Slot, running, slots};
use super::{outcome, tabs};
use crate::app::actions::{Back, Primary};
use crate::app::backend::{self, Backend, error_text, has_ended};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::app::title::Title;
use crate::ui::confirm::{Question, ask_plainly};
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::{counter, crumb_with, empty};

pub enum Phase {
    Loading,
    Failed(SharedString),
    Preview(Preview),
    Running { job: JobId, started: Timestamp, items: usize, slots: Rc<[Slot]> },
    Done(Outcome),
}

pub struct Preview {
    pub plan: Arc<RenamePlan>,
    pub titles: Arc<[TitleChange]>,
    /// Titles the user took out.
    pub left_out: HashSet<usize>,
    pub closed: HashSet<usize>,
    pub rows: Vec<Row>,
}

pub struct Outcome {
    pub state: JobState,
    pub renamed: usize,
    pub errors: Vec<ItemError>,
    /// What an undo takes back.
    pub run: Option<RenameRun>,
}

impl Preview {
    pub fn new(plan: RenamePlan, titles: Vec<TitleChange>) -> Self {
        let mut preview = Self {
            plan: Arc::new(plan),
            titles: titles.into(),
            left_out: HashSet::new(),
            closed: HashSet::new(),
            rows: Vec::new(),
        };
        preview.arrange();
        preview
    }

    pub fn arrange(&mut self) {
        self.rows = list::rows(&self.titles, &self.closed);
    }

    /// Titles with a conflict. What has one keeps its name and never stops the others.
    fn conflicts(&self) -> usize {
        let titles = self.titles.iter().enumerate();
        titles.filter(|(index, title)| !title.conflicts.is_empty() && !self.left_out.contains(index)).count()
    }

    /// Titles and files that the button renames, and files it moves to the Trash.
    pub fn counts(&self) -> (usize, usize, usize) {
        let kept = self.titles.iter().enumerate();
        let kept = kept.filter(|(index, title)| !self.left_out.contains(index) && title.can_run(&self.plan));
        kept.fold((0, 0, 0), |(titles, files, trash), (_, title)| {
            (titles + 1, files + title.file_count(), trash + title.trash.len())
        })
    }
}

pub struct RenamePage {
    pub library: LibraryId,
    /// `None`: all titles of the library.
    items: Option<Vec<ItemRef>>,
    pub phase: Phase,
    pub(super) templates: RenameTemplates,
    pub scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// Whether the titles of the library were there to be asked for.
    asked: bool,
    /// Started because files were gone; a new preview follows it.
    scan: Option<JobId>,
    loading: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl RenamePage {
    pub fn new(library: LibraryId, items: Option<Vec<ItemRef>>, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe_global::<LibraryData>(|page, cx| {
                if !page.asked {
                    page.load(cx);
                }
                page.follow_templates(cx);
                page.follow_scan(cx);
                page.follow_job(cx);
                cx.notify();
            }),
            cx.observe_global::<SettingsModel>(|page, cx| {
                page.follow_templates(cx);
                cx.notify();
            }),
        ];
        let mut page = Self {
            library,
            items,
            phase: Phase::Loading,
            templates: templates(library, cx),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            asked: false,
            scan: None,
            loading: Task::ready(()),
            _subscriptions: subscriptions,
        };
        page.load(cx);
        page
    }

    /// The settings changed, or the library chose another profile.
    fn follow_templates(&mut self, cx: &mut Context<Self>) {
        let templates = templates(self.library, cx);
        if self.templates != templates {
            self.templates = templates;
            if matches!(self.phase, Phase::Preview(_)) {
                self.load(cx);
            }
        }
    }

    /// Asks for a fresh preview, once the titles of the library are there.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Loading;
        let Some(loaded) = LibraryData::global(cx).shelf(self.library) else {
            self.asked = false;
            return;
        };
        self.asked = true;
        let titles = Arc::clone(&loaded.titles);
        let items = self
            .items
            .clone()
            .unwrap_or_else(|| titles.iter().filter(|title| title.is_listed()).map(Title::item).collect());
        let planned = backend::rename::preview(self.library, items, cx);
        self.loading = cx.spawn(async move |page, cx| {
            let built = match planned.await {
                Ok(planned) => Ok(cx
                    .background_spawn(async move {
                        let names: HashMap<ItemRef, String> =
                            titles.iter().map(|title| (title.item(), title.name().to_owned())).collect();
                        let changes = model::titles(&planned.plan, &planned.owners, &names);
                        Preview::new(planned.plan, changes)
                    })
                    .await),
                Err(error) => Err(error_text(&error).into()),
            };
            let _ = page.update(cx, |page, cx| {
                page.phase = match built {
                    Ok(preview) => Phase::Preview(preview),
                    Err(text) => Phase::Failed(text),
                };
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Changes what is taken out or shown of the preview.
    pub fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Preview)) {
        if let Phase::Preview(preview) = &mut self.phase {
            change(preview);
            preview.arrange();
            cx.notify();
        }
    }

    /// What the preview on screen would do. `None` when there is nothing to do or nothing can be done.
    fn plan(&self, cx: &App) -> Option<RenamePlan> {
        let Phase::Preview(preview) = &self.phase else { return None };
        let plan = model::wanted(&preview.plan, &preview.titles, &preview.left_out);
        (!plan.items.is_empty() && commands::no_changes(self.library, cx).is_none()).then_some(plan)
    }

    /// The page shows every name, so the question only counts them.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.plan(cx) else { return };
        let all = plan.items.iter().flat_map(|item| &item.operations);
        let trash = all.clone().filter(|operation| matches!(operation, RenameOperation::Trash { .. })).count();
        let text = tr("confirm.rename_text", &[("n", &number(all.count() - trash))]);
        let mut question =
            Question::about_titles("confirm.rename_one", "confirm.rename", plan.items.len()).button(t("bulk.rename"));
        question = if trash > 0 {
            // No undo gets these back, so this is asked in any case.
            let note = tr("rename.trash_note", &[("n", &number(trash))]);
            question.about(format!("{text} {note}")).always().dangerous().may_lose_files(true)
        } else {
            question.about(text)
        };
        let answer = ask_plainly(question, window, cx);
        cx.spawn(async move |page, cx| {
            if answer.await.is_some() {
                let _ = page.update(cx, |page, cx| page.start(plan, cx));
            }
        })
        .detach();
    }

    fn start(&mut self, plan: RenamePlan, cx: &mut Context<Self>) {
        // A new preview came meanwhile: that one was not agreed to.
        if self.plan(cx).as_ref() != Some(&plan) {
            return;
        }
        let Phase::Preview(preview) = &self.phase else { return };
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let started = Timestamp(i64::try_from(now.as_secs()).unwrap_or_default());
        let items = plan.items.len();
        let slots = slots(preview, self.library, cx);
        if let Some(job) = commands::start_rename(self.library, plan, cx) {
            self.phase = Phase::Running { job, started, items, slots };
            cx.notify();
        }
    }

    pub(super) fn scan(&mut self, cx: &App) {
        self.scan = Backend::app(cx).map(|app| app.start_scan(self.library));
    }

    fn follow_scan(&mut self, cx: &mut Context<Self>) {
        let Some(scan) = self.scan else { return };
        if LibraryData::global(cx).jobs().iter().any(|job| job.progress.id == scan && has_ended(job)) {
            self.scan = None;
            if matches!(self.phase, Phase::Preview(_)) {
                self.load(cx);
            }
        }
    }

    /// Shows the result once the job has ended.
    fn follow_job(&mut self, cx: &mut Context<Self>) {
        let Phase::Running { job, started, items, .. } = self.phase else { return };
        let ended = LibraryData::global(cx).jobs().iter().find(|known| known.progress.id == job);
        let Some(state) = ended.map(|known| known.progress.state) else { return };
        if matches!(state, JobState::Queued | JobState::Running) {
            return;
        }
        let errors = Backend::app(cx).map_or_default(|app| app.job_errors(job));
        let done = ended.map_or(0, |known| known.progress.done as usize);
        let failed = errors.iter().filter(|error| error.code != ErrorCode::NotTrashed).count();
        let renamed = done.min(items).saturating_sub(failed);
        self.phase = Phase::Done(Outcome { state, renamed, errors, run: None });
        let runs = backend::rename::runs(cx);
        self.loading = cx.spawn(async move |page, cx| {
            let runs = runs.await.unwrap_or_default();
            let _ = page.update(cx, |page, cx| {
                if let Phase::Done(outcome) = &mut page.phase {
                    outcome.run = runs.into_iter().next().filter(|run| run.started >= started);
                    cx.notify();
                }
            });
        });
    }

    fn footer(&self, preview: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let (titles, files, trash) = preview.counts();
        let conflicts = preview.conflicts();
        let mut sentence = if conflicts > 0 {
            let key = if conflicts == 1 { "rename.conflict" } else { "rename.conflicts" };
            tr(key, &[("n", &number(conflicts)), ("files", &number(files))])
        } else if titles == 0 {
            t("rename.all_out").to_owned()
        } else if files == 0 && trash == 0 {
            t("rename.summary_folders").to_owned()
        } else {
            tr("rename.summary", &[("files", &number(files)), ("titles", &number(titles))])
        };
        if trash > 0 {
            sentence = format!("{sentence} {}", tr("rename.trash_note", &[("n", &number(trash))]));
        }
        let cancel = PushButton::new("rename-cancel", t("common.cancel"))
            .quiet()
            .key("esc")
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
        let label = match (files, trash) {
            (0, 1..) => tr("rename.trash_only", &[("n", &number(trash))]),
            (0, 0) if titles > 0 => t("rename.apply_folders").to_owned(),
            (1, _) => tr("rename.apply_one", &[("n", &number(files))]),
            _ => tr("rename.apply", &[("n", &number(files))]),
        };
        let apply = PushButton::new("apply-rename", label)
            .primary()
            .large()
            .key("⌘⏎")
            .disabled(titles == 0)
            .hint(commands::no_changes(self.library, cx))
            .on_click(cx.listener(|page, _, window, cx| page.apply(window, cx)));
        counter(&sentence, vec![cancel.into_any_element(), apply.into_any_element()], cx).into_any_element()
    }
}

fn templates(library: LibraryId, cx: &App) -> RenameTemplates {
    let settings = &cx.global::<SettingsModel>().0;
    let library = LibraryData::global(cx).library(library);
    library.map_or(&settings.default_profile.templates, |known| known.rename_templates(settings)).clone()
}

impl Focusable for RenamePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RenamePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        let name = LibraryData::global(cx).library(self.library).map_or_default(|library| library.name.clone());
        let mut body: Vec<AnyElement> = Vec::new();
        match &self.phase {
            Phase::Loading => body.push(outcome::waiting(t("rename.loading"), cx)),
            Phase::Failed(text) => {
                let again = PushButton::new("preview-again", t("rename.again"))
                    .on_click(cx.listener(|page, _, _, cx| page.load(cx)))
                    .into_any_element();
                body.push(empty(t("rename.failed"), text, false, vec![again], cx).into_any_element());
            }
            Phase::Preview(preview) if preview.titles.is_empty() => {
                body.push(self.rule(preview, cx).into_any_element());
                body.push(empty(t("rename.none"), t("rename.none_text"), false, vec![], cx).into_any_element());
            }
            Phase::Preview(preview) => {
                body.push(self.rule(preview, cx).into_any_element());
                body.push(list::header(preview, cx));
                body.push(list::list(self, preview, cx));
                body.push(self.footer(preview, cx));
            }
            Phase::Running { job, slots, .. } => body.extend(running(*job, slots, window, cx)),
            Phase::Done(done) => body.extend(outcome::done(self.library, done, cx)),
        }
        div()
            .debug_selector(|| "rename-page".into())
            .focus_area("rename-page", t("rename.title"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            // Enter must not rename by accident; it takes the key with Cmd.
            .on_action(|_: &Primary, _, _| {})
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.platform && event.keystroke.key == "enter" && !event.is_held {
                    page.apply(window, cx);
                }
            }))
            .child(crumb_with(name, vec![tabs(false, cx).into_any_element()]))
            .children(body)
    }
}
