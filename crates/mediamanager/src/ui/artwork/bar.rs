//! The bar below the images, and whether the chosen one is there already.

use gpui_kit::{App, Context, IntoElement};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::rows::ImageRef;

use super::page::ArtworkPage;
use super::{is_music, offered_as};
use crate::app::backend::online::{self, Source};
use crate::app::i18n::{number, t, tr};
use crate::ui::images;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;

impl ArtworkPage {
    /// Whether the title has this candidate already. Known once both pictures are loaded.
    pub(super) fn is_in_use(&self, candidate: &ArtworkCandidate, cx: &App) -> bool {
        self.current().into_iter().any(|current| images::are_alike(current, small_picture(candidate), cx))
    }

    pub(super) fn keeps_current(&self, cx: &App) -> bool {
        self.chosen_candidate().is_some_and(|candidate| self.is_in_use(candidate, cx))
    }

    pub(super) fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.candidates().iter().filter(|candidate| candidate.kind == offered_as(self.kind)).count();
        let text = if count > 0 { tr("artwork.count", &[("n", &number(count))]) } else { String::new() };
        let keeps_current = self.keeps_current(cx);
        let (is_current, use_it) = match self.kind {
            ArtworkKind::Poster if !is_music(self.item) => ("artwork.is_poster", "artwork.use_poster"),
            ArtworkKind::Extrafanart => ("artwork.is_there", "artwork.add"),
            _ => ("artwork.is_image", "artwork.use"),
        };
        let text = if keeps_current { t(is_current).to_owned() } else { text };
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
                PushButton::new("primary", t(use_it))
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
