//! The choice as big as the page allows.

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, px,
};

use super::page::ArtworkPage;
use super::{is_cut_out, proportion};
use crate::ui::theme::theme;
use crate::ui::{RAIL_WIDTH, images};

const MARGIN: f32 = 40.;
/// Title bar and counter.
const BARS: f32 = 112.;

impl ArtworkPage {
    pub(super) fn preview(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let picture = self.chosen_picture().filter(|_| self.shows_preview)?;
        let theme = theme(cx);
        let view = window.viewport_size();
        let room = (f32::from(view.width) - RAIL_WIDTH - 2. * MARGIN, f32::from(view.height) - BARS - 2. * MARGIN);
        let candidate = self.chosen_candidate();
        #[expect(clippy::cast_precision_loss, reason = "pixels of an image")]
        let shape = candidate
            .and_then(|candidate| Some(candidate.height? as f32 / candidate.width.filter(|width| *width > 0)? as f32))
            .unwrap_or_else(|| proportion(self.item, self.kind));
        let width = room.0.min(room.1 / shape);
        let picture = images::cover(picture, px(width), window, cx);
        let backdrop = if is_cut_out(self.kind) { theme.colors.sleeve } else { theme.colors.surface_sunken };
        Some(
            div()
                .id("preview")
                .debug_selector(|| "preview-image".into())
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.colors.scrim)
                .on_click(cx.listener(|page, _, _, cx| page.toggle_preview(cx)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(width * shape))
                        .rounded(theme.radius_case)
                        .overflow_hidden()
                        .bg(backdrop)
                        .shadow(theme.shadow_pop.clone())
                        .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain))),
                ),
        )
    }
}
