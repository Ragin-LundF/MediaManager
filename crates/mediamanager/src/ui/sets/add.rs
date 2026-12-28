//! Finds movies for a set.

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, px, relative,
};
use mm_domain::ids::{ItemRef, MovieId};
use mm_domain::movies::MovieSet;

use super::color;
use super::set::SetPage;
use crate::app::arrange::search;
use crate::app::commands;
use crate::app::i18n::{t, tr};
use crate::app::title::Title;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{icon, input};
use crate::ui::widgets::shelf::poster_or_sleeve;

const MOST_RESULTS: usize = 8;

impl SetPage {
    /// Movies of the library that fit the search and are not in the set yet.
    fn found(&self, cx: &gpui_kit::App) -> Vec<Title> {
        let text = self.search.read(cx).value();
        let (Some(set), Some(titles), false) = (self.set(), &self.movies.titles, text.trim().is_empty()) else {
            return Vec::new();
        };
        let others = titles.iter().filter(|title| match title.item() {
            ItemRef::Movie(id) => !set.movies.contains(&id),
            _ => false,
        });
        search(others, text.trim(), MOST_RESULTS).0.into_iter().cloned().collect()
    }

    pub(super) fn add_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ItemRef::Movie(id)) = self.found(cx).first().map(Title::item) {
            self.add(id, window, cx);
        }
    }

    /// At the end; the search is ready for the next one.
    fn add(&mut self, movie: MovieId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut movies) = self.set().map(|set| set.movies.clone()) else { return };
        movies.push(movie);
        self.change(&movies, window, cx);
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
    }

    pub(super) fn add_movies(
        &self,
        set: &MovieSet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let color = color(self.library, cx);
        let hint = commands::no_changes(self.library, cx);
        let has_text = !self.search.read(cx).value().trim().is_empty();
        let found = if hint.is_none() { self.found(cx) } else { Vec::new() };
        let is_empty = found.is_empty();
        let rows: Vec<_> = found
            .into_iter()
            .enumerate()
            .filter_map(|(index, title)| {
                let ItemRef::Movie(id) = title.item() else { return None };
                let other = self.sets.iter().find(|other| other.id != set.id && other.movies.contains(&id));
                let note = other.map(|other| tr("sets.leaves", &[("name", &other.name)]));
                let year = title.year().map_or_else(String::new, |year| year.to_string());
                Some(
                    Button::new(("found", index))
                        .debug_selector(|| format!("found-{index}"))
                        .accessibility_label(tr("sets.add_one", &[("name", &title.name())]))
                        .w_full()
                        .gap(px(12.))
                        .px(px(8.))
                        .py(px(6.))
                        .text_size(theme.text.body)
                        .when(index > 0, |row| row.border_t_1().border_color(theme.colors.line))
                        .hover(|style| style.bg(theme.colors.hover))
                        .focus_visible(|style| style.bg(theme.colors.selected))
                        .child(poster_or_sleeve(&title, color, px(28.), window, cx))
                        .child(div().min_w_0().truncate().child(title.name().to_owned()))
                        .child(div().text_color(theme.colors.text_muted).child(year))
                        .child(div().flex_1())
                        .children(note.map(|note| div().text_color(theme.colors.text_muted).child(note)))
                        .child(icon("plus", px(16.)))
                        .on_click(cx.listener(move |page, _, window, cx| page.add(id, window, cx))),
                )
            })
            .collect();
        div()
            .max_w(px(720.))
            .mt(px(28.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(theme.text.h3 * theme.title_scale)
                    .line_height(relative(1.2))
                    .child(theme.title_case(t("sets.add"))),
            )
            .child(
                div()
                    .debug_selector(|| "set-search".into())
                    .child(input(&self.search, cx).disabled(hint.is_some()).aria_label(t("sets.add"))),
            )
            .children(hint.map(|hint| div().text_color(theme.colors.text_muted).child(hint)))
            .when(has_text && is_empty && hint.is_none(), |column| {
                column.child(div().text_color(theme.colors.text_muted).child(t("library.none_fits")))
            })
            .child(div().flex().flex_col().children(rows))
    }
}
