//! What the question shows: the files, and on demand the changes in an NFO file.

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::Button;
use gpui_kit::component::dialog::{Dialog as Frame, DialogContent};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ListAlignment, ListState, ParentElement as _, Render, SharedString, Styled as _, Task, UniformListScrollHandle,
    Window, div, list, px, relative, uniform_list,
};
use mm_app::{FileChange, FileChangeKind, WritePreview};

use super::diff::{self, Line};
use super::parts::{bar, blank, draw, kind_color, kind_name, split};
use super::{Choice, Dialog, Question};
use crate::app::i18n::{number, t, tr};
use crate::app::settings_model::SettingsModel;
use crate::ui::theme::theme;
use crate::ui::widgets::choices;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};

const WIDTH: f32 = 760.;
/// For a question without files.
const NARROW: f32 = 520.;
const ROW: f32 = 28.;
/// Rows in sight, without and with the changes below them.
const MOST_ROWS: (usize, usize) = (11, 5);
const DIFF_HEIGHT: f32 = 300.;

#[derive(PartialEq)]
pub enum Phase {
    /// The preview is being made.
    Looking,
    Ready,
}

pub struct Confirm {
    question: Question,
    preview: Option<WritePreview>,
    has_changed: bool,
    phase: Phase,
    changes: Vec<FileChange>,
    rows: Vec<Row>,
    /// The file whose changes are shown.
    opened: Option<Opened>,
    scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
    /// Counts on while the preview is made.
    progress: Option<Task<()>>,
}

#[derive(Clone, Copy)]
enum Row {
    /// The first file of a title, which has the name.
    Title(usize),
    File(usize),
}

struct Opened {
    change: usize,
    /// `None` while it is read.
    content: Option<Content>,
    _reading: Task<()>,
}

enum Content {
    Unreadable,
    Lines(Vec<Line>, ListState),
}

impl Confirm {
    pub fn new(
        question: Question,
        preview: Option<WritePreview>,
        has_changed: bool,
        phase: Phase,
        cx: &mut Context<Self>,
    ) -> Self {
        let progress = (phase == Phase::Looking && question.count > 1).then(|| {
            cx.spawn(async move |view, cx| {
                while view.update(cx, |_, cx| cx.notify()).is_ok() {
                    cx.background_executor().timer(Duration::from_millis(200)).await;
                }
            })
        });
        Self {
            question,
            preview,
            has_changed,
            phase,
            changes: Vec::new(),
            rows: Vec::new(),
            opened: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            progress,
        }
    }

