use gpui_kit::Hsla;
use gpui_kit::{
    App, IntoElement, ParentElement as _, Pixels, Rems, RenderOnce, SharedString, Styled as _, Window, div, img, px,
};

use crate::app::settings_model::SettingsModel;
use crate::ui::images;
use crate::ui::images::turned_text::{TurnedText, color_key};

/// One line of text turned as on the back of a book, down or up as the settings say. It takes `length`, starting at
/// the end where the text starts.
#[derive(IntoElement)]
pub struct Turned {
    pub text: SharedString,
    pub family: SharedString,
    pub weight: u16,
    pub size: Rems,
    pub color: Hsla,
    pub length: Pixels,
}

impl RenderOnce for Turned {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "small positive sizes"
    )]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let upwards = cx.global::<SettingsModel>().0.appearance.spines_read_up;
        let scale = window.scale_factor();
        let pixels = |points: Pixels| (f32::from(points) * scale).round() as u32;
        let text = TurnedText {
            text: self.text,
            family: self.family,
            weight: self.weight,
            font_size: pixels(self.size.to_pixels(window.rem_size())),
            length: pixels(self.length),
            color: color_key(self.color),
            upwards,
        };
        let picture = images::turned_text(text, window, cx);
        let frame = div().flex().flex_none().h(self.length).justify_center();
        let frame = if upwards { frame.items_end() } else { frame.items_start() };
        frame.children(picture.map(|picture| {
            let size = picture.size(0);
            let points = |pixels: i32| px(pixels as f32 / scale);
            img(picture).flex_none().w(points(size.width.0)).h(points(size.height.0))
        }))
    }
}
