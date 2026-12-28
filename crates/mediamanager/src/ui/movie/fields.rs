//! Between a movie and the fields of its form.

use mm_domain::ids::Timestamp;
use mm_domain::locks::{LockableField as Lock, LockedFields};
use mm_domain::metadata::PersonRole;
use mm_domain::movies::{Movie, MovieSet, SetReference};
use mm_domain::release::Edition;

use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::is_german;
use crate::ui::widgets::form::{Column, Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::media::{source_text, words::SOURCES};

const CAST: &[Column] = &[Column { label: "column.name", share: 1 }, Column { label: "column.role", share: 1 }];
const IDS: &[Column] = &[Column { label: "column.source", share: 1 }, Column { label: "column.id", share: 2 }];
const RATINGS: &[Column] = &[
    Column { label: "column.source", share: 3 },
    Column { label: "column.value", share: 2 },
    Column { label: "column.max", share: 2 },
    Column { label: "column.votes", share: 2 },
];
const TRAILERS: &[Column] = &[Column { label: "column.name", share: 1 }, Column { label: "column.link", share: 2 }];

/// The jobs behind the camera that have a field each.
const CREW: [(FieldId, &str, PersonRole); 4] = [
    ("directors", "field.directors", PersonRole::Director),
    ("writers", "field.writers", PersonRole::Writer),
    ("producers", "field.producers", PersonRole::Producer),
    ("composers", "field.composers", PersonRole::Composer),
];

/// What the library knows already, to choose from.
pub struct Known {
    pub sets: Vec<MovieSet>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
}

pub fn groups(movie: &Movie, known: &Known) -> Vec<Group> {
    let data = &movie.metadata;
    let line = |id, label, lock, text: Option<&str>| {
        Field::new(id, label, Kind::Line, lock, Some(Value::Text(text.unwrap_or_default().to_owned())))
    };
    let long = |id, label, lock, text: Option<&str>| {
        Field::new(id, label, Kind::Text, lock, Some(Value::Text(text.unwrap_or_default().to_owned())))
    };
    let short = |id, label, lock, text: Option<String>| {
        Field::new(id, label, Kind::Short, lock, Some(Value::Text(text.unwrap_or_default())))
    };
    let list = |id, label, lock, entries: &[String]| {
        Field::new(id, label, Kind::List, Some(lock), Some(Value::List(entries.to_vec())))
    };
    let rows = |id, label, columns, lock, rows| {
        Field::new(id, label, Kind::Rows(columns), Some(lock), Some(Value::Rows(rows)))
    };
    let set = movie.set_id.and_then(|id| known.sets.iter().position(|set| set.id == id));
    let set_names = known.sets.iter().map(|set| set.name.clone().into()).collect();
    let source = movie.source.and_then(|source| SOURCES.iter().position(|known| *known == source));
    let source_names = SOURCES.iter().map(|source| source_text(*source).into()).collect();

    let title = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)),
        line("original_title", "field.original_title", Some(Lock::OriginalTitle), data.original_title.as_deref()),
        line("sort_title", "field.sort_title", Some(Lock::SortTitle), data.sort_title.as_deref()),
        line("edition", "field.edition", None, movie.edition.as_ref().map(Edition::as_str)),
        Field::new("set", "field.set", Kind::Choice(set_names), Some(Lock::MovieSet), Some(Value::Choice(set))),
        short("year", "field.year", Some(Lock::ReleaseDate), data.year.map(|year| year.to_string())),
        short("release_date", "field.release_date", Some(Lock::ReleaseDate), data.release_date.map(values::date_text)),
        short("runtime", "field.runtime", Some(Lock::Runtime), data.runtime_minutes.map(|minutes| minutes.to_string())),
        Field::new("source", "field.source", Kind::Choice(source_names), None, Some(Value::Choice(source))),
    ];
    let certification = data.certification.as_ref().map(|certification| certification.value.clone());
    let description = vec![
        line("tagline", "field.tagline", Some(Lock::Tagline), data.tagline.as_deref()),
        long("plot", "field.plot", Some(Lock::Plot), data.plot.as_deref()),
        long("outline", "field.outline", Some(Lock::Plot), data.outline.as_deref()),
        list("genres", "field.genres", Lock::Genres, &data.genres).suggest(known.genres.clone()),
        list("tags", "field.tags", Lock::Tags, &data.tags).suggest(known.tags.clone()),
        short("certification", "field.certification", Some(Lock::Certification), certification),
        list("countries", "field.countries", Lock::Countries, &data.countries).hint("field.codes"),
        list("studios", "field.studios", Lock::Studios, &data.studios),
        list("languages", "field.languages", Lock::Languages, &data.spoken_languages).hint("field.codes"),
    ];
    let mut people: Vec<Field> = CREW
        .into_iter()
        .map(|(id, label, role)| list(id, label, Lock::Crew, &values::names(&data.crew, role)))
        .collect();
    people.push(rows("cast", "field.cast", CAST, Lock::Cast, values::cast_rows(&data.cast)));
    let ids = vec![
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
        rows("ratings", "field.ratings", RATINGS, Lock::Ratings, values::rating_rows(&data.ratings)),
        short("top250", "field.top250", Some(Lock::Ratings), data.top250.map(|place| place.to_string())),
        rows("trailers", "field.trailers", TRAILERS, Lock::Trailers, values::trailer_rows(&data.trailers)),
    ];
    let user = &movie.user;
    let my_rating = user.rating.map(|rating| {
        let text = rating.to_string();
        if is_german() { text.replace('.', ",") } else { text }
    });
    let mine = vec![
        Field::new("watched", "field.watched", Kind::YesNo, None, Some(Value::YesNo(user.watched))),
        short("my_rating", "field.my_rating", None, my_rating).hint("field.from_0_to_10"),
        long("note", "field.note", None, user.note.as_deref()),
    ];
    vec![
        Group { title: "group.title", fields: title },
        Group { title: "group.description", fields: description },
        Group { title: "group.people", fields: people },
        Group { title: "group.ids", fields: ids },
        Group { title: "group.mine", fields: mine },
    ]
}

