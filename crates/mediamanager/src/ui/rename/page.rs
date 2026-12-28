//! The preview. It is the only place that starts a rename, and only with what it shows.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, div, px,
};
use mm_domain::ids::{ItemRef, JobId, LibraryId, Timestamp};
use mm_domain::jobs::{ItemError, JobState};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{RenamePlan, RenameRun};

use super::list::{self, Row};
use super::model::{self, TitleChange};
use super::{outcome, tabs};
use crate::app::actions::{Back, OpenSettings, Primary};
use crate::app::backend::{self, Backend, error_text};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::app::title::Title;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter, crumb_with, empty};

pub enum Phase {
    Loading,
    Failed(SharedString),
    Preview(Preview),
    Running { job: JobId, started: Timestamp, items: usize },
    Done(Outcome),
}

pub struct Preview {
    pub plan: Arc<RenamePlan>,
    pub titles: Arc<[TitleChange]>,
    /// Titles the user took out.
    pub left_out: HashSet<usize>,
    /// Titles whose conflict the user has seen and accepts as not renamed.
    pub accepted: HashSet<usize>,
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
    fn new(plan: RenamePlan, titles: Vec<TitleChange>) -> Self {
        let mut preview = Self {
            plan: Arc::new(plan),
            titles: titles.into(),
            left_out: HashSet::new(),
            accepted: HashSet::new(),
            closed: HashSet::new(),
            rows: Vec::new(),
        };
        preview.arrange();
        preview
    }

    pub fn arrange(&mut self) {
        self.rows = list::rows(&self.titles, &self.closed);
    }

    /// Titles with a conflict that still waits for the user.
    pub fn waiting(&self) -> usize {
        let waits = |(index, title): &(usize, &TitleChange)| {
            !title.conflicts.is_empty() && !self.accepted.contains(index) && !self.left_out.contains(index)
        };
        self.titles.iter().enumerate().filter(waits).count()
    }

    /// Titles and files that the button renames.
    pub fn counts(&self) -> (usize, usize) {
        let kept = self.titles.iter().enumerate();
        let kept = kept.filter(|(index, title)| !self.left_out.contains(index) && title.can_run(&self.plan));
        kept.fold((0, 0), |(titles, files), (_, title)| (titles + 1, files + title.file_count()))
    }
}

