//! The images of an item as small pictures, and the room for missing ones.

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Styled as _, StyledImage as _, Window,
    div, img, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::rows::ImageRef;

use crate::app::actions::Go;
use crate::app::i18n::t;
use crate::app::route::Route;
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::focus_ring;
use crate::ui::widgets::shelf::hole;

/// Kind, text key of its name, width and height.
pub type Slot = (ArtworkKind, &'static str, f32, f32);

/// A click opens the picker for that kind.
pub fn artwork_slots(
    item: ItemRef,
    files: &[MediaFile],
    slots: &[Slot],
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let slots: Vec<_> = slots
        .iter()
        .map(|(kind, name, width, height)| {
            let (kind, name, width, height) = (*kind, *name, px(*width), px(*height));
            let image = image_of(files, kind);
            let content = match image {
                None => hole(width, height, "plus", "", cx),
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
                .gap(px(5.))
                .rounded(theme.radius_case)
                .text_size(theme.text.small)
                .focus_visible(|style| style.shadow(focus_ring(&theme)))
                .when(image.is_some(), |slot| slot.hover(|style| style.opacity(0.88)))
                .child(content)
                .child(t(name))
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(Route::Artwork(item, kind))), cx))
        })
        .collect();
    div().flex().flex_none().flex_wrap().gap(px(12.)).children(slots)
}

pub fn image_of(files: &[MediaFile], kind: ArtworkKind) -> Option<ImageRef> {
    let file = files.iter().find(|file| file.role == FileRole::Artwork(kind) && !file.missing)?;
    Some(ImageRef { file_id: file.id, modified: file.modified })
}
