//! The images of the movie on the back of its case, and the room for missing ones.

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Styled as _, StyledImage as _,
    Window, div, img, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::rows::ImageRef;

use super::page::{MoviePage, go};
use crate::app::i18n::t;
use crate::app::route::Route;
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::focus_ring;
use crate::ui::widgets::shelf::hole;

/// Kind, text key and width at a height of [`HEIGHT`].
const SLOTS: [(ArtworkKind, &str, f32); 4] = [
    (ArtworkKind::Poster, "movie.poster", 61.),
    (ArtworkKind::Fanart, "movie.backdrop", 163.),
    (ArtworkKind::Clearlogo, "movie.logo", 118.),
    (ArtworkKind::Disc, "movie.disc", 92.),
];
const HEIGHT: f32 = 84.;

impl MoviePage {
    pub(super) fn artwork(
        &self,
        files: &[MediaFile],
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let scale = if is_wide { 1. } else { 0.78 };
        let height = px(HEIGHT * scale);
        let item = self.item();
        let slots: Vec<_> = SLOTS
            .into_iter()
            .map(|(kind, name, width)| {
                let width = px((width * scale).round());
                let image = image_of(files, kind);
                let content = match image {
                    None => hole(width, height, "plus", if is_wide { t("movie.choose") } else { "" }, cx),
                    Some(image) => {
                        let fit = if kind == ArtworkKind::Clearlogo { ObjectFit::Contain } else { ObjectFit::Cover };
                        div()
                            .w(width)
                            .h(height)
                            .rounded(theme.radius_case)
                            .overflow_hidden()
                            .bg(theme.colors.sleeve)
                            .shadow(theme.shadow_case.clone())
                            .children(
                                images::cover(image, width, window, cx)
                                    .map(|picture| img(picture).size_full().rounded(theme.radius_case).object_fit(fit)),
                            )
                    }
                };
                let state = if image.is_some() { "" } else { t("media.nfo_missing") };
                Button::new(name)
                    .debug_selector(|| format!("artwork-{name}"))
                    .accessibility_label(format!("{} {state}", t(name)))
                    .flex_col()
                    .items_start()
                    .gap(px(6.))
                    .rounded(theme.radius_case)
                    .text_size(theme.text.small)
                    .focus_visible(|style| style.shadow(focus_ring(&theme)))
                    .when(image.is_some(), |slot| slot.hover(|style| style.opacity(0.88)))
                    .child(content)
                    .child(t(name))
                    .on_click(move |_, window, cx| go(Route::Artwork(item, kind), window, cx))
            })
            .collect();
        div().flex().flex_none().gap(px(12.)).children(slots)
    }
}

fn image_of(files: &[MediaFile], kind: ArtworkKind) -> Option<ImageRef> {
    let file = files.iter().find(|file| file.role == FileRole::Artwork(kind) && !file.missing)?;
    Some(ImageRef { file_id: file.id, modified: file.modified })
}
