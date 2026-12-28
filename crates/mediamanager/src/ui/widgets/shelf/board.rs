use gpui_kit::{
    App, Bounds, Hsla, IntoElement, ParentElement as _, Pixels, Styled as _, canvas, div, fill, point, px, size,
};

use crate::ui::theme::{BoardPattern, Theme, theme};
use crate::ui::widgets::controls::paint_polygon;

/// Distance between the screws of the steel board.
const SCREWS: f32 = 24.;

/// The board that covers and spines stand on, as wide as its parent.
pub fn board(cx: &App) -> impl IntoElement + use<> {
    board_of(&theme(cx))
}

/// The board of any theme, for previews.
pub fn board_of(theme: &Theme) -> impl IntoElement + use<> {
    let colors = theme.colors.clone();
    let base = div().w_full().flex_none().h(theme.board_height);
    match theme.board {
        BoardPattern::Dots => base.bg(colors.shelf).child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let mut x = bounds.left() + px(SCREWS / 2.);
                    while x < bounds.right() {
                        let screw = Bounds::centered_at(point(x, bounds.center().y), size(px(3.4), px(3.4)));
                        window.paint_quad(fill(screw, colors.shelf_lip).corner_radii(px(1.7)));
                        x += px(SCREWS);
                    }
                },
            )
            .size_full(),
        ),
        BoardPattern::Stripes3 => base.flex().flex_col().children(
            [colors.stripe_1, colors.stripe_2, colors.stripe_3]
                .into_iter()
                .flatten()
                .map(|stripe| div().w_full().flex_1().bg(stripe)),
        ),
        BoardPattern::DoubleLine => base
            .flex()
            .flex_col()
            .justify_between()
            .child(div().w_full().h(px(2.)).bg(colors.shelf))
            .child(div().w_full().h(px(3.)).bg(colors.shelf)),
        BoardPattern::Bars8 => {
            base.flex().children(colors.shelf_bars.into_iter().map(|bar| div().h_full().flex_1().bg(bar)))
        }
        BoardPattern::Cut => base.child(
            canvas(|_, _, _| {}, move |bounds, (), window, _| paint_cut(bounds, colors.shelf, window)).size_full(),
        ),
    }
}

/// A strip of paper that was not cut quite straight.
fn paint_cut(bounds: Bounds<Pixels>, color: Hsla, window: &mut gpui_kit::Window) {
    let y = |share: f32| bounds.top() + bounds.size.height * share;
    let outline = [
        point(bounds.left(), y(0.1)),
        point(bounds.right(), y(0.)),
        point(bounds.right(), y(0.68)),
        point(bounds.left(), y(1.)),
    ];
    paint_polygon(&outline, color, window);
}
