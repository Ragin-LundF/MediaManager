//! The back cover: what the movie is, what can be done with it, and what its files offer.

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_domain::files::FileRole;
use mm_domain::metadata::PersonRole;
use mm_domain::movies::Movie;

use super::page::{MoviePage, Shown, go};
use crate::app::actions::{EditTitle, MatchAgain, Play, ShowArtwork};
use crate::app::commands;
use crate::app::edit_values::{names, provider_name};
use crate::app::i18n::{decimal, t, tr};
use crate::app::route::Route;
use crate::app::title::Gap;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, icon, segments};
use crate::ui::widgets::copyable;
use crate::ui::widgets::media::{Fact, Nfo, facts, tech_box, version_names, versions};

/// Actors named on the case; all are in the form.
const MOST_ACTORS: usize = 5;
const MOST_ACTORS_NARROW: usize = 3;
const MOST_GENRES: usize = 3;

impl MoviePage {
    pub(super) fn back(
        &self,
        shown: &Shown,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let heading = div()
            .debug_selector(|| "movie-title".into())
            .font_family(theme.font_title.clone())
            .font_weight(theme.title_weight)
            .text_size(if is_wide { theme.text.h1 } else { theme.text.h2 } * theme.title_scale)
            .line_height(relative(1.1))
            .line_clamp(2)
            .child(theme.title_case(shown.title.name()));
        let column = div().flex().flex_col().size_full().min_h_0().child(copyable(
            "copy-title",
            heading,
            shown.title.name().to_owned(),
        ));
        let Some(movie) = self.movie() else { return column };
        let artwork = self.artwork(&movie.files, is_wide, window, cx).into_any_element();
        column
            .child(headline(movie, is_wide, cx))
            .children(self.plot(movie, cx))
            .child(div().flex_none().mt(px(12.)).child(facts("credits", 72., credits(movie, shown, is_wide), cx)))
            .child(self.buttons(shown, is_wide, cx))
            .child(artwork)
            .child(div().flex_1().min_h(px(12.)))
            .child(self.tech(movie, shown, is_wide, cx))
    }

    fn plot(&self, movie: &Movie, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = theme(cx);
        let plot = movie.metadata.plot.clone().or_else(|| movie.metadata.outline.clone())?;
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h(px(46.))
                .mt(px(12.))
                // Gives way first when the case is low.
                .flex_shrink(1.)
                .child(
                    div()
                        .id("plot")
                        .overflow_y_scroll()
                        .track_scroll(&self.plot_scroll)
                        .max_w(px(720.))
                        .pr(px(12.))
                        .text_size(theme.text.lead)
                        .line_height(relative(1.55))
                        .child(plot),
                )
                .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.plot_scroll))),
        )
    }

    fn buttons(&self, shown: &Shown, is_wide: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let blocked = commands::read_only(cx);
        let button = |id, text: &'static str, icon, key, action: &dyn Action| {
            let action = action.boxed_clone();
            PushButton::new(id, t(text))
                .with_icon(icon)
                .when(is_wide, |button| button.key(key))
                .hint(blocked)
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .my(px(if is_wide { 18. } else { 12. }))
            .child(button("edit", "bulk.edit", "pencil", "E", &EditTitle).primary())
            .child(button("artwork", "field.artwork", "image", "A", &ShowArtwork))
            .child(button("match", "movie.match_again", "refresh-cw", "M", &MatchAgain))
            .child(if is_wide {
                button("play", "movie.play", "play", "P", &Play).quiet()
            } else {
                PushButton::icon("play", "play", t("movie.play"))
                    .hint(blocked)
                    .on_click(|_, window, cx| window.dispatch_action(Play.boxed_clone(), cx))
            })
            .child(self.more(shown, cx))
    }

    fn tech(&self, movie: &Movie, shown: &Shown, is_wide: bool, cx: &mut Context<Self>) -> Div {
        let versions = versions(&movie.files);
        let videos = self.videos();
        let nfo = if movie.files.iter().any(|file| file.role == FileRole::Nfo) {
            Nfo::Present
        } else if shown.title.has(Gap::Nfo) || super::writes_nfo(shown.library, cx) {
            Nfo::Missing
        } else {
            Nfo::Off
        };
        let choice = (versions.len() > 1).then(|| {
            let shown = self.version.min(versions.len() - 1);
            let page = cx.entity();
            let choices = version_names(&versions).into_iter().enumerate().map(|(index, name)| {
                let page = page.clone();
                Segment::new(name, index == shown, move |_, cx| {
                    page.update(cx, |page, cx| {
                        page.version = index;
                        cx.notify();
                    });
                })
            });
            div().debug_selector(|| "versions".into()).flex().mb(px(8.)).child(segments(
                "versions",
                t("media.version"),
                choices.collect(),
                cx,
            ))
        });
        div().flex_none().w_full().children(choice).child(tech_box(&videos, &movie.files, nfo, !is_wide, cx))
    }
}

/// Year, runtime, genres, age rating and rating.
fn headline(movie: &Movie, is_wide: bool, cx: &Context<MoviePage>) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let data = &movie.metadata;
    let year = data.year.map(|year| div().font_weight(FontWeight::BOLD).child(year.to_string()).into_any_element());
    let genres = data.genres.iter().take(MOST_GENRES).cloned().collect::<Vec<_>>().join(", ");
    let texts = [
        data.runtime_minutes.map(|minutes| tr("common.duration", &[("h", &(minutes / 60)), ("m", &(minutes % 60))])),
        (!genres.is_empty()).then_some(genres),
        data.certification.as_ref().map(|certification| certification.value.clone()),
        movie.edition.as_ref().map(|edition| edition.as_str().to_owned()),
    ];
    let rating = data.ratings.first().map(|rating| {
        star(decimal(rating.value))
            .child(div().text_color(theme.colors.text_muted).child(provider_name(&rating.provider).to_owned()))
            .into_any_element()
    });
    let watched = movie.user.watched.then(|| {
        let mark = div().flex().items_center().gap(px(5.)).child(icon("eye", px(16.)));
        mark.children(is_wide.then(|| t("facet.is_watched"))).into_any_element()
    });
    let parts: Vec<AnyElement> = year
        .into_iter()
        .chain(texts.into_iter().flatten().map(|text| div().child(text).into_any_element()))
        .chain(rating)
        .chain(watched)
        .collect();
    div().flex().flex_none().flex_wrap().gap_x(px(18.)).gap_y(px(4.)).mt(px(10.)).children(parts)
}

fn star(text: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(icon("star", px(16.)))
        .child(div().font_weight(FontWeight::BOLD).child(text))
}

fn credits(movie: &Movie, shown: &Shown, is_wide: bool) -> Vec<Fact> {
    let mut facts = Vec::new();
    let directors = names(&movie.metadata.crew, PersonRole::Director);
    if !directors.is_empty() {
        facts.push(Fact::new(t("movie.director"), directors.join(", ")));
    }
    let actors: Vec<&str> = movie
        .metadata
        .cast
        .iter()
        .take(if is_wide { MOST_ACTORS } else { MOST_ACTORS_NARROW })
        .map(|person| person.name.as_str())
        .collect();
    if !actors.is_empty() {
        facts.push(Fact::new(t("field.cast"), actors.join(", ")));
    }
    if let (Some(id), Some(set)) = (movie.set_id, &movie.metadata.set) {
        let route = Route::Set(shown.library, id);
        let link = Fact::links(t("field.set"));
        facts.push(link.link(set.name.clone(), move |window, cx| go(route.clone(), window, cx)));
    }
    facts
}
