use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px, relative,
};

use crate::ui::theme::theme;

/// A page or list with nothing in it: what is the case, and what to do about it. `holes` draws an empty shelf.
pub fn empty(title: &str, text: &str, holes: bool, buttons: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let hole = || div().w(px(44.)).h(px(66.)).border_2().border_dashed().border_color(theme.colors.gap);
    div().debug_selector(|| "empty".into()).flex().flex_1().size_full().items_center().justify_center().child(
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(14.))
            .max_w(px(460.))
            .p(px(30.))
            .when(holes, |column| column.child(div().flex().gap(px(6.)).children((0..5).map(|_| hole()))))
            .child(
                div()
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(theme.text.h2 * theme.title_scale)
                    .line_height(relative(1.1))
                    .child(theme.title_case(title)),
            )
            .child(div().text_color(theme.colors.text_muted).child(text.to_owned()))
            .child(div().flex().gap(px(8.)).children(buttons)),
    )
}
