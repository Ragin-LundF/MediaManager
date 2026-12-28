//! Rows of covers and of spines.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, FontWeight, Hsla, IntoElement as _, ParentElement as _, Styled as _,
    Window, div, px,
};

use super::rows::{Rows, SHELF_TOP, WALL_TOP};
use super::{LibraryView, side};
use crate::app::i18n::t;
use crate::app::title::{Gap, Title};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::shelf::{SPINE_TOP, Standing, board, cover, gap_icon, spine};

impl LibraryView {
    fn standing(&self, position: usize, title: &Title, window: &Window) -> Standing {
        Standing {
            selected: self.selected.contains(&title.item()),
            focused: self.cursor == position && self.titles_focus.is_focused(window),
        }
    }

    pub(super) fn poster_row(
        &mut self,
        rows: &Rows,
        row: usize,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = px(rows.cover_width);
        let positions = rows.ranges[row].clone();
        let mut covers = div().flex().gap(px(20.)).px(side());
        let mut captions = div().flex().gap(px(20.)).px(side());
        for position in positions {
            let Some(title) = self.title(position) else { continue };
            let standing = self.standing(position, title, window);
            let cover = cover(cover_id(position), title, color, width, standing, window, cx).on_click(cx.listener(
                move |view, event: &ClickEvent, window, cx| view.click(position, event.modifiers(), window, cx),
            ));
            covers = covers.child(cover);
            captions = captions.child(caption(title, cx).w(width));
        }
        div()
            .w_full()
            .when(row == 0, |line| line.pt(px(WALL_TOP)))
            .child(covers)
            .child(board(cx))
            .child(captions)
            .into_any_element()
    }

    pub(super) fn shelf_row(
        &mut self,
        rows: &Rows,
        row: usize,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut spines =
            div().flex().gap(px(1.)).px(side()).pt(px(if row == 0 { SHELF_TOP + SPINE_TOP } else { SPINE_TOP }));
        for position in rows.ranges[row].clone() {
            let Some(title) = self.title(position) else { continue };
            let standing = self.standing(position, title, window);
            let spine = spine(cover_id(position), title, color, standing, window, cx).on_click(cx.listener(
                move |view, event: &ClickEvent, window, cx| view.click(position, event.modifiers(), window, cx),
            ));
            spines = spines.child(spine);
        }
        div().w_full().child(spines).child(board(cx)).into_any_element()
    }
}

fn cover_id(position: usize) -> ElementId {
    ("title", position).into()
}

fn caption(title: &Title, cx: &gpui_kit::App) -> gpui_kit::Div {
    let theme = theme(cx);
    let unknown = title.has(Gap::Match);
    let name = if unknown { t("library.unknown").to_owned() } else { title.name().to_owned() };
    // Blank sleeves say it themselves.
    let gap = title.first_gap().filter(|gap| !matches!(gap, Gap::Match | Gap::Poster));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .pt(px(6.))
        .px(px(1.))
        .text_size(theme.text.small)
        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
        .children(gap.map(|gap| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.))
                .text_color(theme.colors.warn)
                .child(icon(gap_icon(gap), px(14.)))
                .when(gap == Gap::Episodes, |mark| mark.child(title.missing_episodes().to_string()))
        }))
        .children(
            title
                .year()
                .filter(|_| !unknown)
                .map(|year| div().flex_none().text_color(theme.colors.text_muted).child(year.to_string())),
        )
}
