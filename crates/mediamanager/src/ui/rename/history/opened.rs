//! All names of one past rename.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Task, Window, div, px, uniform_list,
};
use mm_domain::rename::RenameRun;

use super::super::list::{ChangeLook, change_line};
use super::journal::{self, Line};
use super::{HistoryPage, heading, undo_button};
use crate::app::actions::Back;
use crate::app::backend;
use crate::ui::theme::theme;

pub struct Opened {
    run: RenameRun,
    lines: Rc<[Line]>,
    _loading: Task<()>,
}

impl HistoryPage {
    pub(super) fn open(&mut self, run: RenameRun, window: &mut Window, cx: &mut Context<Self>) {
        let (id, state) = (run.id, run.state);
        let operations = backend::rename::operations(id, cx);
        let loading = cx.spawn(async move |page, cx| {
            let Ok(operations) = operations.await else { return };
            let lines = cx.background_spawn(async move { journal::lines(state, &operations) }).await;
            let _ = page.update(cx, |page, cx| {
                if let Some(opened) = &mut page.opened {
                    opened.lines = lines.into();
                }
                cx.notify();
            });
        });
        self.opened = Some(Opened { run, lines: Rc::default(), _loading: loading });
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn opened_run(&self, opened: &Opened, is_busy: bool, cx: &App) -> AnyElement {
        let theme = theme(cx);
        // Its state may have changed since the click.
        let runs = self.runs.iter().flatten().flatten();
        let run = runs.into_iter().find(|run| run.id == opened.run.id).unwrap_or(&opened.run);
        let lines = Rc::clone(&opened.lines);
        let draw = move |range: Range<usize>, _: &mut Window, cx: &mut App| {
            let line = |at: usize| {
                let line = &lines[at];
                let look = ChangeLook { is_folder: line.is_folder, ..ChangeLook::default() };
                change_line(at, &line.from, &line.to, look, cx)
            };
            range.map(line).collect::<Vec<_>>()
        };
        div()
            .debug_selector(|| "opened-run".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .px(px(20.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(theme.colors.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme.text.lead)
                            .font_weight(FontWeight::BOLD)
                            .child(heading(run, cx)),
                    )
                    .children(undo_button(run, is_busy, cx)),
            )
            .child(uniform_list("run-lines", opened.lines.len(), draw).flex_1())
            .into_any_element()
    }
}
