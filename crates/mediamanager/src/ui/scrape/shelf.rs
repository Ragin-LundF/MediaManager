//! What is done stands on the shelf, what is left are holes in it.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, px, rems};

use super::flight::note;
use super::page::MatchPage;
use super::queue::Fate;
use crate::app::backend::online::{self, Source};
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::Turned;
use crate::ui::widgets::shelf::board;

/// More would be too thin to read.
const SLOTS: usize = 40;
/// Of a longer queue this many done ones stay in view.
const DONE: usize = 30;
const WIDEST: f32 = 35.;

impl MatchPage {
    pub(super) fn shelf(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let is_short = window.viewport_size().height <= px(800.);
        let height = if is_short { 76. } else { 100. };
        let log = self.queue.log();
        let first = if self.queue.len() > SLOTS { log.len().saturating_sub(DONE) } else { 0 };
        let left = (self.queue.len() - log.len()).min(SLOTS - (log.len() - first));
        let flying = self.flight.as_ref().map(|flight| flight.index);
        let done: Vec<_> = log[first..]
            .iter()
            .map(
                |index| {
                    if flying == Some(*index) { None } else { self.case_back(*index, height, is_short, window, cx) }
                },
            )
            .collect();
        let count = done.len();
        let slots = done.into_iter().chain((0..left).map(|_| None)).enumerate().map(|(place, back)| {
            let is_empty = back.is_none();
            div()
                .relative()
                .flex_1()
                .min_w(px(3.))
                .max_w(px(WIDEST))
                .h_full()
                .when(is_empty, |slot| {
                    let hole = div().size_full().border_1().border_b_0().border_dashed();
                    slot.child(hole.border_color(theme.colors.gap).opacity(0.55))
                })
                .children(back)
                .when(place == count, |slot| slot.child(note(&self.places.slot)))
        });
        div()
            .debug_selector(|| "done-shelf".into())
            .flex()
            .flex_col()
            .flex_none()
            .justify_end()
            .h(px(height) + theme.board_height + px(8.))
            .child(div().flex().items_end().gap(px(2.)).h(px(height)).px(px(20.)).children(slots))
            .child(board(cx))
    }

    /// The back of a title that is done. `None` for a file that stayed without one.
    fn case_back(
        &self,
        index: usize,
        height: f32,
        is_short: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let entry = self.queue.entry(index);
        let theme = theme(cx);
        let (name, year, poster) = match &entry.fate {
            Fate::Taken(result) => {
                let poster = result.poster_url.as_ref().map(|url| online::picture(Source::Url(url.clone())));
                (result.title.clone(), result.year, poster)
            }
            Fate::Matched => (entry.title.name().to_owned(), entry.title.year(), entry.title.poster()),
            Fate::Open | Fate::Skipped | Fate::Dismissed => return None,
        };
        let (background, band, ink) = match poster.and_then(|poster| images::spine_colors(poster, window, cx)) {
            Some(colors) => (colors.background.into(), colors.band.into(), colors.ink.into()),
            None => (theme.colors.sleeve, theme.library_color("graphite"), theme.colors.on_sleeve),
        };
        let band_height = [6., 14., 26.][name.len() % 3] * if is_short { 0.6 } else { 1. };
        let foot = if is_short { 5. } else { 22. };
        let back = Turned {
            text: name.into(),
            family: theme.font_spine.clone(),
            weight: theme.spine_weight,
            size: rems(0.6875),
            color: ink,
            length: px(height - band_height - 6. - foot),
        };
        Some(
            div()
                .debug_selector(|| "done-title".into())
                .flex()
                .flex_col()
                .items_center()
                .size_full()
                .rounded_t(px(2.))
                .overflow_hidden()
                .bg(background)
                .text_color(ink)
                .child(div().w_full().h(px(band_height)).flex_none().bg(band))
                .child(div().flex_1().pt(px(6.)).child(back))
                .when(!is_short, |back| {
                    let year = year.map(|year| format!("{:02}", year % 100));
                    back.child(div().h(px(12.)).mb(px(6.)).text_size(px(9.)).line_height(px(12.)).children(year))
                }),
        )
    }
}
