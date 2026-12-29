//! One file of the preview: its changes, or why it stays.

use std::path::Path;

use gpui_kit::accesskit::Toggled;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_app::{Refusal, TagField, TagPreview, TagWrite, WhyNot};

use crate::app::backend::code_text;
use crate::app::i18n::{t, tr};
use crate::ui::cleanup::tick;
use crate::ui::theme::theme;

const PADDING: f32 = 20.;

pub fn file_row(
    index: usize,
    file: &TagWrite,
    folder: &Path,
    is_picked: bool,
    is_current: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = theme(cx);
    let name = inside(&file.path, folder);
    let none = || t("tags.none").to_owned();
    let changes = file.preview.changes.iter();
    let spoken = changes.clone().map(|change| {
        let old = change.old.clone().unwrap_or_else(none);
        tr("tags.change", &[("field", &field_name(change.field)), ("old", &old), ("new", &change.new)])
    });
    let spoken = [name.clone()].into_iter().chain(spoken).chain(notes(&file.preview)).collect::<Vec<_>>().join(". ");
    let changes = changes.map(|change| {
        div()
            .flex()
            .gap(px(12.))
            .child(div().flex_none().w(px(110.)).text_color(theme.colors.text_muted).child(field_name(change.field)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(theme.colors.text_muted)
                    .child(change.old.clone().unwrap_or_else(none)),
            )
            .child(div().flex_none().text_color(theme.colors.text_muted).child("→"))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(change.new.clone()))
    });
    let notes = notes(&file.preview).into_iter().map(|note| div().text_color(theme.colors.warn).child(note));
    let hover = theme.colors.hover;
    div()
        .id(("tag-file", index))
        .debug_selector(move || format!("tag-file-{index}"))
        .role(Role::CheckBox)
        .aria_toggled(if is_picked { Toggled::True } else { Toggled::False })
        .aria_label(spoken)
        .flex()
        .w_full()
        .gap(px(12.))
        .px(px(PADDING))
        .py(px(12.))
        .border_b_1()
        .border_color(theme.colors.line)
        .line_height(relative(1.45))
        .hover(move |style| style.bg(hover))
        .when(is_current, |row| row.border_2().px(px(PADDING - 2.)).py(px(10.)).border_color(theme.colors.focus))
        .on_click(on_click)
        .child(div().pt(px(1.)).child(tick(Some(is_picked), cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .children(changes)
                .children(notes),
        )
        .into_any_element()
}

/// A file that stays as it is, with the reason.
pub fn refused_row(index: usize, path: &Path, why: WhyNot, folder: &Path, cx: &App) -> AnyElement {
    let theme = theme(cx);
    div()
        .debug_selector(move || format!("tag-refused-{index}"))
        .w_full()
        // In line with the names above, which have a box before them.
        .pl(px(PADDING + 30.))
        .pr(px(PADDING))
        .py(px(10.))
        .border_b_1()
        .border_color(theme.colors.line)
        .line_height(relative(1.45))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(inside(path, folder)))
        .child(div().text_color(theme.colors.text_muted).child(why_text(why)))
        .into_any_element()
}

/// The path below the folder of the album.
fn inside(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder).unwrap_or(path).display().to_string()
}

fn notes(preview: &TagPreview) -> Vec<String> {
    let note = |key, fields: &[TagField]| {
        let names: Vec<_> = fields.iter().map(|field| field_name(*field)).collect();
        (!names.is_empty()).then(|| tr(key, &[("fields", &names.join(", "))]))
    };
    [
        note("tags.left_out", &preview.left_out),
        note("tags.ape", &preview.other_in_ape),
        note("tags.cut", &preview.cut_in_id3v1),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn field_name(field: TagField) -> &'static str {
    match field {
        TagField::Title => t("tags.field_title"),
        TagField::Artist => t("tags.field_artist"),
        TagField::AlbumArtist => t("tags.field_album_artist"),
        TagField::Album => t("tags.field_album"),
        TagField::Track => t("tags.field_track"),
        TagField::Disc => t("tags.field_disc"),
        TagField::Year => t("tags.field_year"),
        TagField::Genre => t("tags.field_genre"),
    }
}

fn why_text(why: WhyNot) -> String {
    let refusal = match why {
        WhyNot::NoMp3 => return t("tags.no_mp3").to_owned(),
        WhyNot::File(code) => return code_text(code).to_owned(),
        WhyNot::Refused(refusal) => refusal,
    };
    let of_field = |key, field| tr(key, &[("field", &field_name(field))]);
    match refusal {
        Refusal::Link => t("tags.why_link").to_owned(),
        Refusal::SeveralNames => t("tags.why_names").to_owned(),
        Refusal::ReadOnly => t("tags.why_read_only").to_owned(),
        Refusal::TooLarge => t("tags.why_too_large").to_owned(),
        Refusal::NoSound | Refusal::Unreadable => t("tags.why_no_sound").to_owned(),
        Refusal::NothingToChange | Refusal::NotConfirmed => t("tags.why_unconfirmed").to_owned(),
        Refusal::InvalidValue(field) => of_field("tags.why_value", field),
        Refusal::Repeated(field) | Refusal::Packed(field) | Refusal::UnreadableText(field) => {
            of_field("tags.why_field", field)
        }
        Refusal::DayWithoutYear => of_field("tags.why_field", TagField::Year),
        Refusal::Version
        | Refusal::Unsynchronised
        | Refusal::ExtendedHeader
        | Refusal::Footer
        | Refusal::UnknownFlags
        | Refusal::SeveralTags
        | Refusal::BrokenFrames
        | Refusal::Positions
        | Refusal::Compressed => t("tags.why_unusual").to_owned(),
    }
}
