//! The outline of labels and primary buttons: rounded, stepped corners, or cut out of paper.

use gpui_kit::{
    App, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled as _, Window, canvas, fill, point, px,
};

use crate::ui::theme::{LabelShape, theme};

/// Corners of a paper cut in fractions of width and height.
const CUT: [(f32, f32); 10] = [
    (0., 0.07),
    (0.34, 0.),
    (0.71, 0.05),
    (1., 0.),
    (0.985, 0.52),
    (1., 0.96),
    (0.58, 1.),
    (0.22, 0.95),
    (0.01, 1.),
    (0.015, 0.44),
];
const STEP: f32 = 5.;

/// Fills its parent, which must be `relative`, with the label shape of the theme. `hover` while the mouse is over it;
/// the parent needs a hover style of its own so that it is painted again.
pub fn shape_background(color: Hsla, hover: Hsla, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let (shape, radius) = (theme.label_shape, theme.radius_control);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let color = if bounds.contains(&window.mouse_position()) { hover } else { color };
            match shape {
                LabelShape::Rounded => window.paint_quad(fill(bounds, color).corner_radii(radius)),
                LabelShape::Stepped => paint_polygon(&stepped(bounds), color, window),
                LabelShape::Cut => paint_polygon(&cut(bounds), color, window),
            }
        },
    )
    .absolute()
    .inset_0()
}

pub fn paint_polygon(points: &[Point<Pixels>], color: Hsla, window: &mut Window) {
    let mut path = PathBuilder::fill();
    path.add_polygon(points, true);
    // An outline of a few points always builds; painting nothing is the worst case.
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn cut(bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
    CUT.iter().map(|(x, y)| bounds.origin + point(bounds.size.width * *x, bounds.size.height * *y)).collect()
}

fn stepped(bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
    let (step, right, bottom) = (px(STEP), bounds.size.width, bounds.size.height);
    [
        (step, px(0.)),
        (right - step, px(0.)),
        (right - step, step),
        (right, step),
        (right, bottom - step),
        (right - step, bottom - step),
        (right - step, bottom),
        (step, bottom),
        (step, bottom - step),
        (px(0.), bottom - step),
        (px(0.), step),
        (step, step),
    ]
    .into_iter()
    .map(|(x, y)| bounds.origin + point(x, y))
    .collect()
}
