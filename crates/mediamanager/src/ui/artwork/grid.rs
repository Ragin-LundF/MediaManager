//! All candidates of the current kind.

use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::v_virtual_list;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Size,
    Styled as _, StyledImage as _, Window, div, img, px, size,
};
use mm_domain::artwork::ArtworkCandidate;

use super::aside;
use super::bar::small_picture;
use super::page::ArtworkPage;
use super::rows::{Row, Rows};
use super::{is_cut_out, proportion};
use crate::app::i18n::{language, number, t};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{icon, ring};
use crate::ui::{RAIL_WIDTH, images};

const PADDING: f32 = 24.;
const GAP: f32 = 18.;
const HEADING: f32 = 46.;
/// Below an image: its size, and room to the next row.
const CAPTION: f32 = 46.;

/// Columns and their width.
fn columns(room: f32, proportion: f32) -> (usize, f32) {
    let least = if proportion >= 1. { 138. } else { 230. };
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few columns")]
    let count = ((room + GAP) / (least + GAP)).floor().max(1.) as u8;
    (usize::from(count), (room + GAP) / f32::from(count) - GAP)
}

pub(super) fn size_text(candidate: &ArtworkCandidate) -> Option<String> {
    Some(format!("{} × {}", candidate.width?, candidate.height?))
}

impl ArtworkPage {
    pub(super) fn grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = window.viewport_size().width;
        let (columns, width) = columns(
            f32::from(view) - RAIL_WIDTH - aside::width(window) - 2. * PADDING,
            proportion(self.item, self.kind),
        );
        let height = width * proportion(self.item, self.kind);
        let rows = self.rows(columns);
        let sizes: Vec<Size<_>> = rows
            .rows
            .iter()
            .map(|row| if matches!(row, Row::Heading(..) | Row::InFiles(_)) { HEADING } else { height + CAPTION })
            .map(|height| size(px(0.), px(height)))
            .collect();
        let list = v_virtual_list(cx.entity(), "artwork", Rc::new(sizes), move |page, range, window, cx| {
            range.map(|row| page.row(&rows, row, (width, height), window, cx)).collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.scroll);
        div()
            .debug_selector(|| "artwork-grid".into())
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
    }

    fn row(
        &self,
        rows: &Rows,
        row: usize,
        size: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        match &rows.rows[row] {
            heading @ (Row::Heading(_, count) | Row::InFiles(count)) => {
                let name = match heading {
                    Row::InFiles(_) => t("artwork.in_files").to_owned(),
                    Row::Heading(Some(code), _) => language(code),
                    _ => t("artwork.no_text").to_owned(),
                };
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .h(px(HEADING))
                    .pb(px(12.))
                    .px(px(PADDING))
                    .child(div().font_weight(FontWeight::BOLD).child(name))
                    .child(div().text_color(theme.colors.text_muted).child(number(*count)))
                    .into_any_element()
            }
            Row::Images(range) => {
                let cells: Vec<_> = range.clone().filter_map(|image| self.cell(image, size, window, cx)).collect();
                div().flex().gap(px(GAP)).px(px(PADDING)).children(cells).into_any_element()
            }
        }
    }

    fn cell(
        &self,
        image: usize,
        (width, height): (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let candidate = self.candidate(image)?;
        let theme = theme(cx);
        let is_chosen = self.own.is_none() && self.chosen == image;
        let picture = images::cover(small_picture(candidate), px(width), window, cx);
        let is_in_use = self.is_in_use(candidate, cx);
        let fit = if is_cut_out(self.kind) { ObjectFit::Contain } else { ObjectFit::Cover };
        let text = size_text(candidate).unwrap_or_default();
        let shadow = match (is_chosen, is_in_use) {
            (false, _) => theme.shadow_case.clone(),
            // Nothing would change.
            (true, true) => vec![ring(theme.colors.text_muted, 4.)],
            (true, false) => vec![ring(theme.colors.accent, 4.)],
        };
        let label = if is_in_use { format!("{}, {text}", t("artwork.now")) } else { text.clone() };
        let now = is_in_use.then(|| {
            div()
                .debug_selector(|| "image-now".into())
                .flex()
                .items_center()
                .gap(px(4.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.colors.text)
                .child(icon("check", px(14.)))
                .child(t("artwork.now"))
        });
        Some(
            Button::new(("image", image))
                .debug_selector(move || format!("image-{image}"))
                .focusable(false)
                .selected(is_chosen)
                .accessibility_label(format!("{} {label}", image + 1))
                .flex_col()
                .flex_none()
                .items_start()
                .gap(px(8.))
                .w(px(width))
                .on_click(cx.listener(move |page, event: &gpui_kit::ClickEvent, window, cx| {
                    page.choose(image, window, cx);
                    if event.click_count() == 2 {
                        page.toggle_preview(cx);
                    }
                }))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .rounded(theme.radius_case)
                        .overflow_hidden()
                        .bg(theme.colors.sleeve)
                        .shadow(shadow)
                        .children(
                            picture.map(|picture| img(picture).size_full().rounded(theme.radius_case).object_fit(fit)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .text_size(theme.text.small)
                        .text_color(theme.colors.text_muted)
                        .children(now)
                        .child(text),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_fill_the_room() {
        for (room, shape) in [(984., 1.5), (604., 1.5), (604., 0.5625)] {
            let (count, width) = columns(room, shape);
            let filled = f32::from(u8::try_from(count).unwrap()) * (width + GAP) - GAP;
            assert!((filled - room).abs() < 0.1, "{count} of {width}");
        }
        assert_eq!(columns(50., 1.5).0, 1);
    }
}
