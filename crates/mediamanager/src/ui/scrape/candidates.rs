//! The titles that the file could be, and why.

use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_domain::scraped::{MatchReason, SearchResult};

use super::answers::Answer;
use super::file::{NARROW, WIDE};
use super::flight::note;
use super::page::MatchPage;
use crate::app::backend::online::{self, Source};
use crate::app::i18n::{t, tr};
use crate::ui::RAIL_WIDTH;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::controls::{KeyHint, PushButton, icon, input, ring};
use crate::ui::widgets::counter_text;
use crate::ui::widgets::shelf::poster_or_name;

/// One for each key.
pub(super) const MOST: usize = 5;
const PADDING: f32 = 24.;
const GAP: f32 = 20.;
/// How far a card rises under the mouse.
const LIFT: f32 = 6.;

/// The widest the first cover gets when there is room.
const WIDEST: f32 = 260.;
/// With no more titles than this, a wide window has room for the plot beside them.
const BESIDE: usize = 3;

/// The likeliest title is bigger than the others. `height` is that of the window.
fn widths(count: usize, room: f32, height: f32, is_narrow: bool, is_short: bool) -> (f32, f32) {
    let (best, other) = match (is_short, is_narrow) {
        (true, _) => (128., 118.),
        (_, true) => (172., 128.),
        _ => (200., 156.),
    };
    let others = u8::try_from(count.saturating_sub(1)).map_or(0., f32::from);
    let scale = (room - others * GAP) / (best + others * other);
    if is_narrow || is_short {
        return (best * scale.min(1.), other * scale.min(1.));
    }
    // Above and below the covers: the bars, the texts, the shelf, and the plot unless it stands beside them.
    let texts = if count <= BESIDE { 530. } else { 610. };
    let tallest = ((height - texts) / 1.5).clamp(best, WIDEST);
    let scale = scale.min(tallest / best);
    (best * scale, other * scale)
}

impl MatchPage {
    /// The file on the left, the titles on the right.
    pub(super) fn desk(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let index = self.queue.current().unwrap_or_default();
        let view = window.viewport_size();
        let (is_narrow, is_short) = (view.width < px(1180.), view.height <= px(800.));
        let left = if is_narrow { NARROW } else { WIDE };
        let room = f32::from(view.width) - RAIL_WIDTH - left - 2. * PADDING;
        let widths = |count| widths(count, room, f32::from(view.height), is_narrow, is_short);
        let answer = match self.answer() {
            Some(Answer::Ready(results)) if results.is_empty() => {
                message(t("match.nothing_found"), t("match.nothing_found_text").into(), None, cx)
            }
            Some(Answer::Ready(_)) => self.cards(widths(self.results().len()), window, cx),
            Some(Answer::Failed(trouble)) => {
                let (title, text) = trouble.texts();
                let page = cx.weak_entity();
                let way_out = trouble.way_out(move |_, cx| {
                    let _ = page.update(cx, MatchPage::ask_again);
                });
                message(title, text, Some(way_out), cx)
            }
            Some(Answer::Waiting) | None => waiting(widths(3), cx),
        };
        let shown = self.hovered.unwrap_or(self.chosen);
        let plot = self.results().get(shown).filter(|_| !is_short).and_then(|result| result.overview.clone());
        let is_beside = !is_narrow && self.results().len() <= BESIDE;
        let plot = plot.map(|plot| {
            div()
                .debug_selector(|| "plot".into())
                .flex()
                .items_start()
                .gap(px(8.))
                .line_height(relative(1.55))
                .map(|line| if is_beside { line.flex_1().mt(px(18.)) } else { line.flex_none().mt(px(16.)) })
                .min_w_0()
                .max_w(px(640.))
                .child(div().pt(px(1.)).child(KeyHint((shown + 1).to_string().into())))
                .child(div().min_w_0().line_clamp(if is_beside { 14 } else { 4 }).child(plot))
        });
        let theme = theme(cx);
        div().flex().flex_1().min_h_0().child(self.file(index, is_narrow, is_short, window, cx)).child(
            div()
                .id("candidates")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .px(px(PADDING))
                .pt(px(if is_short { 12. } else { 20. }))
                .pb(px(14.))
                .child(
                    div()
                        .flex_none()
                        .font_family(theme.font_title.clone())
                        .font_weight(theme.title_weight)
                        .text_size(theme.text.h2 * theme.title_scale)
                        .line_height(relative(1.15))
                        .child(theme.title_case(t("match.title"))),
                )
                .map(|column| match plot {
                    Some(plot) if is_beside => {
                        column.child(div().flex().flex_none().items_start().gap(px(28.)).child(answer).child(plot))
                    }
                    plot => column.child(answer).children(plot),
                })
                .child(div().flex_1().min_h(px(14.)))
                .child(self.search_row(index, cx)),
        )
    }

