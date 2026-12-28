//! The places on the board of a set: its movies in the order of the user, and holes for those that nobody owns.

use std::cmp::Ordering;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px, relative,
};
use mm_domain::ids::MovieId;
use mm_domain::movies::{ListedMovie, SetMovie};
use time::{Date, OffsetDateTime};

use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::shelf::hole;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot<'a> {
    /// The place among the movies of the set.
    Movie(usize),
    Hole(&'a ListedMovie),
}

/// Puts the holes between the movies, each where the fewest of them stand on the wrong side of its release date. Those
/// without a date come last.
pub fn slots<'a>(
    movies: &[MovieId],
    list: &'a [ListedMovie],
    year_of: impl Fn(MovieId) -> Option<u16>,
) -> Vec<Slot<'a>> {
    let mut holes: Vec<&ListedMovie> = list.iter().filter(|listed| listed.owners.is_empty()).collect();
    holes.sort_by_key(|hole| (hole.movie.release_date.is_none(), hole.movie.release_date));
    // The list knows the day, the library maybe only the year.
    let date_of = |id: MovieId| list.iter().find(|listed| listed.owners.contains(&id))?.movie.release_date;
    let times: Vec<_> = movies.iter().map(|id| (date_of(*id), year_of(*id).map(i32::from))).collect();
    let place_of = |hole: &ListedMovie| {
        let Some(date) = hole.movie.release_date else { return times.len() };
        let order = |(day, year): &(Option<Date>, Option<i32>)| match (day, year) {
            (Some(day), _) => day.cmp(&date),
            (None, Some(year)) => year.cmp(&date.year()),
            (None, None) => Ordering::Equal,
        };
        let wrong = |place: usize| {
            let (before, after) = times.split_at(place);
            before.iter().filter(|time| order(time).is_gt()).count()
                + after.iter().filter(|time| order(time).is_lt()).count()
        };
        (0..=times.len()).rev().min_by_key(|place| wrong(*place)).unwrap_or_default()
    };
    let mut holes: Vec<_> = holes.into_iter().map(|hole| (place_of(hole), hole)).collect();
    holes.sort_by_key(|(place, _)| *place);
    let mut holes = holes.into_iter().peekable();
    let mut slots = Vec::with_capacity(movies.len() + holes.len());
    for place in 0..=movies.len() {
        while let Some((_, hole)) = holes.next_if(|(at, _)| *at == place) {
            slots.push(Slot::Hole(hole));
        }
        if place < movies.len() {
            slots.push(Slot::Movie(place));
        }
    }
    slots
}

pub fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

pub fn missing_count(list: &[ListedMovie]) -> usize {
    let today = today();
    list.iter().filter(|listed| listed.is_missing(today)).count()
}

/// "2 missing"
pub fn missing_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(t("sets.one_missing").to_owned()),
        _ => Some(tr("sets.missing", &[("n", &number(count))])),
    }
}

pub fn state_text(listed: &ListedMovie) -> &'static str {
    if listed.is_missing(today()) { t("sets.is_missing") } else { t("sets.is_unreleased") }
}

/// Room for a movie nobody owns, as large as its cover would be. Muted when nobody can own it yet.
pub fn hole_front(listed: &ListedMovie, width: Pixels, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let is_missing = listed.is_missing(today());
    let SetMovie { id, title, .. } = &listed.movie;
    let year = listed.movie.release_date.map(|date| date.year().to_string());
    let name = year.iter().fold(title.clone(), |name, year| format!("{name} {year}"));
    let words: Div = hole(width, width * 1.5, if is_missing { "gap" } else { "clock" }, "", cx)
        .p(width * 0.07)
        .text_center()
        .line_height(relative(1.25))
        .when(!is_missing, |hole| {
            hole.border_1().border_color(theme.colors.line_strong).text_color(theme.colors.text_muted)
        })
        .child(div().w_full().font_weight(FontWeight::SEMIBOLD).line_clamp(4).child(title.clone()))
        .children(year);
    let selector = format!("hole-{}", id.value);
    words
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .role(Role::Image)
        .aria_label(format!("{name}, {}", state_text(listed)))
}

/// The same on the page of a set, where a movie has its name below: here it says why there is a hole.
pub fn hole_with_state(listed: &ListedMovie, width: Pixels, cx: &App) -> Div {
    let theme = theme(cx);
    let state = div().mt(theme.board_height + px(8.)).text_size(theme.text.small).child(state_text(listed));
    let color = if listed.is_missing(today()) { theme.colors.warn } else { theme.colors.text_muted };
    div().flex().flex_col().w(width).child(hole_front(listed, width, cx)).child(state.text_color(color))
}

#[cfg(test)]
mod tests {
    use mm_domain::metadata::{ExternalId, Provider};
    use time::macros::date;

    use super::*;

    fn listed(title: &str, release_date: Option<Date>, owners: &[i64]) -> ListedMovie {
        let id = ExternalId { provider: Provider::Tmdb, value: title.to_owned() };
        let movie = SetMovie { id, title: title.to_owned(), release_date };
        ListedMovie { movie, owners: owners.iter().copied().map(MovieId).collect() }
    }

    /// Movies as "1", holes by their title. The movies 1 to 4 are of 2001 to 2004; the library knows no other years.
    fn placed(movies: &[i64], list: &[ListedMovie]) -> String {
        let movies: Vec<_> = movies.iter().copied().map(MovieId).collect();
        let year_of = |id: MovieId| u16::try_from(2000 + id.0).ok().filter(|_| id.0 < 5);
        let slots = slots(&movies, list, year_of);
        let names = slots.iter().map(|slot| match slot {
            Slot::Movie(index) => movies[*index].0.to_string(),
            Slot::Hole(hole) => hole.movie.title.clone(),
        });
        names.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn holes_stand_by_their_date_in_the_order_of_the_user() {
        let list = [
            listed("someday", None, &[]),
            listed("b", Some(date!(2003 - 06 - 01)), &[]),
            listed("a", Some(date!(1999 - 06 - 01)), &[]),
            listed("mine", Some(date!(2002 - 01 - 01)), &[2, 9]),
        ];
        assert_eq!(placed(&[1, 2, 3, 4], &list), "a 1 2 3 b 4 someday");
        assert_eq!(placed(&[4, 1, 2], &list), "a 4 1 2 b someday", "one movie out of order moves no hole");
        assert_eq!(placed(&[], &list), "a b someday");
        assert_eq!(placed(&[7, 8], &list[1..2]), "7 8 b", "years that nobody knows");
    }

    #[test]
    fn the_day_counts_where_the_list_knows_it() {
        let hole = listed("early", Some(date!(2002 - 02 - 01)), &[]);
        let of = |day| [listed("mine", Some(day), &[2]), hole.clone()];
        assert_eq!(placed(&[1, 2], &of(date!(2002 - 11 - 01))), "1 early 2");
        assert_eq!(placed(&[1, 2], &of(date!(2002 - 01 - 01))), "1 2 early");
    }
}
