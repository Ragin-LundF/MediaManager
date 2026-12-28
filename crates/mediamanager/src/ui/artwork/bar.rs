//! The bar below the images, and whether the chosen one is there already.

use gpui_kit::{App, Context, IntoElement};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::rows::ImageRef;

use super::page::ArtworkPage;
use crate::app::backend::online::{self, Source};
use crate::app::i18n::{number, t, tr};
use crate::ui::images;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;
use crate::ui::widgets::media::image_of;

impl ArtworkPage {
    /// Whether the title has this candidate already. Known once both pictures are loaded.
    pub(super) fn is_in_use(&self, candidate: &ArtworkCandidate, cx: &App) -> bool {
        let current = self.owner.as_ref().and_then(|owner| image_of(&owner.files, self.kind));
        current.is_some_and(|current| images::are_alike(current, small_picture(candidate), cx))
    }

    pub(super) fn keeps_current(&self, cx: &App) -> bool {
        self.chosen_candidate().is_some_and(|candidate| self.is_in_use(candidate, cx))
    }

    pub(super) fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.candidates().iter().filter(|candidate| candidate.kind == self.kind).count();
        let text = if count > 0 { tr("artwork.count", &[("n", &number(count))]) } else { String::new() };
        let is_poster = self.kind == ArtworkKind::Poster;
        let keeps_current = self.keeps_current(cx);
        let text = match (keeps_current, is_poster) {
            (true, true) => t("artwork.is_poster").to_owned(),
            (true, false) => t("artwork.is_image").to_owned(),
            _ => text,
        };
        let hint = if self.is_saving { Some(t("artwork.saving")) } else { self.obstacle(cx) };
        let mut buttons = Vec::new();
        if self.own.is_some() || self.chosen_candidate().is_some() {
            buttons.push(
                PushButton::new("preview", t("artwork.preview"))
                    .key(t("artwork.space"))
                    .on_click(cx.listener(|page, _, _, cx| page.toggle_preview(cx)))
                    .into_any_element(),
            );
        }
        if !buttons.is_empty() && !keeps_current {
            buttons.push(
                PushButton::new("primary", t(if is_poster { "artwork.use_poster" } else { "artwork.use" }))
                    .primary()
                    .large()
                    .key("⏎")
                    .hint(hint)
                    .on_click(cx.listener(|page, _, window, cx| page.save(window, cx)))
                    .into_any_element(),
            );
        }
        counter(&text, buttons, cx)
    }
}

/// As the grid shows it.
pub(super) fn small_picture(candidate: &ArtworkCandidate) -> ImageRef {
    online::picture(Source::Url(candidate.preview_url.clone().unwrap_or_else(|| candidate.url.clone())))
}
