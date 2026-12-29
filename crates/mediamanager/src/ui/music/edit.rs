//! Editing an album or an artist.

use std::rc::Rc;

use gpui_kit::{App, IntoElement as _, SharedString, Styled as _, Task, Window, div, px};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::locks::LockableField as Lock;
use mm_domain::music::{Album, Artist};

use crate::app::backend::{self, error_text};
use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::ui::edit::fields::{IDS, RATINGS, apply_changes, known_words, line, list, long, rows, short};
use crate::ui::edit::{Picture, Setup, edit_page as form_page, save_item};
use crate::ui::movie::{library_color, writes_nfo};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::form::{Field, FieldId, Group, Value};
use crate::ui::widgets::shelf::poster_or_sleeve;

/// `item` is an album or an artist.
pub fn edit_page(item: ItemRef, window: &mut Window, cx: &mut App) -> Page {
    let failed = |error: mm_app::Error| SharedString::from(error_text(&error));
    let gone = || SharedString::from(t("error.gone"));
    let load: Task<Result<Setup, SharedString>> = match item {
        ItemRef::Album(id) => {
            let album = backend::album(id, cx);
            cx.spawn(async move |cx| {
                let (album, _) = album.await.map_err(failed)?.ok_or_else(gone)?;
                Ok(cx.update(|cx| of_album(album, cx)))
            })
        }
        ItemRef::Artist(id) => {
            let artist = backend::artist(id, cx);
            cx.spawn(async move |cx| {
                let artist = artist.await.map_err(failed)?.ok_or_else(gone)?;
                Ok(cx.update(|cx| of_artist(artist, cx)))
            })
        }
        _ => Task::ready(Err(gone())),
    };
    let found = LibraryData::global(cx).find(item);
    let label = found.map_or(t("common.back").to_owned(), |(_, title)| title.name().to_owned());
    form_page(label, load, window, cx)
}

fn of_album(album: Album, cx: &App) -> Setup {
    let library = album.library_id;
    let (genres, _) = known_words(library, cx);
    let data = &album.metadata;
    let title = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)).required("form.no_title"),
        line("sort_title", "field.sort_title", Some(Lock::SortTitle), data.sort_title.as_deref()),
        short("year", "field.year", Some(Lock::ReleaseDate), data.year.map(|year| year.to_string())),
        short("release_date", "field.release_date", Some(Lock::ReleaseDate), data.release_date.map(values::date_text)),
    ];
    let description = vec![
        long("review", "music.review", Some(Lock::Plot), data.review.as_deref()),
        list("genres", "field.genres", Lock::Genres, &data.genres).suggest(genres),
        list("styles", "music.style", Lock::Tags, &data.styles),
        list("labels", "music.label", Lock::Studios, &data.labels),
    ];
    let ids = vec![
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
        rows("ratings", "field.ratings", RATINGS, Lock::Ratings, values::rating_rows(&data.ratings)),
    ];
    Setup {
        library,
        groups: groups(title, description, ids),
        locked: Some(album.locked.clone()),
        picture: picture(ItemRef::Album(album.id), library),
        changed: changed_text(library, true, cx),
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, window, cx| {
            let mut after = apply_changes(album.clone(), changes, set_album)?;
            after.locked = locked.unwrap_or(after.locked);
            let (before, name) = (album.clone(), after.metadata.title.clone());
            let save = move |files, cx: &mut App| backend::save_album(before.clone(), after.clone(), files, cx);
            Ok(save_item(&name, save, |_| None, window, cx))
        }),
    }
}

