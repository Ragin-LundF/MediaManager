//! Editing one movie, and several titles at once.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::SystemTime;

use gpui_kit::{App, IntoElement as _, ParentElement as _, SharedString, Styled as _, Task, Window, div, px};
use mm_app::BulkChange;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieSet};

use super::fields::{Known, apply, groups};
use crate::app::backend::{self, error_text};
use crate::app::commands::{self, Command};
use crate::app::criteria::Criterion;
use crate::app::edit_values::own_rating;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::{Title, TitleRow};
use crate::ui::edit::{Saved, Setup, edit_page};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::shelf::poster_or_sleeve;

/// Covers beside the form for several titles.
const MOST_COVERS: usize = 12;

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
        save: Rc::new(move |changes, locked, _, cx| {
            let after = apply(&movie, changes, locked, &known.sets, now())?;
            let saving = backend::save_movie(movie.clone(), after, cx);
            Ok(cx.spawn(async move |_| Ok(Saved { problems: saving.await?.problems, next: None })))
        }),
    }
}

fn known(library: LibraryId, sets: Vec<MovieSet>, cx: &App) -> Known {
    let (mut genres, mut tags) = (Vec::new(), Vec::new());
    let shelf = LibraryData::global(cx).shelf(library);
    for (criterion, _) in shelf.into_iter().flat_map(|shelf| &shelf.facets).flat_map(|(_, values)| values) {
        match criterion {
            Criterion::Genre(name) => genres.push(name.clone()),
            Criterion::Tag(name) => tags.push(name.clone()),
            _ => {}
        }
    }
    Known { sets, genres, tags }
}

