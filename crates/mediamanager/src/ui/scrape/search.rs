//! The user's own search: a field for the title or a link, for albums one for the artist, and one for the year.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Div, Entity, IntoElement, ParentElement as _, Styled as _, Subscription, Window, div, px,
};
use mm_app::SearchQuery;

use super::page::MatchPage;
use crate::app::i18n::t;
use crate::app::title::Title;
use crate::ui::widgets::controls::{PushButton, input};

/// Each field counts as it is shown: an empty one is not searched for.
pub(super) struct SearchFields {
    title: Entity<InputState>,
    artist: Entity<InputState>,
    year: Entity<InputState>,
}

impl SearchFields {
    pub(super) fn new(window: &mut Window, cx: &mut Context<MatchPage>) -> (Self, [Subscription; 3]) {
        let mut field = |label| cx.new(|cx| InputState::new(window, cx).placeholder(t(label)));
        let fields =
            Self { title: field("match.search_for"), artist: field("music.artist"), year: field("match.year") };
        let subscriptions = [&fields.title, &fields.artist, &fields.year].map(|field| {
            cx.subscribe_in(field, window, |page, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    page.search(window, cx);
                }
            })
        });
        (fields, subscriptions)
    }
}

impl MatchPage {
    /// Shows what the app knows about the current title, so that only what is wrong has to be changed.
    pub(super) fn fill_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = t(self.text_of(["match.search_album", "match.search_artist", "match.search_for"]));
        let [title, artist, year] = self.queue.current().map_or_default(|index| known(&self.queue.entry(index).title));
        self.search.title.update(cx, |input, cx| {
            input.set_placeholder(hint, window, cx);
            input.set_value(title, window, cx);
        });
        self.search.artist.update(cx, |input, cx| input.set_value(artist, window, cx));
        self.search.year.update(cx, |input, cx| input.set_value(year, window, cx));
    }

    /// With everything selected, so that typing or pasting a link replaces it.
    pub(super) fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.title.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub(super) fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.queue.current() else { return };
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let [title, artist, year] = [&self.search.title, &self.search.artist, &self.search.year].map(text);
        if title.is_empty() {
            self.search.title.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let Ok(year) = year_of(&year) else {
            self.search.year.update(cx, |input, cx| input.focus(window, cx));
            return;
        };
        let runtime_minutes = self.queue.entry(index).title.runtime_minutes();
        let artist = Some(artist).filter(|artist| !artist.is_empty());
        self.search_for(index, SearchQuery { title, artist, year, runtime_minutes, ..SearchQuery::default() }, cx);
        self.chosen = 0;
        self.focus_page(window, cx);
        cx.notify();
    }

    pub(super) fn search_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_own_search = self.found.get(&index).is_some_and(|found| found.own_search.is_some());
        let button = PushButton::new("search", t("match.search")).with_icon("search").key("/").large();
        let field = |state, box_: Div| box_.child(input(state, cx).large().h(px(40.)));
        let [has_artist, has_year] = self.text_of([[true, true], [false, false], [false, true]]);
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(field(&self.search.title, div().w(px(370.)).min_w(px(160.)).flex_shrink(1.)))
            .children(has_artist.then(|| field(&self.search.artist, div().w(px(240.)).min_w(px(120.)).flex_shrink(1.))))
            .children(has_year.then(|| field(&self.search.year, div().w(px(80.)).flex_none())))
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
}

/// Title, artist and year.
fn known(title: &Title) -> [String; 3] {
    let artist = title.artist().map_or_default(|(_, name)| name.to_owned());
    [title.name().to_owned(), artist, title.year().map_or_default(|year| year.to_string())]
}

/// Nothing is fine, but half a year is a mistake.
fn year_of(text: &str) -> Result<Option<u16>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().ok().filter(|year| (1000..=9999).contains(year)).map(Some).ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_year_is_whole_or_missing() {
        assert_eq!(["", "1995"].map(year_of), [Ok(None), Ok(Some(1995))]);
        assert_eq!(["95", "199x", "19955"].map(year_of), [Err(()); 3]);
    }
}
