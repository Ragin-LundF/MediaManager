//! Everything that happened while the app is open, latest first.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, list, px,
};

use crate::app::backend::Backend;
use crate::app::commands::read_only;
use crate::app::i18n::{clock, number, t};
use crate::app::logbook::{Detail, Entry, Logbook, Mark, file_text, more_problems_text, more_text};
use crate::ui::confirm::{bar, kind_color, kind_name};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, Segment, icon, segments};
use crate::ui::widgets::{crumb_with, empty, toast};

const PADDING: f32 = 20.;
const GAP: f32 = 12.;
const TIME: f32 = 62.;
const MARK: f32 = 16.;
/// The words of files and problems.
const KIND: f32 = 110.;

pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(LogPage::new);
    Page::new(&view, cx)
}

struct LogPage {
    only_problems: bool,
    rows: Rc<Vec<Row>>,
    /// Entries from this id on are not listed yet.
    next: u64,
    list: ListState,
    focus: FocusHandle,
    _logbook: Subscription,
}

/// A line of an entry: its head, or one of its details.
#[derive(Clone, Copy)]
struct Row {
    entry: u64,
    detail: Option<usize>,
}

impl LogPage {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            only_problems: false,
            rows: Rc::default(),
            next: 0,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            focus: cx.focus_handle(),
            _logbook: cx.observe_global::<Logbook>(|page, cx| {
                page.update_rows(cx);
                cx.notify();
            }),
        };
        page.update_rows(cx);
        page
    }

    /// New entries come above and old ones go below, so what is read stays where it is.
    fn update_rows(&mut self, cx: &App) {
        let entries = cx.try_global::<Logbook>().into_iter().flat_map(|logbook| logbook.entries(self.only_problems));
        let rows: Vec<Row> = entries
            .flat_map(|entry| {
                let details = entry.details(self.only_problems).map(|(index, _)| Some(index));
                std::iter::once(None).chain(details).map(|detail| Row { entry: entry.id, detail })
            })
            .collect();
        let added = rows.iter().take_while(|row| row.entry >= self.next).count();
        let kept = rows.len() - added;
        let top = self.list.logical_scroll_top();
        let is_at_top = top.item_ix == 0 && top.offset_in_item <= px(0.);
        self.list.splice(kept..self.rows.len(), 0);
        self.list.splice(0..0, added);
        if is_at_top {
            self.list.scroll_to(ListOffset::default());
        }
        self.next = rows.first().map_or(self.next, |row| row.entry + 1);
        self.rows = Rc::new(rows);
    }

    fn show(&mut self, only_problems: bool, cx: &mut Context<Self>) {
        self.only_problems = only_problems;
        (self.rows, self.next) = (Rc::default(), 0);
        self.list.reset(0);
        self.update_rows(cx);
        cx.notify();
    }

    fn tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let counts = [false, true].map(|only| cx.try_global::<Logbook>().map_or(0, |log| log.entries(only).count()));
        let page = cx.entity();
        let choice = |only_problems: bool, key| {
            let page = page.clone();
            let label = format!("{} {}", t(key), number(counts[usize::from(only_problems)]));
            Segment::new(label, self.only_problems == only_problems, move |_, cx| {
                page.update(cx, |page, cx| page.show(only_problems, cx));
            })
        };
        let choices = vec![choice(false, "logbook.all"), choice(true, "logbook.problems")];
        let only_problems = self.only_problems;
        let copy = PushButton::new("copy-log", t("logbook.copy"))
            .with_icon("copy")
            .disabled(self.rows.is_empty())
            .on_click(move |_, window, cx| {
                copy(cx.global::<Logbook>().plain(only_problems), window, cx);
            });
        // An offline library and the demo write none.
        let file = Backend::log_file(cx).filter(|_| read_only(cx).is_none());
        let show = PushButton::new("show-log-file", t("logbook.show_file"))
            .with_icon("file-text")
            .hint(file.is_none().then(|| t("logbook.no_file")))
            .on_click(move |_, _, cx| {
                if let Some(file) = &file {
                    cx.reveal_path(file);
                }
            });
        vec![
            segments("log-filter", t("logbook.title"), choices, cx).into_any_element(),
            copy.into_any_element(),
            show.into_any_element(),
        ]
    }

    fn body(&self, cx: &App) -> AnyElement {
        if self.rows.is_empty() {
            let (title, text) = if self.only_problems {
                ("logbook.no_problems", "logbook.no_problems_text")
            } else {
                ("logbook.empty", "logbook.empty_text")
            };
            return empty(t(title), t(text), false, Vec::new(), cx).into_any_element();
        }
        let (rows, only_problems) = (Rc::clone(&self.rows), self.only_problems);
        let draw = move |index: usize, _: &mut Window, cx: &mut App| draw(rows[index], index == 0, only_problems, cx);
        div()
            .id("log")
            .debug_selector(|| "log".into())
            .role(Role::List)
            .relative()
            .flex_1()
            .min_h_0()
            .child(list(self.list.clone(), draw).size_full())
            .child(bar(&self.list))
            .into_any_element()
    }
}