    fn search_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_own_search = self.found.get(&index).is_some_and(|found| found.is_own_search);
        let button = PushButton::new("search", t("match.search")).with_icon("search").key("/").large();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(div().w(px(370.)).min_w(px(200.)).flex_shrink(1.).child(input(&self.search, cx).large().h(px(40.))))
            .child(button.on_click(cx.listener(|page, _, window, cx| page.search(window, cx))))
            .children(is_own_search.then(|| {
                PushButton::new("suggestions", t("match.suggestions")).quiet().key("esc").on_click(cx.listener(
                    |page, _, window, cx| {
                        page.back(cx);
                        page.focus_page(window, cx);
                    },
                ))
            }))
    }

    fn cards(&self, (best, other): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let index = self.queue.current().unwrap_or_default();
        let year = self.queue.entry(index).title.year();
        let ready_ahead =
            self.queue.upcoming().into_iter().take(1).filter_map(|next| match &self.found.get(&next)?.answer {
                Answer::Ready(results) => Some(results),
                _ => None,
            });
        // The loader takes the latest request first: what comes later is asked for first.
        for (place, result) in ready_ahead.flatten().take(MOST).enumerate() {
            let width = if place == 0 { best } else { other };
            if let Some(url) = &result.poster_url {
                crate::ui::images::cover(online::picture(Source::Url(url.clone())), px(width), window, cx);
            }
        }
        let results = self.results().to_vec();
        let cards: Vec<_> = results
            .iter()
            .enumerate()
            .map(|(place, result)| self.card(place, result, year, if place == 0 { best } else { other }, window, cx))
            .collect();
        div().flex().flex_none().items_start().gap(px(GAP)).mt(px(18.)).children(cards).into_any_element()
    }

    fn card(
        &self,
        place: usize,
        result: &SearchResult,
        year: Option<u16>,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let is_chosen = place == self.chosen;
        let number = SharedString::from((place + 1).to_string());
        let id = ElementId::from(("candidate", place));
        let is_up = self.hovered == Some(place);
        let lift = if is_up { px(LIFT) } else { px(0.) };
        let lift = transition(ElementId::from((id.clone(), "lift")), lift, Theme::pull(), window, cx);
        let poster = result.poster_url.as_ref().map(|url| online::picture(Source::Url(url.clone())));
        let front = poster_or_name(poster, &result.title, result.year, px(width), window, cx);
        let shadow = match (is_chosen, is_up) {
            (true, _) => vec![ring(theme.colors.accent, 4.)],
            (_, true) => theme.shadow_pull.clone(),
            _ => theme.shadow_case.clone(),
        };
        let original = result.original_title.clone().filter(|original| *original != result.title);
        let key = div()
            .flex_none()
            .rounded(px(4.))
            .child(KeyHint(number))
            .when(is_chosen, |key| key.bg(theme.colors.accent).text_color(theme.colors.on_accent));
        let year_text = result.year.map_or_default(|year| year.to_string());
        let name = format!("<b>{}</b> {year_text}", result.title);
        let heading = div()
            .flex()
            .w_full()
            .items_start()
            .gap(px(8.))
            .mt(px(12.))
            .text_size(theme.text.lead)
            .line_height(relative(1.25))
            .child(key)
            .child(div().flex_1().min_w_0().line_clamp(3).child(counter_text(&name)));
        let label = tr("match.take_title", &[("n", &(place + 1)), ("name", &result.title)]);
        let spot = &self.places.candidates[place];
        Button::new(id)
            .debug_selector(move || format!("candidate-{}", place + 1))
            .focusable(false)
            .selected(is_chosen)
            .accessibility_label(label)
            .flex_col()
            .flex_none()
            .items_start()
            .w(px(width))
            .on_hover(cx.listener(move |page, inside: &bool, _, cx| {
                if *inside {
                    page.hovered = Some(place);
                } else if page.hovered == Some(place) {
                    page.hovered = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |page, _, window, cx| page.take(place, window, cx)))
            .child(div().relative().top(-lift).rounded(theme.radius_case).shadow(shadow).child(front).child(note(spot)))
            .child(heading)
            .children(original.map(|original| {
                div()
                    .w_full()
                    .mt(px(3.))
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(original)
            }))
            .children(reasons(result, year).into_iter().map(|(fits, text)| {
                let color = if fits { theme.colors.ok } else { theme.colors.text_muted };
                div()
                    .flex()
                    .w_full()
                    .items_start()
                    .gap(px(6.))
                    .mt(px(3.))
                    .text_size(theme.text.small)
                    .line_height(relative(1.35))
                    .text_color(color)
                    .child(div().flex_none().pt(px(1.)).child(icon(if fits { "check" } else { "x" }, px(14.))))
                    .child(div().min_w_0().child(text))
            }))
    }
}

/// Whether it speaks for the title, and what it is.
fn reasons(result: &SearchResult, year: Option<u16>) -> Vec<(bool, SharedString)> {
    if result.reasons.is_empty() {
        return vec![(true, t("match.by_link").into())];
    }
    let apart = || {
        let years = i32::from(result.year?) - i32::from(year?);
        let key = match years {
            1 => "match.year_later",
            -1 => "match.year_earlier",
            2.. => "match.years_later",
            _ => "match.years_earlier",
        };
        Some(tr(key, &[("n", &years.abs())]).into())
    };
    let of = |reason: &MatchReason| match reason {
        MatchReason::SameTitle => (true, t("match.title_fits").into()),
        MatchReason::SameAlternativeTitle => (true, t("match.other_title_fits").into()),
        MatchReason::SimilarTitle => (false, t("match.title_similar").into()),
        MatchReason::TitleDiffers => (false, t("match.title_differs").into()),
        MatchReason::YearFits => (true, t("match.year_fits").into()),
        MatchReason::YearClose | MatchReason::YearDiffers => {
            (false, apart().unwrap_or_else(|| t("match.year_differs").into()))
        }
        MatchReason::RuntimeFits => (true, t("match.runtime_fits").into()),
        MatchReason::RuntimeDiffers => (false, t("match.runtime_differs").into()),
    };
    result.reasons.iter().map(of).collect()
}

fn message(title: &str, text: SharedString, button: Option<AnyElement>, cx: &mut Context<MatchPage>) -> AnyElement {
    let theme = theme(cx);
    div()
        .debug_selector(|| "match-message".into())
        .flex()
        .flex_col()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .mt(px(24.))
        .max_w(px(520.))
        .child(div().text_size(theme.text.h3).font_weight(FontWeight::BOLD).child(title.to_owned()))
        .child(div().text_color(theme.colors.text_muted).line_height(relative(1.55)).child(text))
        .children(button)
        .into_any_element()
}

/// Room for the titles that are being looked for.
fn waiting((best, other): (f32, f32), cx: &mut Context<MatchPage>) -> AnyElement {
    let theme = theme(cx);
    let case = |width: f32| {
        let color = theme.colors.surface_raised;
        div().flex_none().w(px(width)).h(px(width * 1.5)).rounded(theme.radius_case).bg(color)
    };
    div()
        .debug_selector(|| "match-waiting".into())
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(12.))
        .mt(px(18.))
        .child(div().flex().items_start().gap(px(GAP)).child(case(best)).child(case(other)).child(case(other)))
        .child(div().text_color(theme.colors.text_muted).child(t("match.waiting")))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use mm_domain::metadata::{ExternalId, Provider};

    use super::*;

    #[test]
    fn five_cards_fit_into_the_smallest_window() {
        for (room, height, is_narrow, is_short) in
            [(1024., 1200., false, false), (634., 700., true, true), (634., 920., true, false)]
        {
            let (best, other) = widths(5, room, height, is_narrow, is_short);
            assert!(best + 4. * (other + GAP) <= room + 0.01, "{best} {other}");
            assert!(other >= 100., "still a poster: {other}");
        }
        assert_eq!(widths(1, 634., 700., true, false), (172., 128.));
    }

    #[test]
    fn a_few_cards_grow_in_a_wide_window() {
        let (best, other) = widths(2, 1024., 920., false, false);
        assert!(best > 250. && best <= WIDEST && other > 195., "{best} {other}");
        assert!(widths(4, 1024., 820., false, false).0 <= 200., "a low window has no room for them");
    }

    #[test]
    fn a_difference_of_years_says_how_many() {
        let result = |year, reasons| SearchResult {
            id: ExternalId { provider: Provider::Tmdb, value: "1".into() },
            title: "Heat".into(),
            original_title: None,
            year,
            overview: None,
            poster_url: None,
            score: 1.,
            reasons,
        };
        let differs = vec![MatchReason::YearDiffers];
        let of = |year, own, reasons| reasons_text(&result(year, reasons), own);
        assert_eq!(of(Some(1954), Some(1975), differs.clone()), "21 years earlier");
        assert_eq!(of(Some(1976), Some(1975), vec![MatchReason::YearClose]), "1 year later");
        assert_eq!(of(None, Some(1975), differs), "Year differs");
        assert_eq!(of(None, None, Vec::new()), "Found by its link");
    }

    fn reasons_text(result: &SearchResult, year: Option<u16>) -> String {
        reasons(result, year)[0].1.to_string()
    }
}
