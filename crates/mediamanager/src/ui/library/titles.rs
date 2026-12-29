//! Rows of covers and of spines.

use gpui_kit::base::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
    relative,
};

use super::facts::albums_text;
use super::rows::{Rows, SHELF_TOP, WALL_TOP};
use super::{LibraryView, side};
use crate::app::i18n::t;
use crate::app::title::{Gap, Title, TitleRow};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::shelf::{SPINE_TOP, Standing, board, cover, gap_icon, spine};

impl LibraryView {
    fn standing(&self, position: usize, title: &Title) -> Standing {
        Standing {
            selected: self.selection.contains(title.item()),
            focused: self.cursor == position && self.shows_cursor,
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
        let folders = self.folders().len();
        let is_first = positions.start == folders;
        let mut covers = div().flex().gap(px(20.)).px(side());
        let mut captions = div().flex().gap(px(20.)).px(side());
        for position in positions {
            let Some(title) = self.title(position) else { continue };
            let standing = self.standing(position, title);
            let home = self.arranged.level.as_ref().and_then(|level| level.homes.get(position - folders));
            let caption = div()
                .flex_none()
                .w(width)
                .child(caption(position, title, cx))
                .children(home.map(|home| home_line(home, cx)));
            let cover = cover(cover_id(position), title, color, width, standing, window, cx).on_click(cx.listener(
                move |view, event: &ClickEvent, window, cx| view.click(position, event.modifiers(), window, cx),
            ));
            let hovered = SharedString::from(format!("title-{position}"));
            covers = covers.child(
                Self::pressable(position, cx)
                    .group(hovered.clone())
                    .child(cover)
                    .when(!standing.selected, |cover| cover.child(self.tick(position, hovered, cx))),
            );
            captions = captions.child(caption);
        }
        div()
            .w_full()
            .when(is_first, |line| line.pt(px(WALL_TOP)))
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
            let standing = self.standing(position, title);
            let spine = spine(cover_id(position), title, color, standing, window, cx).on_click(cx.listener(
                move |view, event: &ClickEvent, window, cx| view.click(position, event.modifiers(), window, cx),
            ));
            spines = spines.child(Self::pressable(position, cx).child(spine));
        }
        div().w_full().child(spines).child(board(cx)).into_any_element()
    }
}

impl LibraryView {
    /// A place for a title that opens its menu with a right click.
    fn pressable(position: usize, cx: &Context<Self>) -> Div {
        div()
            .debug_selector(|| format!("title-{position}"))
            .relative()
            .flex_none()
            .on_mouse_down(MouseButton::Right, cx.listener(move |view, _, _, cx| view.choose_for_menu(position, cx)))
    }

    /// The empty box that selects a title. It shows under the mouse, and everywhere once something is selected.
    fn tick(&self, position: usize, hovered: SharedString, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        Button::new(("tick", position))
            .focusable(false)
            .accessibility_label(t("library.select"))
            .absolute()
            .left(px(6.))
            // The cover rises under the mouse, and this box shows then.
            .top(px(if self.selection.is_empty() { 0. } else { 6. }))
            .size(px(24.))
            .justify_center()
            .rounded(theme.radius_control.min(px(5.)))
            .border(px(1.5))
            .border_color(theme.colors.text)
            .bg(theme.colors.surface_raised)
            .when(self.selection.is_empty(), |tick| tick.opacity(0.).group_hover(hovered, |style| style.opacity(1.)))
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if event.modifiers().shift {
                    view.click(position, event.modifiers(), window, cx);
                } else {
                    view.toggle(position, cx);
                }
            }))
    }
}

fn cover_id(position: usize) -> ElementId {
    ("title", position).into()
}

/// Where a hit of a search lies. The end says more than the start.
fn home_line(home: &str, cx: &gpui_kit::App) -> gpui_kit::Div {
    let theme = theme(cx);
    div()
        .px(px(1.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_start()
        .text_size(theme.text.small)
        .text_color(theme.colors.text_muted)
        .child(home.to_owned())
}

/// Up to two lines for the name, then what an album or artist has besides it.
pub fn music_caption(position: usize, title: &Title, with_artist: bool, cx: &gpui_kit::App) -> gpui_kit::Div {
    let theme = theme(cx);
    let detail = match &title.row {
        TitleRow::Album(row) if with_artist => row.artist.clone(),
        TitleRow::Artist(row) => albums_text(row.album_count),
        _ => String::new(),
    };
    // Sleeves say the first two themselves.
    let is_blank = title.poster().is_none();
    let gap = title.first_gap().filter(|gap| !is_blank || !matches!(gap, Gap::Match | Gap::Poster));
    let name = SharedString::from(title.name().to_owned());
    div()
        .flex_none()
        .pt(px(6.))
        .px(px(1.))
        .text_size(theme.text.small)
        .line_height(relative(1.35))
        .child(
            div()
                .id(("name", position))
                .line_clamp(2)
                .text_ellipsis()
                .font_weight(FontWeight::SEMIBOLD)
                .tooltip({
                    let name = name.clone();
                    move |window, cx| Tooltip::new(name.clone()).build(window, cx)
                })
                .child(name),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_color(theme.colors.text_muted)
                .children(gap.map(|gap| icon(gap_icon(gap), px(14.)).text_color(theme.colors.warn)))
                .when(!detail.is_empty(), |line| line.child(div().flex_1().min_w_0().truncate().child(detail)))
                .children(title.year().map(|year| div().flex_none().child(year.to_string()))),
        )
}

fn caption(position: usize, title: &Title, cx: &gpui_kit::App) -> gpui_kit::Div {
    if title.is_music() {
        return music_caption(position, title, true, cx);
    }
    let theme = theme(cx);
    let unknown = title.is_unknown();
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