impl Focusable for LogPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LogPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = self.tools(cx);
        div()
            .focus_area("log-page", t("logbook.title"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(crumb_with(t("common.back"), tools))
            .child(self.body(cx))
    }
}

fn copy(text: String, window: &mut Window, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    toast(t("common.copied"), window, cx);
}

fn draw(row: Row, is_first: bool, only_problems: bool, cx: &App) -> AnyElement {
    let Some(entry) = cx.global::<Logbook>().get(row.entry) else { return div().into_any_element() };
    let line = match row.detail {
        None => head(entry, is_first, only_problems, cx),
        Some(index) => detail(&entry.details[index], cx),
    };
    line.into_any_element()
}

fn head(entry: &Entry, is_first: bool, only_problems: bool, cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let colors = &theme.colors;
    let (name, color, state) = match entry.mark {
        Mark::Message => ("message-square", colors.text_muted, colors.text_muted),
        Mark::Done => ("circle-check", colors.ok, colors.text_muted),
        Mark::Stopped => ("x", colors.text_muted, colors.text_muted),
        Mark::Problem => ("circle-alert", colors.error, colors.error),
    };
    let id = entry.id;
    let copy = PushButton::icon(("copy-entry", id), "copy", t("logbook.copy_one")).muted(true).on_click(
        move |_, window, cx| {
            let text = cx.global::<Logbook>().get(id).map(|entry| entry.plain(only_problems));
            if let Some(text) = text {
                copy(text, window, cx);
            }
        },
    );
    let line = div().flex().w_full().items_start().gap(px(GAP)).px(px(PADDING)).py(px(5.)).line_height(px(20.));
    let line = if is_first { line } else { line.border_t_1().border_color(colors.line) };
    line.child(div().flex_none().w(px(TIME)).pt(px(4.)).text_color(colors.text_muted).child(clock(entry.time)))
        .child(div().flex_none().w(px(MARK)).pt(px(6.)).child(icon(name, px(MARK)).text_color(color)))
        .child(div().flex_1().min_w_0().pt(px(4.)).font_weight(FontWeight::MEDIUM).child(entry.text.clone()))
        .child(div().flex_none().max_w(px(360.)).pt(px(4.)).text_color(state).child(entry.state.clone()))
        .child(copy)
}

fn detail(detail: &Detail, cx: &App) -> gpui_kit::Div {
    let colors = &theme(cx).colors;
    let (kind, color, text) = match detail {
        Detail::Problem(problem) => (t("logbook.problem"), colors.error, problem.clone()),
        Detail::Hint(hint) => (t("logbook.hint"), colors.text_muted, hint.clone()),
        Detail::File(file) => (kind_name(&file.kind).1, kind_color(&file.kind, cx), file_text(file)),
        Detail::MoreProblems(count) => ("", colors.text_muted, more_problems_text(*count)),
        Detail::More(count) => ("", colors.text_muted, more_text(*count)),
    };
    div()
        .flex()
        .w_full()
        .items_start()
        .gap(px(GAP))
        .pl(px(PADDING + TIME + MARK + 2. * GAP))
        .pr(px(PADDING))
        .pb(px(4.))
        .child(div().flex_none().w(px(KIND)).text_color(color).child(kind))
        .child(div().flex_1().min_w_0().child(text))
}