    /// The preview is complete.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Ready;
        self.progress = None;
        self.changes = self.preview.as_ref().map_or_default(WritePreview::changes);
        let has_titles = self.changes.iter().any(|change| change.title != self.changes[0].title);
        self.rows.clear();
        for (index, change) in self.changes.iter().enumerate() {
            let is_first = index == 0 || self.changes[index - 1].title != change.title;
            self.rows.extend((has_titles && is_first).then_some(Row::Title(index)));
            self.rows.push(Row::File(index));
        }
        cx.notify();
    }

    /// Files that would change.
    fn count(&self) -> usize {
        self.changes.iter().filter(|change| change.kind != FileChangeKind::Left).count()
    }

    fn write_label(&self) -> SharedString {
        let count = self.count();
        let n = number(count);
        match &self.question.button {
            Some(what) if count == 0 => what.clone(),
            Some(what) => {
                tr(if count == 1 { "confirm.do_one" } else { "confirm.do" }, &[("what", what), ("n", &n)]).into()
            }
            None => tr(if count == 1 { "confirm.write_one" } else { "confirm.write" }, &[("n", &n)]).into(),
        }
    }

    fn toggle_changes(&mut self, cx: &mut Context<Self>) {
        match self.changes.iter().position(FileChange::has_texts).filter(|_| self.opened.is_none()) {
            Some(first) => self.open(first, cx),
            None => self.opened = None,
        }
        cx.notify();
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((preview, change)) = self.preview.clone().zip(self.changes.get(index).cloned()) else { return };
        let read = cx.background_spawn(async move {
            let texts = preview.texts(&change).inspect_err(|error| tracing::warn!(%error, "no changes to show"));
            texts.ok().map(|(old, new)| diff::lines(old.as_deref(), &new))
        });
        let reading = cx.spawn(async move |view, cx| {
            let lines = read.await;
            let _ = view.update(cx, |view, cx| {
                if let Some(opened) = &mut view.opened {
                    opened.content = Some(lines.map_or(Content::Unreadable, |lines| {
                        let state = ListState::new(lines.len(), ListAlignment::Top, px(200.));
                        Content::Lines(lines, state)
                    }));
                }
                cx.notify();
            });
        });
        self.opened = Some(Opened { change: index, content: None, _reading: reading });
        cx.notify();
    }

    /// Whether files that go or are replaced can be lost for good. No preview knows which drive has a trash.
    fn may_delete(&self, cx: &App) -> bool {
        let goes = |change: &FileChange| matches!(change.kind, FileChangeKind::Trashed | FileChangeKind::Replaced);
        cx.global::<SettingsModel>().0.delete_without_trash
            && (self.question.may_lose_files || self.changes.iter().any(goes))
    }

    /// "Files: 5 (New: 3, Replaced: 2)"
    fn summary(&self) -> String {
        let mut kinds: BTreeMap<u8, (usize, &'static str)> = BTreeMap::new();
        for change in &self.changes {
            let (order, name) = kind_name(&change.kind);
            kinds.entry(order).or_insert((0, name)).0 += 1;
        }
        let kinds: Vec<String> = kinds.values().map(|(count, name)| format!("{name}: {}", number(*count))).collect();
        format!("{} ({})", tr("confirm.files", &[("n", &number(self.changes.len()))]), kinds.join(", "))
    }

    fn file_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let most = if self.opened.is_some() { MOST_ROWS.1 } else { MOST_ROWS.0 };
        #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
        let height = px(ROW * self.rows.len().min(most) as f32);
        let draw = cx.processor(|view: &mut Self, range: Range<usize>, _: &mut Window, cx| {
            let rows: Vec<Row> = view.rows.get(range).unwrap_or_default().to_vec();
            rows.into_iter().map(|row| view.row(row, cx)).collect::<Vec<_>>()
        });
        div()
            .debug_selector(|| "confirm-files".into())
            .rounded(theme(cx).radius_control)
            .border_1()
            .border_color(theme(cx).colors.line)
            .overflow_hidden()
            .relative()
            .child(uniform_list("confirm-files", self.rows.len(), draw).track_scroll(&self.scroll).h(height))
            .child(bar(&self.scroll))
            .into_any_element()
    }

    fn row(&self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let index = match row {
            Row::File(index) => index,
            Row::Title(index) => {
                return div()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(ROW))
                    .px(px(10.))
                    .bg(theme.colors.surface_sunken)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().truncate().child(self.changes[index].title.clone()))
                    .into_any_element();
            }
        };
        let change = &self.changes[index];
        let color = kind_color(&change.kind, cx);
        let note =
            if change.is_damaged { Some(t("confirm.damaged")) } else { change.is_later.then(|| t("confirm.later")) };
        let (folder, name) = split(&change.path);
        let name = match &change.kind {
            FileChangeKind::Moved(old) => format!("{name} ← {}", old.display()),
            _ => name,
        };
        let is_open = self.opened.as_ref().is_some_and(|opened| opened.change == index);
        let line = div()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .child(div().flex_none().w(px(100.)).text_color(color).child(kind_name(&change.kind).1))
            .child(div().flex_shrink_1().min_w_0().truncate().text_color(theme.colors.text_muted).child(folder))
            .child(div().flex_shrink_1().min_w(px(120.)).truncate().child(name))
            .children(note.map(|note| {
                div()
                    .flex_none()
                    .pl(px(10.))
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(note)
            }));
        if !change.has_texts() {
            return div().flex().items_center().h(px(ROW)).px(px(10.)).child(line).into_any_element();
        }
        Button::new(("confirm-file", index))
            .debug_selector(move || format!("confirm-file-{index}"))
            .accessibility_label(format!("{}: {}", t("confirm.show"), change.path.display()))
            .w_full()
            .h(px(ROW))
            .px(px(10.))
            .text_size(theme.text.body)
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.bg(theme.colors.selected))
            .when(is_open, |row| row.bg(theme.colors.selected))
            .child(line)
            .on_click(cx.listener(move |view, _, _, cx| view.open(index, cx)))
            .into_any_element()
    }

    fn changes_of(&self, opened: &Opened, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let change = &self.changes[opened.change];
        let damaged = change.is_damaged.then(|| {
            let key =
                if change.kind == FileChangeKind::Left { "confirm.damaged_stays" } else { "confirm.damaged_text" };
            div().text_color(theme.colors.warn).child(t(key))
        });
        let content = match &opened.content {
            None => div().into_any_element(),
            Some(Content::Unreadable) => div().p(px(10.)).child(t("confirm.unreadable")).into_any_element(),
            Some(Content::Lines(_, state)) => {
                let draw = cx.processor(|view: &mut Self, index: usize, _: &mut Window, cx| {
                    let lines = view.opened.as_ref().and_then(|opened| opened.content.as_ref());
                    match lines {
                        Some(Content::Lines(lines, _)) => lines.get(index).map_or_else(blank, |line| draw(line, cx)),
                        _ => blank(),
                    }
                });
                div()
                    .relative()
                    .size_full()
                    .child(list(state.clone(), draw).size_full())
                    .child(bar(state))
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(damaged)
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(split(&change.path).1))
            .child(
                div()
                    .debug_selector(|| "confirm-changes".into())
                    .h(px(DIFF_HEIGHT))
                    .rounded(theme.radius_control)
                    .border_1()
                    .border_color(theme.colors.line)
                    .bg(theme.colors.surface_sunken)
                    .overflow_hidden()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(theme.text.small)
                    .line_height(relative(1.5))
                    .child(content),
            )
            .into_any_element()
    }

    fn waiting(&self) -> String {
        match &self.preview {
            Some(preview) if self.question.count > 1 => {
                let (done, count) = (number(preview.done()), number(self.question.count));
                tr("confirm.looking_at", &[("a", &done), ("b", &count)])
            }
            _ => t("confirm.looking").to_owned(),
        }
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let muted = theme.colors.text_muted;
        let column = div()
            .focus_area("confirm", self.question.title.clone(), &self.focus)
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_size(theme.text.body)
            .line_height(relative(1.5))
            .when(self.has_changed, |column| {
                column.child(
                    div()
                        .debug_selector(|| "confirm-changed".into())
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(theme.radius_control)
                        .bg(theme.colors.warn_soft)
                        .child(t("confirm.changed")),
                )
            })
            .children(self.question.text.clone().map(|text| div().debug_selector(|| "confirm-text".into()).child(text)))
            .when(self.may_delete(cx), |column| {
                let text = div().debug_selector(|| "confirm-may-delete".into()).child(t("confirm.may_delete"));
                column.child(text.text_color(theme.colors.error))
            });
        if self.phase == Phase::Looking {
            let text = self.waiting();
            return column.child(div().debug_selector(|| "confirm-looking".into()).text_color(muted).child(text));
        }
        if self.changes.is_empty() {
            return column;
        }
        let to_trash = match self.changes.iter().filter(|change| change.kind == FileChangeKind::Replaced).count() {
            0 => None,
            1 => Some(t("confirm.old_to_trash_one")),
            _ => Some(t("confirm.old_to_trash")),
        };
        let has_texts = self.changes.iter().any(FileChange::has_texts);
        let column = column
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(10.))
                    .child(self.summary())
                    .children(to_trash.map(|text| div().text_color(muted).child(text))),
            )
            .child(self.file_list(cx))
            .when(has_texts, |column| {
                let (label, icon) = match self.opened {
                    Some(_) => (t("confirm.hide"), "chevron-down"),
                    None => (t("confirm.show"), "chevron-right"),
                };
                let button = PushButton::new("confirm-show", label).quiet().with_icon(icon);
                let button = button.on_click(cx.listener(|view, _, _, cx| view.toggle_changes(cx)));
                column.child(div().flex().child(button))
            });
        match &self.opened {
            Some(opened) => column.child(self.changes_of(opened, cx)),
            None => column,
        }
    }
}

