//! What comes up over an episode: its image, number, title and date.

use gpui_kit::{
    App, Div, FontWeight, InteractiveElement as _, ObjectFit, ParentElement as _, Styled as _, StyledImage as _,
    Window, div, img, px, relative,
};
use mm_domain::rows::EpisodeRow;

use super::super::code;
use crate::app::edit_values::date_text;
use crate::app::i18n::t;
use crate::ui::images;
use crate::ui::theme::theme;

const WIDTH: f32 = 216.;

/// `episodes` are all in one file. `note` says what is special about them.
pub fn card(episodes: &[EpisodeRow], note: Option<&'static str>, window: &Window, cx: &mut App) -> Div {
    let theme = theme(cx);
    let still = episodes.iter().find_map(|row| row.thumb).map(|image| {
        let picture = images::cover(image, px(WIDTH), window, cx);
        div()
            .w_full()
            .h(px(WIDTH * 9. / 16.))
            .bg(theme.colors.sleeve)
            .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover)))
    });
    let muted = theme.colors.text_muted;
    let texts = episodes.iter().map(|row| {
        let title = if row.title.is_empty() { t("tv.no_title").to_owned() } else { row.title.clone() };
        let mut facts = vec![code(row.number)];
        facts.extend(row.first_aired.map(date_text));
        div()
            .flex()
            .flex_col()
            .child(div().text_size(theme.text.small).text_color(muted).child(facts.join(" · ")))
            .child(div().font_weight(FontWeight::BOLD).line_height(relative(1.3)).line_clamp(3).child(title))
    });
    let texts: Vec<_> = texts.collect();
    div()
        .debug_selector(|| "episode-card".into())
        .w(px(WIDTH))
        .rounded(theme.radius_case)
        .overflow_hidden()
        .border_1()
        .border_color(theme.colors.line_strong)
        .bg(theme.colors.surface_raised)
        .text_color(theme.colors.text)
        .font_weight(FontWeight::NORMAL)
        .text_size(theme.text.body)
        .children(still)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(12.))
                .py(px(10.))
                .children(texts)
                .children(note.map(|note| div().text_size(theme.text.small).text_color(muted).child(note))),
        )
}
