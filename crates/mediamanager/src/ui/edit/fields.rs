//! The fields that the forms of several kinds of items share.

use mm_domain::ids::{LibraryId, Timestamp};
use mm_domain::locks::LockableField as Lock;
use mm_domain::metadata::{Person, PersonRole, UserState};

use crate::app::criteria::Criterion;
use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::is_german;
use crate::app::library_data::LibraryData;
use crate::ui::widgets::form::{Column, Field, FieldId, Kind, Value};

pub const CAST: &[Column] = &[Column { label: "column.name", share: 1 }, Column { label: "column.role", share: 1 }];
pub const IDS: &[Column] = &[Column { label: "column.source", share: 1 }, Column { label: "column.id", share: 2 }];
pub const RATINGS: &[Column] = &[
    Column { label: "column.source", share: 3 },
    Column { label: "column.value", share: 2 },
    Column { label: "column.max", share: 2 },
    Column { label: "column.votes", share: 2 },
];
pub const TRAILERS: &[Column] = &[Column { label: "column.name", share: 1 }, Column { label: "column.link", share: 2 }];

type Label = &'static str;

pub fn line(id: FieldId, label: Label, lock: Option<Lock>, text: Option<&str>) -> Field {
    Field::new(id, label, Kind::Line, lock, Some(Value::Text(text.unwrap_or_default().to_owned())))
}

pub fn long(id: FieldId, label: Label, lock: Option<Lock>, text: Option<&str>) -> Field {
    Field::new(id, label, Kind::Text, lock, Some(Value::Text(text.unwrap_or_default().to_owned())))
}

pub fn short(id: FieldId, label: Label, lock: Option<Lock>, text: Option<String>) -> Field {
    Field::new(id, label, Kind::Short, lock, Some(Value::Text(text.unwrap_or_default())))
}

pub fn list(id: FieldId, label: Label, lock: Lock, entries: &[String]) -> Field {
    Field::new(id, label, Kind::List, Some(lock), Some(Value::List(entries.to_vec())))
}

pub fn rows(id: FieldId, label: Label, columns: &'static [Column], lock: Lock, rows: Vec<Vec<String>>) -> Field {
    Field::new(id, label, Kind::Rows(columns), Some(lock), Some(Value::Rows(rows)))
}

/// One list per job behind the camera.
pub fn crew(jobs: &[(FieldId, Label, PersonRole)], crew: &[Person]) -> Vec<Field> {
    jobs.iter().map(|(id, label, role)| list(id, label, Lock::Crew, &values::names(crew, *role))).collect()
}

/// The words of a library to choose from: its genres and its tags.
pub fn known_words(library: LibraryId, cx: &gpui_kit::App) -> (Vec<String>, Vec<String>) {
    let (mut genres, mut tags) = (Vec::new(), Vec::new());
    let shelf = LibraryData::global(cx).shelf(library);
    for (criterion, _) in shelf.into_iter().flat_map(|shelf| &shelf.facets).flat_map(|(_, values)| values) {
        match criterion {
            Criterion::Genre(name) => genres.push(name.clone()),
            Criterion::Tag(name) => tags.push(name.clone()),
            _ => {}
        }
    }
    (genres, tags)
}

pub fn own_rating(rating: Option<f32>) -> Field {
    let text = rating.map(|rating| {
        let text = rating.to_string();
        if is_german() { text.replace('.', ",") } else { text }
    });
    short("my_rating", "field.my_rating", None, text).hint("field.from_0_to_10")
}

/// What the user says about a movie or an episode.
pub fn user_fields(user: &UserState) -> Vec<Field> {
    vec![
        Field::new("watched", "field.watched", Kind::YesNo, None, Some(Value::YesNo(user.watched))),
        own_rating(user.rating),
        long("note", "field.note", None, user.note.as_deref()),
    ]
}

/// Takes one of [`user_fields`]; gives back any other field.
pub fn set_user_field(
    user: &mut UserState,
    id: FieldId,
    value: Value,
    now: Timestamp,
) -> Result<Option<Value>, Problem> {
    match (id, value) {
        ("watched", Value::YesNo(watched)) => {
            user.watched = watched;
            user.play_count = if watched { user.play_count.max(1) } else { 0 };
            user.last_played = watched.then_some(now);
        }
        ("my_rating", Value::Text(text)) => user.rating = values::own_rating(&text)?,
        ("note", Value::Text(text)) => user.note = optional(text),
        (_, value) => return Ok(Some(value)),
    }
    Ok(None)
}

pub fn now() -> Timestamp {
    Timestamp(time::OffsetDateTime::now_utc().unix_timestamp())
}

/// The item with what the user changed, or the fields that cannot be read.
pub fn apply_changes<T>(
    mut item: T,
    changes: Vec<(FieldId, Value)>,
    set: impl Fn(&mut T, FieldId, Value) -> Result<(), Problem>,
) -> Result<T, Vec<(FieldId, Problem)>> {
    let mut problems = Vec::new();
    for (id, value) in changes {
        if let Err(problem) = set(&mut item, id, value) {
            problems.push((id, problem));
        }
    }
    if problems.is_empty() { Ok(item) } else { Err(problems) }
}
