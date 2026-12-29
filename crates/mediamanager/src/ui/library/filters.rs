//! More filters than the gap labels: the popover, and the line that shows what is chosen.

use gpui_kit::base::{Button, Selectable as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::LibraryView;
use super::facts::{criterion_text, facet_text};
use crate::app::arrange::Filter;
use crate::app::criteria::{Criterion, Facet, FacetValues};
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::Shelf;
use crate::app::settings_model::SettingsModel;
use crate::app::title::fold;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon, input};

/// Values of a facet in the popover, most used first. shortcut: rarer tags are not offered; a search field in the
/// popover would reach them.
const MOST_VALUES: usize = 60;
/// Artists that are offered before one is searched.
const FIRST_ARTISTS: usize = 12;

impl LibraryView {
    pub(super) fn filter_button(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> Popover {
        let theme = theme(cx);
        let trigger = if wide {
            PushButton::new("filter", t("filter.title")).with_icon("list-filter").quiet()
        } else {
            PushButton::icon("filter", "list-filter", t("filter.title"))
        };
        let height = window.viewport_size().height * 0.6;
        let view = cx.entity();
        Popover::new("filter-popover")
            .anchor(Anchor::TopLeft)
            .open(self.filter_open)
            .on_open_change({
                let view = view.clone();
                move |open, window, cx| view.update(cx, |view, cx| view.open_filter(*open, window, cx))
            })
            .trigger(trigger.selected(!self.filter.criteria.is_empty()))
            .w(px(520.))
            .p_0()
            .rounded(theme.radius_panel)
            .border_color(theme.colors.line_strong)
            .shadow(theme.shadow_pop.clone())
            .content(move |_, _, cx| {
                let chosen = view.read(cx).filter.criteria.clone();
                let facets = view.read(cx).shelf(cx).map_or(&[][..], |shelf| &shelf.facets);
                let search = view.read(cx).artist_search.as_ref().map(|(search, _)| search);
                let wanted = &cx.global::<SettingsModel>().0.subtitles.languages;
                let groups = facets.iter().filter_map(|facet| {
                    if let (Facet::Artist, Some(search)) = (facet.0, search) {
                        return Some(artists(facet, search, &chosen, &view, cx));
                    }
                    let values = facet.1.iter().filter(|(criterion, _)| criterion.is_offered(wanted, &chosen));
                    let values: Vec<_> = values.take(MOST_VALUES).collect();
                    (!values.is_empty()).then(|| group(facet.0, &values, &chosen, &view, cx))
                });
                let groups: Vec<_> = groups.collect();
                div()
                    .id("filter-values")
                    .debug_selector(|| "filter-values".into())
                    .max_h(height)
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .p(px(16.))
                    .children(groups)
            })
    }

    pub(super) fn open_filter(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_open = open;
        if open && self.artist_search.is_none() && self.listing(cx).is_music() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("music.find_artist")));
            let subscription = cx.subscribe(&search, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            self.artist_search = Some((search, subscription));
        }
        if !open {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// The chosen filters, each with a way to remove it. `None` when all titles show.
    pub(super) fn chosen_filters(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.filter.text.is_empty() && self.filter.criteria.is_empty() {
            return None;
        }
        let theme = theme(cx);
        let text =
            (!self.filter.text.is_empty()).then(|| {
                PushButton::new("clear-text", format!("“{}”", self.filter.text)).with_icon("x").on_click(cx.listener(
                    |view, _, _, cx| view.set_filter(Filter { text: String::new(), ..view.filter.clone() }, cx),
                ))
            });
        let criteria: Vec<_> = self
            .filter
            .criteria
            .iter()
            .enumerate()
            .map(|(index, criterion)| {
                let criterion = criterion.clone();
                PushButton::new(("chosen", index), criterion_text(&criterion))
                    .with_icon("x")
                    .on_click(cx.listener(move |view, _, _, cx| view.toggle_criterion(&criterion, cx)))
            })
            .collect();
        let total = self.shelf(cx).map_or(0, Shelf::count).max(self.arranged.fitting().len());
        let count = tr("library.count", &[("a", &number(self.arranged.fitting().len())), ("b", &number(total))]);
        let clear = PushButton::new("clear-filters", t("filter.clear")).quiet().on_click(
            cx.listener(|view, _, _, cx| view.set_filter(Filter { gap: view.filter.gap, ..Filter::default() }, cx)),
        );
        Some(
            div()
                .debug_selector(|| "chosen-filters".into())
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .pb(px(8.))
                .px(px(20.))
                .children(text)
                .children(criteria)
                .child(clear)
                .child(div().flex_1())
                .child(div().text_color(theme.colors.text_muted).child(count)),
        )
    }

    fn toggle_criterion(&mut self, criterion: &Criterion, cx: &mut Context<Self>) {
        let mut filter = self.filter.clone();
        filter.toggle(criterion);
        self.set_filter(filter, cx);
    }
}

/// There can be hundreds: the ones with most albums, or those that the search finds. The chosen ones always show.
fn artists(
    (facet, values): &FacetValues,
    search: &Entity<InputState>,
    chosen: &[Criterion],
    view: &Entity<LibraryView>,
    cx: &App,
) -> gpui_kit::Div {
    let wanted = fold(search.read(cx).value().trim());
    let most = if wanted.is_empty() { FIRST_ARTISTS } else { MOST_VALUES };
    let is_wanted = |criterion: &Criterion| wanted.is_empty() || fold(&criterion_text(criterion)).contains(&wanted);
    let is_chosen = |criterion: &Criterion| chosen.contains(criterion);
    let (first, others): (Vec<_>, Vec<_>) = values.iter().partition(|(criterion, _)| is_chosen(criterion));
    let found = others.into_iter().filter(|(criterion, _)| is_wanted(criterion)).take(most);
    let values: Vec<_> = first.into_iter().chain(found).collect();
    let is_empty = values.is_empty();
    let theme = theme(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(facet_text(*facet)))
        .child(div().debug_selector(|| "find-artist".into()).max_w(px(280.)).child(input(search, cx)))
        .child(chips(&values, chosen, view, cx))
        .when(is_empty, |group| group.child(div().text_color(theme.colors.text_muted).child(t("music.no_such_artist"))))
}

fn group(
    facet: Facet,
    values: &[&(Criterion, usize)],
    chosen: &[Criterion],
    view: &Entity<LibraryView>,
    cx: &App,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(facet_text(facet)))
        .child(chips(values, chosen, view, cx))
}