fn now() -> Timestamp {
    let elapsed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    Timestamp(i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
}

/// What several movies or shows have in common. Every changed field becomes one job.
pub fn bulk_page(library: LibraryId, items: &[ItemRef], window: &mut Window, cx: &mut App) -> Page {
    let items = items.to_vec();
    let name = LibraryData::global(cx).library(library).map_or_default(|library| library.name.clone());
    let sets = backend::movie_sets(cx);
    let load: Task<Result<Setup, SharedString>> = cx.spawn(async move |cx| {
        let sets = sets.await.map_err(|error| SharedString::from(error_text(&error)))?;
        Ok(cx.update(|cx| bulk_setup(library, items, sets, cx)))
    });
    edit_page(name, load, window, cx)
}

fn bulk_setup(library: LibraryId, items: Vec<ItemRef>, sets: Vec<MovieSet>, cx: &App) -> Setup {
    let data = LibraryData::global(cx);
    let chosen: HashSet<ItemRef> = items.iter().copied().collect();
    let titles: Vec<Title> = data
        .shelf(library)
        .map_or_default(|shelf| shelf.titles.iter().filter(|title| chosen.contains(&title.item())).cloned().collect());
    let is_movies = data.library(library).is_some_and(|library| library.kind == LibraryKind::Movies);
    let known = known(library, sets, cx);
    let common = common_tags(&titles);
    let tags = Field::new("tags", "field.tags", Kind::List, None, Some(Value::List(common.clone())));
    let mut fields = vec![tags.hint("bulk_edit.tags_hint").suggest(known.tags)];
    if is_movies {
        let names = known.sets.iter().map(|set| set.name.clone().into()).collect();
        let set_of = |title: &Title| match &title.row {
            TitleRow::Movie(row) => row.set_id,
            TitleRow::Show(_) => None,
        };
        let set = same(&titles, set_of)
            .map(|set| Value::Choice(set.and_then(|id| known.sets.iter().position(|known| known.id == id))));
        fields.push(Field::new("set", "field.set", Kind::Choice(names), None, set));
    }
    let watched = same(&titles, Title::is_watched).map(Value::YesNo);
    fields.push(Field::new("watched", "field.watched", Kind::YesNo, None, watched));
    fields.push(Field::new("my_rating", "field.my_rating", Kind::Short, None, None).hint("field.from_0_to_10"));
    fields.push(Field::new("lock", "bulk_edit.lock", Kind::YesNo, None, None).hint("bulk_edit.lock_hint"));

    let sets = known.sets;
    Setup {
        library,
        groups: vec![Group { title: "bulk_edit.title", fields }],
        locked: None,
        picture: Rc::new(move |width, window, cx| covers(&titles, library, width, window, cx)),
        changed: "bulk_edit.changed",
        saved: "bulk_edit.started",
        save: Rc::new(move |changes, _, window, cx| {
            for change in bulk_changes(changes, &common, &sets).map_err(|problem| vec![problem])? {
                commands::run(Command::Change(library, items.clone(), change), window, cx);
            }
            Ok(Task::ready(Ok(Saved::default())))
        }),
    }
}

/// `None` when the titles differ.
fn same<T: PartialEq>(titles: &[Title], value: impl Fn(&Title) -> T) -> Option<T> {
    let mut values = titles.iter().map(value);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

fn common_tags(titles: &[Title]) -> Vec<String> {
    let Some((first, others)) = titles.split_first() else { return Vec::new() };
    first.tags().iter().filter(|tag| others.iter().all(|title| title.tags().contains(tag))).cloned().collect()
}

fn bulk_changes(
    changes: Vec<(FieldId, Value)>,
    common_tags: &[String],
    sets: &[MovieSet],
) -> Result<Vec<BulkChange>, (FieldId, &'static str)> {
    let mut all = Vec::new();
    for (id, value) in changes {
        match value {
            Value::List(tags) => {
                let (new, gone): (Vec<_>, Vec<_>) = (
                    tags.iter().filter(|tag| !common_tags.contains(tag)).cloned().collect(),
                    common_tags.iter().filter(|tag| !tags.contains(tag)).cloned().collect(),
                );
                all.extend((!new.is_empty()).then_some(BulkChange::AddTags(new)));
                all.extend((!gone.is_empty()).then_some(BulkChange::RemoveTags(gone)));
            }
            Value::Choice(choice) => all.push(BulkChange::MovieSet(choice.map(|index| sets[index].id))),
            Value::YesNo(on) if id == "lock" => all.push(BulkChange::Lock(on)),
            Value::YesNo(on) => all.push(BulkChange::Watched(on)),
            Value::Text(text) => all.push(BulkChange::Rating(own_rating(&text).map_err(|problem| (id, problem))?)),
            Value::Rows(_) => {}
        }
    }
    Ok(all)
}

fn covers(titles: &[Title], library: LibraryId, width: f32, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    let theme = theme(cx);
    let color = super::library_color(library, cx);
    let small = px(((width - 16.) / 3.).floor());
    let covers: Vec<_> = titles
        .iter()
        .take(MOST_COVERS)
        .map(|title| poster_or_sleeve(title, color, small, window, cx).shadow(theme.shadow_case.clone()))
        .collect();
    let count = tr("bulk_edit.count", &[("n", &number(titles.len()))]);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().flex().flex_wrap().gap(px(8.)).children(covers))
        .child(div().text_color(theme.colors.text_muted).child(count))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::MovieSetId;

    use super::*;

    #[test]
    fn a_bulk_edit_changes_only_what_was_touched() {
        let sets = crate::app::demo::movie::sets();
        let common = ["Kids".to_owned(), "Old".to_owned()];
        let changes = vec![
            ("tags", Value::List(vec!["Kids".to_owned(), "New".to_owned()])),
            ("set", Value::Choice(Some(1))),
            ("my_rating", Value::Text("7,5".to_owned())),
        ];
        let expected = [
            BulkChange::AddTags(vec!["New".to_owned()]),
            BulkChange::RemoveTags(vec!["Old".to_owned()]),
            BulkChange::MovieSet(Some(MovieSetId(2))),
            BulkChange::Rating(Some(7.5)),
        ];
        assert_eq!(bulk_changes(changes, &common, &sets), Ok(expected.into()));
        let bad = vec![("my_rating", Value::Text("11".to_owned()))];
        assert_eq!(bulk_changes(bad, &common, &sets).unwrap_err().0, "my_rating");
    }
}
