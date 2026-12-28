use std::rc::Rc;

use gpui_kit::App;
use mm_domain::locks::LockableField as Lock;
use mm_domain::metadata::PersonRole;
use mm_domain::tv::{EpisodeOrder, Show, ShowStatus};

use super::super::side::status_text;
use super::{changed_text, picture};
use crate::app::backend;
use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::t;
use crate::ui::edit::fields::{
    CAST, IDS, RATINGS, TRAILERS, apply_changes, crew, known_words, line, list, long, own_rating, rows, short,
};
use crate::ui::edit::{Saved, Setup};
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};

const CREW: [(FieldId, &str, PersonRole); 3] = [
    ("creators", "tv.creators", PersonRole::Creator),
    ("directors", "field.directors", PersonRole::Director),
    ("writers", "field.writers", PersonRole::Writer),
];
const STATUSES: [ShowStatus; 4] =
    [ShowStatus::Continuing, ShowStatus::Ended, ShowStatus::Canceled, ShowStatus::Planned];
const ORDERS: [(EpisodeOrder, &str); 3] = [
    (EpisodeOrder::Aired, "tv.order_aired"),
    (EpisodeOrder::Dvd, "tv.order_dvd"),
    (EpisodeOrder::Absolute, "tv.order_absolute"),
];

pub fn setup(show: Show, cx: &App) -> Setup {
    let library = show.library_id;
    Setup {
        library,
        groups: groups(&show, known_words(library, cx)),
        locked: Some(show.locked.clone()),
        picture: picture(None, 1.5, show.id),
        changed: changed_text(library, cx),
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, _, cx| {
            let mut after = apply_changes(show.clone(), changes, set)?;
            after.locked = locked.unwrap_or(after.locked);
            let saving = backend::save_show(show.clone(), after, cx);
            Ok(cx.spawn(async move |_| Ok(Saved { problems: saving.await?.problems, next: None })))
        }),
    }
}

fn groups(show: &Show, (genres, tags): (Vec<String>, Vec<String>)) -> Vec<Group> {
    let data = &show.metadata;
    let status = data.status.and_then(|status| STATUSES.iter().position(|known| *known == status));
    let statuses = STATUSES.iter().map(|status| status_text(*status).into()).collect();
    let order = ORDERS.iter().position(|(order, _)| *order == show.order);
    let orders = ORDERS.iter().map(|(_, name)| t(name).into()).collect();
    let title = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)).required("form.no_title"),
        line("original_title", "field.original_title", Some(Lock::OriginalTitle), data.original_title.as_deref()),
        line("sort_title", "field.sort_title", Some(Lock::SortTitle), data.sort_title.as_deref()),
        Field::new("order", "tv.order", Kind::Choice(orders), None, Some(Value::Choice(order))).hint("tv.order_hint"),
        Field::new("status", "field.status", Kind::Choice(statuses), Some(Lock::Status), Some(Value::Choice(status))),
        short("year", "field.year", Some(Lock::ReleaseDate), data.year.map(|year| year.to_string())),
        short("first_aired", "tv.first_aired", Some(Lock::ReleaseDate), data.first_aired.map(values::date_text)),
        short("ended", "tv.last_aired", Some(Lock::ReleaseDate), data.ended.map(values::date_text)),
        short("runtime", "field.runtime", Some(Lock::Runtime), data.runtime_minutes.map(|minutes| minutes.to_string())),
    ];
    let certification = data.certification.as_ref().map(|certification| certification.value.clone());
    let description = vec![
        line("tagline", "field.tagline", Some(Lock::Tagline), data.tagline.as_deref()),
        long("plot", "field.plot", Some(Lock::Plot), data.plot.as_deref()),
        long("outline", "field.outline", Some(Lock::Plot), data.outline.as_deref()),
        list("genres", "field.genres", Lock::Genres, &data.genres).suggest(genres),
        list("tags", "field.tags", Lock::Tags, &data.tags).suggest(tags),
        short("certification", "field.certification", Some(Lock::Certification), certification),
        list("countries", "field.countries", Lock::Countries, &data.countries).hint("field.codes"),
        list("studios", "tv.network", Lock::Studios, &data.studios),
    ];
    let mut people = crew(&CREW, &data.crew);
    people.push(rows("cast", "field.cast", CAST, Lock::Cast, values::cast_rows(&data.cast)));
    let ids = vec![
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
        rows("ratings", "field.ratings", RATINGS, Lock::Ratings, values::rating_rows(&data.ratings)),
        rows("trailers", "field.trailers", TRAILERS, Lock::Trailers, values::trailer_rows(&data.trailers)),
    ];
    let mine = vec![own_rating(show.user_rating), long("note", "field.note", None, show.note.as_deref())];
    vec![
        Group { title: "group.title", fields: title },
        Group { title: "group.description", fields: description },
        Group { title: "group.people", fields: people },
        Group { title: "group.ids", fields: ids },
        Group { title: "group.mine", fields: mine },
    ]
}

fn set(show: &mut Show, id: FieldId, value: Value) -> Result<(), Problem> {
    let data = &mut show.metadata;
    match value {
        Value::Text(text) => match id {
            "title" if text.is_empty() => return Err(t("form.no_title")),
            "title" => data.title = text,
            "original_title" => data.original_title = optional(text),
            "sort_title" => data.sort_title = optional(text),
            "year" => data.year = values::year(&text)?,
            "first_aired" => data.first_aired = values::date(&text)?,
            "ended" => data.ended = values::date(&text)?,
            "runtime" => data.runtime_minutes = values::whole_number(&text, 1..=9999)?,
            "tagline" => data.tagline = optional(text),
            "plot" => data.plot = optional(text),
            "outline" => data.outline = optional(text),
            "certification" => data.certification = values::certification(text, data.certification.as_ref()),
            "my_rating" => show.user_rating = values::own_rating(&text)?,
            "note" => show.note = optional(text),
            _ => unreachable!("no text field {id}"),
        },
        Value::List(entries) => match id {
            "genres" => data.genres = entries,
            "tags" => data.tags = entries,
            "countries" => data.countries = entries,
            "studios" => data.studios = entries,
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
        Value::Choice(choice) if id == "order" => show.order = choice.map_or_default(|index| ORDERS[index].0),
        Value::Choice(choice) => data.status = choice.map(|index| STATUSES[index]),
        Value::YesNo(_) => unreachable!("no switch {id}"),
    }
    Ok(())
}
