//! Between a movie and the fields of its form.

use mm_domain::locks::LockableField as Lock;
use mm_domain::metadata::PersonRole;
use mm_domain::movies::{Movie, MovieSet, SetReference};
use mm_domain::release::Edition;

use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::t;
use crate::ui::edit::fields::{
    CAST, IDS, RATINGS, TRAILERS, crew, line, list, long, now, rows, set_user_field, short, user_fields,
};
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::media::{source_text, words::SOURCES};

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
    let set = movie.set_id.and_then(|id| known.sets.iter().position(|set| set.id == id));
    let set_names = known.sets.iter().map(|set| set.name.clone().into()).collect();
    let source = movie.source.and_then(|source| SOURCES.iter().position(|known| *known == source));
    let source_names = SOURCES.iter().map(|source| source_text(*source).into()).collect();

    let title = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)).required("form.no_title"),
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
    let mut people = crew(&CREW, &data.crew);
    people.push(rows("cast", "field.cast", CAST, Lock::Cast, values::cast_rows(&data.cast)));
    let ids = vec![
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
        rows("ratings", "field.ratings", RATINGS, Lock::Ratings, values::rating_rows(&data.ratings)),
        short("top250", "field.top250", Some(Lock::Ratings), data.top250.map(|place| place.to_string())),
        rows("trailers", "field.trailers", TRAILERS, Lock::Trailers, values::trailer_rows(&data.trailers)),
    ];
    vec![
        Group { title: "group.title", fields: title },
        Group { title: "group.description", fields: description },
        Group { title: "group.people", fields: people },
        Group { title: "group.ids", fields: ids },
        Group { title: "group.mine", fields: user_fields(&movie.user) },
    ]
}

pub fn set_field(movie: &mut Movie, id: FieldId, value: Value, sets: &[MovieSet]) -> Result<(), Problem> {
    let Some(value) = set_user_field(&mut movie.user, id, value, now())? else { return Ok(()) };
    let data = &mut movie.metadata;
    match value {
        Value::Text(text) => match id {
            "title" if text.is_empty() => return Err(t("form.no_title")),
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
        Value::Choice(choice) if id == "set" => {
            let set = choice.map(|index| &sets[index]);
            data.set =
                set.map(|set| SetReference { name: set.name.clone(), plot: set.plot.clone(), ids: set.ids.clone() });
        }
        Value::Choice(choice) => movie.source = choice.map(|index| SOURCES[index]),
        Value::YesNo(_) => unreachable!("no switch {id}"),
    }
    Ok(())
}
