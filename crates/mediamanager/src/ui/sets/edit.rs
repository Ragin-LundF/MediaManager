//! Name and plot of a set.

use std::rc::Rc;

use gpui_kit::{App, IntoElement as _, ParentElement as _, SharedString, Window, div, px};
use mm_domain::ids::{ItemRef, LibraryId, MovieSetId};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::movies::MovieSet;

use super::color;
use crate::app::backend::{self, error_text};
use crate::app::edit_values::optional;
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::ui::edit::{Setup, edit_page, save_item};
use crate::ui::shell::Page;
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::shelf::poster_or_sleeve;

pub fn page(library: LibraryId, id: MovieSetId, window: &mut Window, cx: &mut App) -> Page {
    let sets = backend::movie_sets(cx);
    let load = cx.spawn(async move |_| {
        if id == MovieSetId::NEW {
            return Ok(setup(library, new_set()));
        }
        let sets = sets.await.map_err(|error| SharedString::from(error_text(&error)))?;
        let set = sets.into_iter().find(|set| set.id == id).ok_or(t("error.gone"))?;
        Ok(setup(library, set))
    });
    edit_page(t("shell.sets"), load, window, cx)
}

fn new_set() -> MovieSet {
    MovieSet {
        id: MovieSetId::NEW,
        name: String::new(),
        sort_name: None,
        plot: None,
        ids: Vec::new(),
        locked: LockedFields::default(),
        movies: Vec::new(),
        files: Vec::new(),
    }
}

fn setup(library: LibraryId, set: MovieSet) -> Setup {
    let field = |id, label, kind, lock, text: Option<&str>| {
        Field::new(id, label, kind, Some(lock), Some(Value::Text(text.unwrap_or_default().to_owned())))
    };
    let fields = vec![
        field("name", "column.name", Kind::Line, LockableField::Title, Some(&set.name)).required("sets.no_name"),
        field("sort_name", "field.sort_title", Kind::Line, LockableField::SortTitle, set.sort_name.as_deref()),
        field("plot", "field.plot", Kind::Text, LockableField::Plot, set.plot.as_deref()),
    ];
    let is_new = set.id == MovieSetId::NEW;
    let movies = set.movies.clone();
    Setup {
        library,
        groups: vec![Group { title: if is_new { "sets.new" } else { "sets.edit" }, fields }],
        locked: Some(set.locked.clone()),
        picture: Rc::new(move |width, window, cx| {
            let data = LibraryData::global(cx);
            let first = movies.iter().find_map(|id| data.find(ItemRef::Movie(*id))).map(|(_, title)| title.clone());
            let color = color(library, cx);
            let front = first.map(|title: Title| poster_or_sleeve(&title, color, px(width), window, cx));
            div().children(front).into_any_element()
        }),
        changed: "form.changed",
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, window, cx| {
            let after = apply(&set, changes, locked)?;
            let (before, name) = (set.clone(), after.name.clone());
            let save = move |files, cx: &mut App| backend::save_movie_set(before.clone(), after.clone(), files, cx);
            let next = move |set: &MovieSet| is_new.then_some(Route::Set(library, set.id));
            Ok(save_item(&name, save, next, window, cx))
        }),
    }
}

fn apply(
    set: &MovieSet,
    changes: Vec<(FieldId, Value)>,
    locked: Option<LockedFields>,
) -> Result<MovieSet, Vec<(FieldId, &'static str)>> {
    let mut set = set.clone();
    set.locked = locked.unwrap_or(set.locked);
    for (id, value) in changes {
        let Value::Text(text) = value else { continue };
        match id {
            "name" => set.name = text,
            "sort_name" => set.sort_name = optional(text),
            _ => set.plot = optional(text),
        }
    }
    if set.name.is_empty() { Err(vec![("name", t("sets.no_name"))]) } else { Ok(set) }
}