/// The movie with what the user changed, or the fields that cannot be read.
pub fn apply(
    movie: &Movie,
    changes: Vec<(FieldId, Value)>,
    locked: Option<LockedFields>,
    sets: &[MovieSet],
    now: Timestamp,
) -> Result<Movie, Vec<(FieldId, Problem)>> {
    let mut movie = movie.clone();
    movie.locked = locked.unwrap_or(movie.locked);
    let mut problems = Vec::new();
    for (id, value) in changes {
        if let Err(problem) = set_field(&mut movie, id, value, sets, now) {
            problems.push((id, problem));
        }
    }
    if problems.is_empty() { Ok(movie) } else { Err(problems) }
}

fn set_field(movie: &mut Movie, id: FieldId, value: Value, sets: &[MovieSet], now: Timestamp) -> Result<(), Problem> {
    let data = &mut movie.metadata;
    match value {
        Value::Text(text) => match id {
            "title" if text.is_empty() => return Err(crate::app::i18n::t("form.no_title")),
            "title" => data.title = text,
            "original_title" => data.original_title = optional(text),
            "sort_title" => data.sort_title = optional(text),
            "edition" => movie.edition = optional(text).map(Edition::from),
            "year" => data.year = values::year(&text)?,
            "release_date" => data.release_date = values::date(&text)?,
            "runtime" => data.runtime_minutes = values::whole_number(&text, 1..=9999)?,
            "tagline" => data.tagline = optional(text),
            "plot" => data.plot = optional(text),
            "outline" => data.outline = optional(text),
            "certification" => data.certification = values::certification(text, data.certification.as_ref()),
            "top250" => data.top250 = values::whole_number(&text, 1..=250)?,
            "my_rating" => movie.user.rating = values::own_rating(&text)?,
            "note" => movie.user.note = optional(text),
            _ => unreachable!("no text field {id}"),
        },
        Value::List(entries) => match id {
            "genres" => data.genres = entries,
            "tags" => data.tags = entries,
            "countries" => data.countries = entries,
            "studios" => data.studios = entries,
            "languages" => data.spoken_languages = entries,
            _ => {
                let (.., role) = CREW.into_iter().find(|(known, ..)| *known == id).expect("a list of people");
                values::set_names(&mut data.crew, role, entries);
            }
        },
        Value::Rows(rows) => match id {
            "cast" => data.cast = values::cast(rows, &data.cast)?,
            "ids" => data.ids = values::ids(rows)?,
            "ratings" => data.ratings = values::ratings(rows)?,
            "trailers" => data.trailers = values::trailers(rows)?,
            _ => unreachable!("no table {id}"),
        },
        Value::YesNo(watched) => {
            let user = &mut movie.user;
            user.watched = watched;
            user.play_count = if watched { user.play_count.max(1) } else { 0 };
            user.last_played = watched.then_some(now);
        }
        Value::Choice(choice) if id == "set" => {
            let set = choice.map(|index| &sets[index]);
            data.set =
                set.map(|set| SetReference { name: set.name.clone(), plot: set.plot.clone(), ids: set.ids.clone() });
        }
        Value::Choice(choice) => movie.source = choice.map(|index| SOURCES[index]),
    }
    Ok(())
}
