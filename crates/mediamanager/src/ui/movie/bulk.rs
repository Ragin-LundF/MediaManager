//! Editing several movies or shows at once.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::{App, IntoElement as _, ParentElement as _, SharedString, Styled as _, Task, Window, div, px};
use mm_app::{BulkChange, WordList};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieSet;

use super::edit::known;
use crate::app::backend::{self, error_text};
use crate::app::commands::{self, Command};
use crate::app::edit_values::{optional, own_rating};
use crate::app::i18n::{number, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::{Title, TitleRow};
use crate::ui::edit::{Saved, Setup, edit_page};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::form::{Field, FieldId, Group, Kind, Value};
use crate::ui::widgets::shelf::poster_or_sleeve;

/// Covers beside the form.
const MOST_COVERS: usize = 12;

/// The words that all chosen titles have. Those that only some have stay, unless the user wants no others.
struct Words {
    list: WordList,
    id: FieldId,
    /// The list of those to remove that only some have.
    gone: FieldId,
    /// The switch that removes all others.
    only: FieldId,
    common: Vec<String>,
}

/// What several movies or shows have in common. All changes become one job.
pub fn page(library: LibraryId, items: &[ItemRef], window: &mut Window, cx: &mut App) -> Page {
    let items = items.to_vec();
    let name = LibraryData::global(cx).library(library).map_or_default(|library| library.name.clone());
    let all = LibraryData::global(cx).shelf(library);
    let all = all.map_or_default(|shelf| shelf.titles.iter().map(Title::item).collect());
    let (sets, studios) = (backend::movie_sets(cx), backend::studios(items.clone(), cx));
    let known_studios = backend::studios(all, cx);
    let load: Task<Result<Setup, SharedString>> = cx.spawn(async move |cx| {
        let text = |error| SharedString::from(error_text(&error));
        let (sets, studios) = (sets.await.map_err(text)?, studios.await.map_err(text)?);
        let known_studios = known_studios.await.map_err(text)?.into_iter().map(|(studio, _)| studio).collect();
        Ok(cx.update(|cx| setup(library, items, sets, studios, known_studios, cx)))
    });
    edit_page(name, load, window, cx)
}

fn setup(
    library: LibraryId,
    items: Vec<ItemRef>,
    sets: Vec<MovieSet>,
    studios: Vec<(String, usize)>,
    known_studios: Vec<String>,
    cx: &App,
) -> Setup {
    let data = LibraryData::global(cx);
    let chosen: HashSet<ItemRef> = items.iter().copied().collect();
    let titles: Vec<Title> = data
        .shelf(library)
        .map_or_default(|shelf| shelf.titles.iter().filter(|title| chosen.contains(&title.item())).cloned().collect());
    let is_movies = data.library(library).is_some_and(|library| library.kind == LibraryKind::Movies);
    let known = known(library, sets, cx);
    let count = titles.len();
    let (common_tags, some_tags) = split(tally(&titles, Title::tags), count);
    let (common_genres, some_genres) = split(tally(&titles, Title::genres), count);
    let (common_studios, some_studios) = split(studios, count);
    let words = [
        Words { list: WordList::Tags, id: "tags", gone: "gone_tags", only: "only_tags", common: common_tags },
        Words { list: WordList::Genres, id: "genres", gone: "gone_genres", only: "only_genres", common: common_genres },
        Words {
            list: WordList::Studios,
            id: "studios",
            gone: "gone_studios",
            only: "only_studios",
            common: common_studios,
        },
    ];
    let [tags, genres, studios] = &words;
    let mut fields = Vec::new();
    for (words, label, gone, only, some, known) in [
        (tags, "field.tags", "bulk_edit.gone_tags", "bulk_edit.only_tags", some_tags, known.tags),
        (genres, "field.genres", "bulk_edit.gone_genres", "bulk_edit.only_genres", some_genres, known.genres),
        (studios, "field.studios", "bulk_edit.gone_studios", "bulk_edit.only_studios", some_studios, known_studios),
    ] {
        let list = Field::new(words.id, label, Kind::List, None, Some(Value::List(words.common.clone())));
        fields.push(list.hint("bulk_edit.words_hint").suggest(known));
        if !some.is_empty() {
            let gone = Field::new(words.gone, gone, Kind::List, None, Some(Value::List(Vec::new())));
            fields.push(gone.hint("bulk_edit.gone_hint").offer(some));
            let only = Field::new(words.only, only, Kind::YesNo, None, Some(Value::YesNo(false)));
            fields.push(only.clears(words.id, clears_text(words.list, count)));
        }
    }
    let certification = same(&titles, |title| title.certification().unwrap_or_default().to_owned()).map(Value::Text);
    fields.push(Field::new("certification", "field.certification", Kind::Short, None, certification));
    let no_certification = Some(Value::YesNo(false));
    fields.push(Field::new("no_certification", "bulk_edit.no_certification", Kind::YesNo, None, no_certification));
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
    fields.push(Field::new("no_rating", "bulk_edit.no_rating", Kind::YesNo, None, Some(Value::YesNo(false))));
    fields.push(Field::new("lock", "bulk_edit.lock", Kind::YesNo, None, None).hint("bulk_edit.lock_hint"));

    let sets = known.sets;
    Setup {
        library,
        groups: vec![Group { title: "bulk_edit.title", fields }],
        locked: None,
        picture: Rc::new(move |width, window, cx| covers(&titles, library, width, window, cx)),
        changed: "bulk_edit.changed",
        saved: "bulk_edit.started",
        count,
        save: Rc::new(move |changes, _, window, cx| {
            let changes = bulk_changes(changes, &words, &sets).map_err(|problem| vec![problem])?;
            let mut question = commands::change_question(&items, cx);
            let cleared = changes.iter().filter_map(|change| match change {
                BulkChange::Replace(list, words) if words.is_empty() => Some(clears_text(*list, count)),
                _ => None,
            });
            let cleared = cleared.collect::<Vec<_>>().join(" ");
            if !cleared.is_empty() {
                question = question.about(cleared);
            }
            let started = commands::start_after(question, Command::Change(library, items.clone(), changes), window, cx);
            Ok(cx.spawn(async move |_| Some(started.await?.map(|()| Saved::default()))))
        }),
    }
}

/// `None` when the titles differ.
fn same<T: PartialEq>(titles: &[Title], value: impl Fn(&Title) -> T) -> Option<T> {
    let mut values = titles.iter().map(value);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

/// How many titles have each word.
fn tally(titles: &[Title], words: impl Fn(&Title) -> &[String]) -> Vec<(String, usize)> {
    let mut counts: HashMap<&String, usize> = HashMap::new();
    for title in titles {
        for word in words(title).iter().collect::<HashSet<_>>() {
            *counts.entry(word).or_default() += 1;
        }
    }
    counts.into_iter().map(|(word, count)| (word.clone(), count)).collect()
}

/// The words that all titles have by name, and the others with the most frequent first.
fn split(mut words: Vec<(String, usize)>, titles: usize) -> (Vec<String>, Vec<String>) {
    words.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let (all, some): (Vec<_>, Vec<_>) = words.into_iter().partition(|(_, count)| *count >= titles);
    let names = |words: Vec<(String, usize)>| words.into_iter().map(|(word, _)| word).collect();
    (names(all), names(some))
}

fn clears_text(list: WordList, titles: usize) -> String {
    let key = match list {
        WordList::Tags => "bulk_edit.clears_tags",
        WordList::Genres => "bulk_edit.clears_genres",
        WordList::Studios => "bulk_edit.clears_studios",
    };
    tr(key, &[("n", &number(titles))])
}

fn bulk_changes(
    changes: Vec<(FieldId, Value)>,
    words: &[Words],
    sets: &[MovieSet],
) -> Result<Vec<BulkChange>, (FieldId, &'static str)> {
    let mut all = Vec::new();
    for Words { list, id, gone, only, common } in words {
        let list_of = |field: &FieldId| {
            changes.iter().find_map(|(changed, value)| match value {
                Value::List(words) if changed == field => Some(words),
                _ => None,
            })
        };
        let wanted = list_of(id).unwrap_or(common);
        if changes.contains(&(*only, Value::YesNo(true))) {
            all.push(BulkChange::Replace(*list, wanted.clone()));
            continue;
        }
        let missing = |words: &[String], from: &[String]| -> Vec<String> {
            words.iter().filter(|word| !from.contains(word)).cloned().collect()
        };
        let (new, mut removed) = (missing(wanted, common), missing(common, wanted));
        removed.extend(list_of(gone).into_iter().flatten().cloned());
        all.extend((!new.is_empty()).then_some(BulkChange::Add(*list, new)));
        all.extend((!removed.is_empty()).then_some(BulkChange::Remove(*list, removed)));
    }
    for (id, value) in changes {
        all.push(match (id, value) {
            ("certification", Value::Text(text)) => BulkChange::Certification(optional(text)),
            ("no_certification", Value::YesNo(_)) => BulkChange::Certification(None),
            ("my_rating", Value::Text(text)) => BulkChange::Rating(own_rating(&text).map_err(|problem| (id, problem))?),
            ("no_rating", Value::YesNo(_)) => BulkChange::Rating(None),
            ("lock", Value::YesNo(on)) => BulkChange::Lock(on),
            ("watched", Value::YesNo(on)) => BulkChange::Watched(on),
            (_, Value::Choice(choice)) => BulkChange::MovieSet(choice.map(|index| sets[index].id)),
            // The words are done.
            _ => continue,
        });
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

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn lists() -> [Words; 2] {
        [
            Words {
                list: WordList::Tags,
                id: "tags",
                gone: "gone_tags",
                only: "only_tags",
                common: words(&["Kids", "Old"]),
            },
            Words {
                list: WordList::Genres,
                id: "genres",
                gone: "gone_genres",
                only: "only_genres",
                common: words(&["Drama"]),
            },
        ]
    }

    #[test]
    fn a_bulk_edit_changes_only_what_was_touched() {
        let sets = crate::app::demo::movie::sets();
        let changes = vec![
            ("tags", Value::List(words(&["Kids", "New"]))),
            ("gone_tags", Value::List(words(&["Rare"]))),
            ("certification", Value::Text("12".to_owned())),
            ("set", Value::Choice(Some(1))),
            ("my_rating", Value::Text("7,5".to_owned())),
        ];
        let expected = [
            BulkChange::Add(WordList::Tags, words(&["New"])),
            BulkChange::Remove(WordList::Tags, words(&["Old", "Rare"])),
            BulkChange::Certification(Some("12".to_owned())),
            BulkChange::MovieSet(Some(MovieSetId(2))),
            BulkChange::Rating(Some(7.5)),
        ];
        assert_eq!(bulk_changes(changes, &lists(), &sets), Ok(expected.into()));
        let cleared = vec![("no_rating", Value::YesNo(true)), ("no_certification", Value::YesNo(true))];
        let expected = [BulkChange::Rating(None), BulkChange::Certification(None)];
        assert_eq!(bulk_changes(cleared, &lists(), &sets), Ok(expected.into()));
        let bad = vec![("my_rating", Value::Text("11".to_owned()))];
        assert_eq!(bulk_changes(bad, &lists(), &sets).unwrap_err().0, "my_rating");
    }

    #[test]
    fn the_switch_leaves_only_the_words_of_the_list() {
        let changes =
            vec![("only_genres", Value::YesNo(true)), ("tags", Value::List(vec![])), ("only_tags", Value::YesNo(true))];
        let expected =
            [BulkChange::Replace(WordList::Tags, vec![]), BulkChange::Replace(WordList::Genres, words(&["Drama"]))];
        assert_eq!(bulk_changes(changes, &lists(), &[]), Ok(expected.into()), "also without a change in the list");
    }
}
