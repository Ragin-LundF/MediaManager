//! How the choice looks on the shelf, and the image that is there now.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::rows::ImageRef;

use super::grid::size_text;
use super::page::ArtworkPage;
use super::{is_cut_out, proportion};
use crate::app::backend::online::Source;
use crate::app::edit_values::provider_name;
use crate::app::i18n::{language, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::media::{Fact, facts};
use crate::ui::widgets::shelf::{board, poster_or_sleeve};

const PADDING: f32 = 20.;

pub(super) fn width(window: &Window) -> f32 {
    if window.viewport_size().width < px(1180.) { 280. } else { 340. }
}

impl ArtworkPage {
    pub(super) fn aside(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let heading = |text| div().flex_none().font_weight(FontWeight::BOLD).text_size(theme.text.lead).child(t(text));
        let chosen = self.chosen_picture();
        let current = self.current();
        div()
            .id("aside")
            .debug_selector(|| "aside".into())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(16.))
            .w(px(width(window)))
            .h_full()
            .overflow_y_scroll()
            .p(px(PADDING))
            .border_l_1()
            .border_color(theme.colors.line)
            .bg(theme.colors.surface)
            .when_some(chosen, |aside, chosen| {
                aside
                    .child(heading(if self.kind == ArtworkKind::Poster {
                        "artwork.on_shelf"
                    } else {
                        "artwork.choice"
                    }))
                    .child(self.stand(chosen, window, cx))
                    .child(div().flex_none().child(facts("choice", 70., self.about(), cx)))
            })
            .when(!current.is_empty(), |aside| {
                let text = if current.len() > 1 { "artwork.remove_all" } else { "artwork.remove" };
                let remove = PushButton::new("remove", t(text))
                    .with_icon("trash")
                    .hint(self.obstacle(cx))
                    .on_click(cx.listener(|page, _, window, cx| page.ask_to_remove(window, cx)));
                let small = if proportion(self.item, self.kind) >= 1. { px(72.) } else { px(108.) };
                aside.child(heading("artwork.now")).child(
                    div()
                        .debug_selector(|| "current-image".into())
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .items_end()
                        .gap(px(12.))
                        .children(current.into_iter().enumerate().map(|(index, current)| {
                            self.front(current, small, window, cx).debug_selector(move || format!("current-{index}"))
                        }))
                        .child(remove),
                )
            })
    }

    fn front(&self, picture: ImageRef, width: Pixels, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let fit = if is_cut_out(self.kind) { ObjectFit::Contain } else { ObjectFit::Cover };
        div()
            .flex_none()
            .w(width)
            .h(width * proportion(self.item, self.kind))
            .rounded(theme.radius_case)
            .overflow_hidden()
            .bg(theme.colors.sleeve)
            .shadow(theme.shadow_case.clone())
            .children(
                images::cover(picture, width, window, cx)
                    .map(|picture| img(picture).size_full().rounded(theme.radius_case).object_fit(fit)),
            )
    }

    /// A poster between two others of the library, anything else alone.
    fn stand(&self, chosen: ImageRef, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let room = width(window);
        if self.kind != ArtworkKind::Poster {
            let width = px(room - 2. * PADDING - 1.);
            return div().flex_none().child(self.front(chosen, width, window, cx)).into_any_element();
        }
        let library = self.owner.as_ref().map(|owner| owner.library);
        let titles = library.and_then(|library| Some(&LibraryData::global(cx).shelf(library)?.titles));
        let others = titles.map(|titles| {
            let others = titles.iter().filter(|title| title.poster().is_some() && title.item() != self.item);
            others.take(2).cloned().collect::<Vec<_>>()
        });
        let color = theme(cx).colors.sleeve;
        let mut standing: Vec<AnyElement> = others
            .unwrap_or_default()
            .iter()
            .map(|title| poster_or_sleeve(title, color, px(room * 0.39), window, cx).into_any_element())
            .collect();
        standing.insert(standing.len().min(1), self.front(chosen, px(room * 0.49), window, cx).into_any_element());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .mx(px(-PADDING))
            .child(
                div().flex().items_end().justify_center().gap(px(8.)).overflow_hidden().pt(px(8.)).children(standing),
            )
            .child(board(cx))
            .into_any_element()
    }

    fn about(&self) -> Vec<Fact> {
        let (source, size, code) = match (&self.own, self.chosen_candidate()) {
            (Some(Source::Url(url)), _) => (url.clone(), None, None),
            (Some(Source::File(path)), _) => (path.display().to_string(), None, None),
            (None, Some(candidate)) if candidate.is_embedded() => {
                let source = tr("artwork.in_tracks", &[("n", &candidate.votes)]);
                (source, size_text(candidate), None)
            }
            (None, Some(candidate)) => (
                provider_name(&candidate.provider).to_owned(),
                size_text(candidate),
                Some(candidate.language.as_deref().map_or_else(|| t("artwork.no_text").to_owned(), language)),
            ),
            (None, None) => return Vec::new(),
        };
        // Lets long paths and links break.
        let source = source.replace('/', "/\u{200b}");
        let all = [("artwork.source", Some(source)), ("artwork.size", size), ("artwork.language", code)];
        all.into_iter().filter_map(|(name, text)| Some(Fact::new(t(name), text?))).collect()
    }
}
