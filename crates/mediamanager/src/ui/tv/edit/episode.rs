use std::rc::Rc;

use gpui_kit::App;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::LibraryId;
use mm_domain::locks::LockableField as Lock;
use mm_domain::metadata::PersonRole;
use mm_domain::tv::{Episode, EpisodeNumber};

use super::super::code;
use super::{changed_text, picture};
use crate::app::backend;
use crate::app::edit_values::{self as values, Problem, optional};
use crate::app::i18n::t;
use crate::ui::edit::fields::{
    CAST, IDS, RATINGS, apply_changes, crew, known_words, line, list, long, now, rows, set_user_field, short,
    user_fields,
};
use crate::ui::edit::{Setup, save_item};
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::media::{image_of, source_text, words::SOURCES};

const CREW: [(FieldId, &str, PersonRole); 2] =
    [("directors", "field.directors", PersonRole::Director), ("writers", "field.writers", PersonRole::Writer)];

pub fn setup(episode: Episode, library: LibraryId, cx: &App) -> Setup {
    let (_, tags) = known_words(library, cx);
    Setup {
        library,
        groups: groups(&episode, tags),
        locked: Some(episode.locked.clone()),
        picture: picture(image_of(&episode.files, ArtworkKind::Thumb), 9. / 16., episode.show_id),
        changed: changed_text(library, cx),
        saved: "form.saved",
        count: 1,
        save: Rc::new(move |changes, locked, window, cx| {
            let mut after = apply_changes(episode.clone(), changes, set)?;
            after.locked = locked.unwrap_or(after.locked);
            let (before, name) = (episode.clone(), after.metadata.title.clone());
            let save = move |files, cx: &mut App| backend::save_episode(before.clone(), after.clone(), files, cx);
            Ok(save_item(&name, save, |_| None, window, cx))
        }),
    }
}

fn groups(episode: &Episode, tags: Vec<String>) -> Vec<Group> {
    let (data, numbers) = (&episode.metadata, &episode.numbers);
    let source = episode.source.and_then(|source| SOURCES.iter().position(|known| *known == source));
    let sources = SOURCES.iter().map(|source| source_text(*source).into()).collect();
    let in_code = |number: Option<EpisodeNumber>| number.map(|number| code(Some(number)));
    let mut title = vec![
        line("title", "field.title", Some(Lock::Title), Some(&data.title)),
        line("original_title", "field.original_title", Some(Lock::OriginalTitle), data.original_title.as_deref()),
        short("aired", "tv.number", None, in_code(numbers.aired)).hint("tv.number_hint"),
        short("dvd", "tv.number_dvd", None, in_code(numbers.dvd)),
        short("absolute", "tv.number_absolute", None, numbers.absolute.map(|number| number.to_string())),
        short("first_aired", "tv.aired", Some(Lock::ReleaseDate), data.first_aired.map(values::date_text)),
        short("runtime", "field.runtime", Some(Lock::Runtime), data.runtime_minutes.map(|minutes| minutes.to_string())),
        Field::new("source", "field.source", Kind::Choice(sources), None, Some(Value::Choice(source))),
    ];
    if numbers.alternative.is_some() {
        title.insert(2, short("alternative", "tv.number_alternative", None, in_code(numbers.alternative)));
    }
    let description = vec![
        long("plot", "field.plot", Some(Lock::Plot), data.plot.as_deref()),
        long("outline", "field.outline", Some(Lock::Plot), data.outline.as_deref()),
        list("tags", "field.tags", Lock::Tags, &data.tags).suggest(tags),
    ];
    let mut people = crew(&CREW, &data.crew);
    people.push(rows("cast", "tv.guests", CAST, Lock::Cast, values::cast_rows(&data.cast)));
    let ids = vec![
        rows("ids", "field.ids", IDS, Lock::ExternalIds, values::id_rows(&data.ids)),
        rows("ratings", "field.ratings", RATINGS, Lock::Ratings, values::rating_rows(&data.ratings)),
    ];
    vec![
        Group { title: "group.title", fields: title },
        Group { title: "group.description", fields: description },
        Group { title: "group.people", fields: people },
        Group { title: "group.ids", fields: ids },
        Group { title: "group.mine", fields: user_fields(&episode.user) },
    ]
}

fn set(episode: &mut Episode, id: FieldId, value: Value) -> Result<(), Problem> {
    let Some(value) = set_user_field(&mut episode.user, id, value, now())? else { return Ok(()) };
    let (data, numbers) = (&mut episode.metadata, &mut episode.numbers);
    match value {
        Value::Text(text) => match id {
            "title" => data.title = text,
            "original_title" => data.original_title = optional(text),
            "aired" => numbers.aired = number(&text)?,
            "alternative" => numbers.alternative = number(&text)?,
            "dvd" => numbers.dvd = number(&text)?,
            "absolute" => numbers.absolute = values::whole_number(&text, 0..=99_999)?,
            "first_aired" => data.first_aired = values::date(&text)?,
            "runtime" => data.runtime_minutes = values::whole_number(&text, 1..=9999)?,
            "plot" => data.plot = optional(text),
            "outline" => data.outline = optional(text),
            _ => unreachable!("no text field {id}"),
        },
        Value::List(tags) if id == "tags" => data.tags = tags,
        Value::List(people) => {
            let (.., role) = CREW.into_iter().find(|(known, ..)| *known == id).expect("a list of people");
            values::set_names(&mut data.crew, role, people);
        }
        Value::Rows(rows) => match id {
            "cast" => data.cast = values::cast(rows, &data.cast)?,
            "ids" => data.ids = values::ids(rows)?,
            "ratings" => data.ratings = values::ratings(rows)?,
            _ => unreachable!("no table {id}"),
        },
        Value::Choice(choice) => episode.source = choice.map(|index| SOURCES[index]),
        Value::YesNo(_) => unreachable!("no switch {id}"),
    }
    Ok(())
}

/// "S02E05" or "2x05". Empty for no number.
fn number(text: &str) -> Result<Option<EpisodeNumber>, Problem> {
    if text.is_empty() {
        return Ok(None);
    }
    let problem = || t("tv.bad_number");
    let text = text.to_ascii_lowercase();
    let (season, episode) = text.trim_start_matches('s').split_once(['e', 'x']).ok_or_else(problem)?;
    let read = |part: &str| part.trim().parse().map_err(|_| problem());
    Ok(Some(EpisodeNumber { season: read(season)?, episode: read(episode)? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_has_a_season_and_an_episode() {
        let expected = Some(EpisodeNumber { season: 2, episode: 5 });
        for text in ["S02E05", "s2e5", "2x05", "S02 E05"] {
            assert_eq!(number(text), Ok(expected), "{text}");
        }
        assert_eq!(number(""), Ok(None));
        for text in ["5", "S02", "S02E", "S02E05E06", "-1x2"] {
            assert!(number(text).is_err(), "{text}");
        }
    }
}