pub struct RenamePage {
    pub library: LibraryId,
    /// `None`: all titles of the library.
    items: Option<Vec<ItemRef>>,
    pub phase: Phase,
    templates: RenameTemplates,
    pub scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// Whether the titles of the library were there to be asked for.
    asked: bool,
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
                page.follow_job(cx);
                cx.notify();
            }),
            cx.observe_global::<SettingsModel>(|page, cx| {
                if page.templates != templates(page.library, cx) {
                    page.templates = templates(page.library, cx);
                    if matches!(page.phase, Phase::Preview(_)) {
                        page.load(cx);
                    }
                }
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
            loading: Task::ready(()),
            _subscriptions: subscriptions,
        };
        page.load(cx);
        page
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
        let items = self.items.clone().unwrap_or_else(|| titles.iter().map(Title::item).collect());
        let planned = backend::rename::preview(self.library, items, cx);
        self.loading = cx.spawn(async move |page, cx| {
            let built = match planned.await {
                Ok(planned) => Ok(cx
                    .background_spawn(async move {
                        let names: HashMap<ItemRef, String> =
                            titles.iter().map(|title| (title.item(), title.name().to_owned())).collect();
                        let changes = model::titles(&planned.plan, &planned.shows, &names);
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

    fn apply(&mut self, cx: &mut Context<Self>) {
        let Phase::Preview(preview) = &self.phase else { return };
        if preview.waiting() > 0 || commands::no_changes(self.library, cx).is_some() {
            return;
        }
        let plan = model::wanted(&preview.plan, &preview.titles, &preview.left_out);
        if plan.items.is_empty() {
            return;
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let started = Timestamp(i64::try_from(now.as_secs()).unwrap_or_default());
        let items = plan.items.len();
        if let Some(job) = commands::start_rename(self.library, plan, cx) {
            self.phase = Phase::Running { job, started, items };
            cx.notify();
        }
    }

    /// Shows the result once the job has ended.
    fn follow_job(&mut self, cx: &mut Context<Self>) {
        let Phase::Running { job, started, items } = self.phase else { return };
        let ended = LibraryData::global(cx).jobs().iter().find(|known| known.progress.id == job);
        let Some(state) = ended.map(|known| known.progress.state) else { return };
        if matches!(state, JobState::Queued | JobState::Running) {
            return;
        }
        let errors = Backend::app(cx).map_or_default(|app| app.job_errors(job));
        let done = ended.map_or(0, |known| known.progress.done as usize);
        let renamed = done.min(items).saturating_sub(errors.len());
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

    /// The name rule in words the user wrote, and the way to change it.
    fn rule(&self, cx: &App) -> gpui_kit::Div {
        let theme = theme(cx);
        let templates = &self.templates;
        let is_shows = LibraryData::global(cx)
            .library(self.library)
            .is_some_and(|library| library.kind == mm_domain::library::LibraryKind::Tv);
        let rules = if is_shows {
            [
                ("rename.rule_show", &templates.show_folder),
                ("rename.rule_season", &templates.season_folder),
                ("rename.rule_episode", &templates.episode_file),
            ]
            .to_vec()
        } else {
            [("rename.rule_folder", &templates.movie_folder), ("rename.rule_file", &templates.movie_file)].to_vec()
        };
        let part = |(label, template): (&'static str, &String)| {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(8.))
                .child(div().flex_none().text_color(theme.colors.text_muted).child(t(label)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .px(px(9.))
                        .py(px(5.))
                        .rounded(theme.radius_control)
                        .border_1()
                        .border_color(theme.colors.line)
                        .bg(theme.colors.surface_sunken)
                        .child(template.clone()),
                )
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(20.))
            .px(px(20.))
            .py(px(8.))
            .border_b_1()
            .border_color(theme.colors.line)
            .children(rules.into_iter().map(part))
            .child(div().flex_1())
            .child(
                PushButton::new("rename-rules", t("rename.change_rules"))
                    .quiet()
                    .with_icon("settings")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            )
    }

    fn footer(&self, preview: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let (titles, files) = preview.counts();
        let waiting = preview.waiting();
        let sentence = if waiting > 0 {
            let key = if waiting == 1 { "rename.conflict" } else { "rename.conflicts" };
            tr(key, &[("n", &number(waiting)), ("files", &number(files))])
        } else if titles == 0 {
            t("rename.all_out").to_owned()
        } else {
            tr("rename.summary", &[("files", &number(files)), ("titles", &number(titles))])
        };
        let mut buttons = Vec::new();
        if waiting > 0 {
            let button = PushButton::new("leave-conflicts", t("rename.leave_conflicts")).on_click(cx.listener(
                |page, _, _, cx| {
                    page.change(cx, |preview| {
                        let titles = preview.titles.iter().enumerate();
                        preview.accepted.extend(titles.filter(|(_, t)| !t.conflicts.is_empty()).map(|(i, _)| i));
                    });
                },
            ));
            buttons.push(button.into_any_element());
        }
        let cancel = PushButton::new("rename-cancel", t("common.cancel"))
            .quiet()
            .key("esc")
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
        buttons.push(cancel.into_any_element());
        let label = tr(if files == 1 { "rename.apply_one" } else { "rename.apply" }, &[("n", &number(files))]);
        let apply = PushButton::new("apply-rename", label)
            .primary()
            .large()
            .key("⌘⏎")
            .disabled(waiting > 0 || titles == 0)
            .hint(commands::no_changes(self.library, cx))
            .on_click(cx.listener(|page, _, _, cx| page.apply(cx)));
        buttons.push(apply.into_any_element());
        counter(&sentence, buttons, cx).into_any_element()
    }
}

fn templates(library: LibraryId, cx: &App) -> RenameTemplates {
    let settings = &cx.global::<SettingsModel>().0;
    let library = LibraryData::global(cx).library(library);
    let profile = library.map_or(&settings.default_profile, |known| known.effective_profile(&settings.default_profile));
    profile.templates.clone()
}

impl Focusable for RenamePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RenamePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui_kit::IntoElement {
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
                body.push(self.rule(cx).into_any_element());
                body.push(empty(t("rename.none"), t("rename.none_text"), false, vec![], cx).into_any_element());
            }
            Phase::Preview(preview) => {
                body.push(self.rule(cx).into_any_element());
                body.push(list::header(preview, cx));
                body.push(list::list(self, preview, cx));
                body.push(self.footer(preview, cx));
            }
            Phase::Running { job, .. } => body.extend(outcome::running(*job, cx)),
            Phase::Done(done) => body.extend(outcome::done(self.library, done, cx)),
        }
        div()
            .debug_selector(|| "rename-page".into())
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            // Enter must not rename by accident; it takes the key with Cmd.
            .on_action(|_: &Primary, _, _| {})
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.platform && event.keystroke.key == "enter" && !event.is_held {
                    page.apply(cx);
                }
            }))
            .child(crumb_with(name, vec![tabs(false, cx).into_any_element()]))
            .children(body)
    }
}
