//! Editing one movie.

use std::rc::Rc;

use gpui_kit::{App, IntoElement as _, SharedString, Styled as _, Window, div, px};
use mm_domain::ids::{ItemRef, LibraryId, MovieId};
use mm_domain::movies::{Movie, MovieSet};

use super::fields::{Known, groups, set_field};
use crate::app::backend::{self, error_text};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::ui::edit::fields::{apply_changes, known_words};
use crate::ui::edit::{Setup, edit_page, save_item};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::shelf::poster_or_sleeve;

pub fn page(id: MovieId, window: &mut Window, cx: &mut App) -> Page {
    let found = LibraryData::global(cx).find(ItemRef::Movie(id));
    let label = found.map_or(t("movie.title").to_owned(), |(_, title)| title.name().to_owned());
    let (movie, sets) = (backend::movie(id, cx), backend::movie_sets(cx));
    let load = cx.spawn(async move |cx| {
        let text = |error| SharedString::from(error_text(&error));
        let movie = movie.await.map_err(text)?.ok_or(t("error.gone"))?;
        let sets = sets.await.map_err(text)?;
        Ok(cx.update(|cx| setup(movie, sets, cx)))
    });
    edit_page(label, load, window, cx)
}

fn setup(movie: Movie, sets: Vec<MovieSet>, cx: &App) -> Setup {
    let library = movie.library_id;
    let known = known(library, sets, cx);
    let item = ItemRef::Movie(movie.id);
    Setup {
        library,
        groups: groups(&movie, &known),
        locked: Some(movie.locked.clone()),
        picture: Rc::new(move |width, window, cx| {
            let found = LibraryData::global(cx).find(item).map(|(library, title)| (library, title.clone()));
            let Some((library, title)) = found else { return div().into_any_element() };
            let color = super::library_color(library, cx);
            let shadow = theme(cx).shadow_case.clone();
            poster_or_sleeve(&title, color, px(width), window, cx).shadow(shadow).into_any_element()
        }),
        changed: if super::writes_nfo(library, cx) { "form.changed_nfo" } else { "form.changed" },
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, window, cx| {
            let mut after =
                apply_changes(movie.clone(), changes, |movie, id, value| set_field(movie, id, value, &known.sets))?;
            after.locked = locked.unwrap_or(after.locked);
            let (before, name) = (movie.clone(), after.metadata.title.clone());
            let save = move |files, cx: &mut App| backend::save_movie(before.clone(), after.clone(), files, cx);
            Ok(save_item(&name, save, |_| None, window, cx))
        }),
    }
}

pub(super) fn known(library: LibraryId, sets: Vec<MovieSet>, cx: &App) -> Known {
    let (genres, tags) = known_words(library, cx);
    Known { sets, genres, tags }
}
