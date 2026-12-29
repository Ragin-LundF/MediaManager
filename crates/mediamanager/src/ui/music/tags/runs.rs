//! The last times that tags were written, each with its way back.

use gpui_kit::{
    App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Task, Window, div, px, relative,
};
use mm_app::{TagRun, TagRunId};
use mm_domain::ids::{AlbumId, JobId};
use mm_domain::jobs::JobKind;

use super::write_button;
use crate::app::backend::{self, Backend, has_ended};
use crate::app::commands;
use crate::app::i18n::{moment, number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::confirm::{Question, ask_plainly};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;

/// On the page of an album. All of them are in the history.
const SHOWN: usize = 3;

pub struct TagRuns {
    /// `None` for those of all albums.
    album: Option<AlbumId>,
    runs: Vec<TagRun>,
    /// The last job that may have changed them, when they were loaded.
    seen: Option<JobId>,
    loading: Task<()>,
    _changes: [Subscription; 2],
}

impl TagRuns {
    pub fn new(album: Option<AlbumId>, cx: &mut Context<Self>) -> Self {
        let data = cx.observe_global::<LibraryData>(|runs, cx| {
            if last_job(cx) != runs.seen {
                runs.load(cx);
            }
            cx.notify();
        });
        let settings = cx.observe_global::<SettingsModel>(|_, cx| cx.notify());
        let mut runs =
            Self { album, runs: Vec::new(), seen: None, loading: Task::ready(()), _changes: [data, settings] };
        runs.load(cx);
        runs
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.seen = last_job(cx);
        let runs = backend::tag_runs(self.album, cx);
        self.loading = cx.spawn(async move |this, cx| {
            // What went wrong is in the log, and the page is there without them.
            let runs = runs.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.runs = runs;
                cx.notify();
            });
        });
    }

    fn row(&self, index: usize, run: &TagRun, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let mut facts = vec![count_text(run.files)];
        if run.restored == run.files {
            facts.push(t("tags.restored").to_owned());
        } else if run.restored > 0 {
            facts.push(tr("tags.restored_some", &[("n", &number(run.restored))]));
        }
        // In the history, the album says more than the time.
        let (name, facts) = match self.album {
            Some(_) => (moment(run.time), facts.join(", ")),
            None => (
                [&*run.title, &*run.artist].into_iter().filter(|name| !name.is_empty()).collect::<Vec<_>>().join(", "),
                format!("{}, {}", moment(run.time), facts.join(", ")),
            ),
        };
        let unfinished = (run.unfinished > 0).then(|| {
            div()
                .debug_selector(|| "tags-unfinished".into())
                .text_color(theme.colors.error)
                .child(tr("tags.unfinished", &[("n", &count_text(run.unfinished))]))
        });
        let (id, title, time) = (run.id, run.title.clone(), moment(run.time));
        let restore = (run.restored < run.files).then(|| {
            PushButton::new(("restore-tags", index), t("tags.restore"))
                .with_icon("undo-2")
                .hint(commands::locked(cx))
                .on_click(move |_, window, cx| restore(id, &title, &time, window, cx))
        });
        div()
            .debug_selector(move || format!("tag-run-{index}"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .py(px(10.))
            .border_b_1()
            .border_color(theme.colors.line)
            .line_height(relative(1.4))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(facts))
                    .children(unfinished),
            )
            .children(restore)
    }
}

fn count_text(files: usize) -> String {
    if files == 1 { t("tags.run_one").to_owned() } else { tr("tags.run", &[("n", &number(files))]) }
}

fn last_job(cx: &App) -> Option<JobId> {
    let jobs = LibraryData::global(cx).jobs().iter();
    // A scan finishes what was cut off.
    let jobs =
        jobs.filter(|job| matches!(job.progress.kind, JobKind::WriteTags | JobKind::RestoreTags | JobKind::Scan));
    jobs.filter(|job| has_ended(job)).map(|job| job.progress.id).max()
}

/// Asks always: it changes audio files as well.
fn restore(run: TagRunId, album: &str, time: &str, window: &mut Window, cx: &mut App) {
    let question = Question::new(tr("tags.restore_ask", &[("album", &album)]))
        .about(tr("tags.restore_text", &[("time", &time)]))
        .button(t("tags.restore"))
        .always()
        .dangerous();
    let asked = ask_plainly(question, window, cx);
    cx.spawn(async move |cx| {
        if asked.await.is_some() {
            cx.update(|cx| _ = Backend::app(cx).map(|app| app.start_tag_restore(run)));
        }
    })
    .detach();
}

impl Render for TagRuns {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let write = self.album.and_then(|album| {
            let (library, _) = LibraryData::global(cx).find(mm_domain::ids::ItemRef::Album(album))?;
            write_button("write-tags", library, album, cx)
        });
        let shown = if self.album.is_some() { SHOWN } else { self.runs.len() };
        let heading = if self.album.is_some() { "tags.runs" } else { "tags.runs_mp3" };
        let heading = (!self.runs.is_empty()).then(|| {
            let gap = px(if self.album.is_some() { 18. } else { 28. });
            div().mt(gap).font_weight(FontWeight::BOLD).child(t(heading))
        });
        div()
            .children(write.map(|write| div().flex().mt(px(18.)).child(write)))
            .children(heading)
            .children(self.runs.iter().take(shown).enumerate().map(|(index, run)| self.row(index, run, cx)))
    }
}