fn chips(values: &[&(Criterion, usize)], chosen: &[Criterion], view: &Entity<LibraryView>, cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let values = values.iter().map(|(criterion, count)| {
        let selected = chosen.contains(criterion);
        let label = criterion_text(criterion);
        let view = view.clone();
        let criterion = criterion.clone();
        let ink = if selected { theme.colors.surface_raised } else { theme.colors.text };
        Button::new(SharedString::from(format!("{criterion:?}")))
            .debug_selector(|| format!("value-{criterion:?}"))
            .accessibility_label(format!("{label}, {}", number(*count)))
            .selected(selected)
            .h(px(32.))
            .px(px(10.))
            .gap(px(6.))
            .border_1()
            .border_color(theme.colors.line_strong)
            .rounded(theme.radius_control)
            .text_size(theme.text.body)
            .text_color(ink)
            .map(|button| {
                if selected {
                    button.bg(theme.colors.text).child(icon("check", px(14.)))
                } else {
                    button.hover(|style| style.bg(theme.colors.hover))
                }
            })
            .focus_visible(|style| style.border_2().border_color(theme.colors.focus))
            .child(label)
            .child(div().text_size(theme.text.small).opacity(0.75).child(number(*count)))
            .on_click(move |_, _, cx| view.update(cx, |view, cx| view.toggle_criterion(&criterion, cx)))
    });
    div().flex().flex_wrap().gap(px(6.)).children(values)
}