/// Puts the content and the buttons into the frame of the dialog.
pub fn dress(frame: Frame, dialog: &Dialog, cx: &App) -> Frame {
    let theme = theme(cx);
    let view = dialog.view.read(cx);
    let is_ready = view.phase == Phase::Ready;
    let press = |choice: Option<Choice>| {
        let dialog = dialog.clone();
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            window.close_dialog(cx);
            dialog.answer(choice);
        }
    };
    // Without a file there is nothing to choose.
    let has_choice = view.question.can_keep_files && (!is_ready || view.preview.is_none() || view.count() > 0);
    let app_only = has_choice.then(|| {
        PushButton::new("confirm-app-only", t("confirm.app_only"))
            .disabled(!is_ready)
            .on_click(press(Some(Choice::AppOnly)))
    });
    let write = is_ready.then(|| {
        let button = PushButton::new("confirm-write", view.write_label()).on_click(press(Some(Choice::Write)));
        if view.question.is_dangerous { button.danger() } else { button.primary() }
    });
    let buttons = choices()
        .child(PushButton::new("confirm-cancel", t("common.cancel")).quiet().key("esc").on_click(press(None)))
        .children(app_only)
        .children(write);
    let (entered, closed, content) = (dialog.clone(), dialog.clone(), dialog.view.clone());
    frame
        .w(px(if view.preview.is_some() { WIDTH } else { NARROW }))
        .rounded(theme.radius_panel)
        .title(view.question.title.clone())
        .footer(buttons)
        .on_ok(move |_, _, _| {
            if is_ready {
                entered.answer(Some(Choice::Write));
            }
            is_ready
        })
        // After any answer; only the first one counts.
        .on_close(move |_, _, _| closed.answer(None))
        .content(move |frame: DialogContent, _, _| frame.child(content.clone()))
}