fn of_artist(artist: Artist, cx: &App) -> Setup {
    let library = artist.library_id;
    let (genres, _) = known_words(library, cx);
    let data = &artist.metadata;
    let title = vec![
        line("name", "column.name", Some(Lock::Title), Some(&data.name))
            .required("form.no_title")
            .hint("music.name_hint"),
        line("sort_name", "music.sort_name", Some(Lock::SortTitle), data.sort_name.as_deref()),
        short("formed", "music.formed", Some(Lock::ReleaseDate), data.formed.clone()),
        short("disbanded", "music.disbanded", Some(Lock::ReleaseDate), data.disbanded.clone()),
    ];
    let description = vec![
        long("biography", "music.biography", Some(Lock::Plot), data.biography.as_deref()),
        list("genres", "field.genres", Lock::Genres, &data.genres).suggest(genres),
        list("styles", "music.style", Lock::Tags, &data.styles),
    ];
    let ids = vec![rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids))];
    Setup {
        library,
        groups: groups(title, description, ids),
        locked: Some(artist.locked.clone()),
        picture: picture(ItemRef::Artist(artist.id), library),
        changed: changed_text(library, artist.home.is_some(), cx),
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, window, cx| {
            let mut after = apply_changes(artist.clone(), changes, set_artist)?;
            after.locked = locked.unwrap_or(after.locked);
            let (before, name) = (artist.clone(), after.metadata.name.clone());
            let save = move |files, cx: &mut App| backend::save_artist(before.clone(), after.clone(), files, cx);
            Ok(save_item(&name, save, |_| None, window, cx))
        }),
    }
}

fn changed_text(library: LibraryId, has_folder: bool, cx: &App) -> &'static str {
    if has_folder && writes_nfo(library, cx) { "form.changed_nfo" } else { "form.changed" }
}

fn groups(title: Vec<Field>, description: Vec<Field>, ids: Vec<Field>) -> Vec<Group> {
    vec![
        Group { title: "group.title", fields: title },
        Group { title: "group.description", fields: description },
        Group { title: "group.ids", fields: ids },
    ]
}

fn picture(item: ItemRef, library: LibraryId) -> Picture {
    Rc::new(move |width, window, cx| {
        let found = LibraryData::global(cx).find(item).map(|(_, title)| title.clone());
        let Some(title) = found else { return div().into_any_element() };
        let shadow = theme(cx).shadow_case.clone();
        poster_or_sleeve(&title, library_color(library, cx), px(width), window, cx).shadow(shadow).into_any_element()
    })
}

fn set_album(album: &mut Album, id: FieldId, value: Value) -> Result<(), Problem> {
    let data = &mut album.metadata;
    match (id, value) {
        ("title", Value::Text(text)) if text.is_empty() => return Err(t("form.no_title")),
        ("title", Value::Text(text)) => data.title = text,
        ("sort_title", Value::Text(text)) => data.sort_title = optional(text),
        ("year", Value::Text(text)) => data.year = values::year(&text)?,
        ("release_date", Value::Text(text)) => data.release_date = values::date(&text)?,
        ("review", Value::Text(text)) => data.review = optional(text),
        ("genres", Value::List(entries)) => data.genres = entries,
        ("styles", Value::List(entries)) => data.styles = entries,
        ("labels", Value::List(entries)) => data.labels = entries,
        ("ids", Value::Rows(rows)) => data.ids = values::ids(rows)?,
        ("ratings", Value::Rows(rows)) => data.ratings = values::ratings(rows)?,
        _ => unreachable!("no field {id}"),
    }
    Ok(())
}

fn set_artist(artist: &mut Artist, id: FieldId, value: Value) -> Result<(), Problem> {
    let data = &mut artist.metadata;
    match (id, value) {
        ("name", Value::Text(text)) if text.is_empty() => return Err(t("form.no_title")),
        ("name", Value::Text(text)) => data.name = text,
        ("sort_name", Value::Text(text)) => data.sort_name = optional(text),
        ("formed", Value::Text(text)) => data.formed = optional(text),
        ("disbanded", Value::Text(text)) => data.disbanded = optional(text),
        ("biography", Value::Text(text)) => data.biography = optional(text),
        ("genres", Value::List(entries)) => data.genres = entries,
        ("styles", Value::List(entries)) => data.styles = entries,
        ("ids", Value::Rows(rows)) => data.ids = values::ids(rows)?,
        _ => unreachable!("no field {id}"),
    }
    Ok(())
}
