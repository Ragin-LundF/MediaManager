//! The form Trakt wants additions in.

use std::collections::BTreeMap;

use mm_domain::metadata::{ExternalId, Provider};
use serde_json::{Map, Value, json};

use super::{Entry, EntryKind};

/// Entries in one request.
pub const CHUNK: usize = 200;

/// Episodes by season.
type Seasons = BTreeMap<u32, Vec<Value>>;

/// `fields` are what is said about each entry. Episodes are named through their show, so nobody needs their ids; a show
/// with episodes says nothing about itself.
pub fn body<T>(entries: &[Entry<T>], fields: impl Fn(&T) -> Value) -> Value {
    let (mut movies, mut shows) = (Vec::new(), Vec::new());
    let mut episodes: Vec<(&[ExternalId], Seasons)> = Vec::new();
    for entry in entries {
        let mut item = fields(&entry.value);
        let EntryKind::Episode(number) = entry.kind else {
            item["ids"] = ids(&entry.ids, entry.kind);
            if entry.kind == EntryKind::Movie { &mut movies } else { &mut shows }.push(item);
            continue;
        };
        item["number"] = json!(number.episode);
        let index = episodes.iter().position(|(ids, _)| *ids == entry.ids).unwrap_or_else(|| {
            episodes.push((&entry.ids, Seasons::new()));
            episodes.len() - 1
        });
        episodes[index].1.entry(number.season).or_default().push(item);
    }
    shows.extend(episodes.into_iter().map(|(show, seasons)| {
        let seasons = seasons.into_iter().map(|(number, episodes)| json!({ "number": number, "episodes": episodes }));
        json!({ "ids": ids(show, EntryKind::Show), "seasons": seasons.collect::<Vec<_>>() })
    }));
    json!({ "movies": movies, "shows": shows })
}

/// As Trakt wants it; `None` for ids it does not know.
fn id_value(id: &ExternalId, kind: EntryKind) -> Option<Value> {
    match id.provider {
        // Trakt has no such ids for movies, and those of series could mean another title.
        Provider::Tvdb if kind == EntryKind::Movie => None,
        Provider::Imdb => Some(json!(id.value)),
        Provider::Tmdb | Provider::Tvdb | Provider::Trakt => Some(json!(id.value.parse::<u64>().ok()?)),
        _ => None,
    }
}

/// Whether Trakt can find a title by one of these.
pub fn can_find(ids: &[ExternalId], kind: EntryKind) -> bool {
    ids.iter().any(|id| id_value(id, kind).is_some())
}

fn ids(ids: &[ExternalId], kind: EntryKind) -> Value {
    let ids = ids.iter().filter_map(|id| Some((id.provider.as_str().to_owned(), id_value(id, kind)?)));
    Value::Object(ids.collect::<Map<_, _>>())
}

/// Movies, shows and episodes in what Trakt did not find. An unknown episode comes within its show.
pub fn count_unknown(not_found: &Value) -> usize {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let episodes = |seasons: &Value| list(seasons).iter().map(|season| list(&season["episodes"]).len().max(1)).sum();
    let shows = list(&not_found["shows"]);
    let shows: usize = shows.iter().map(|show| Ord::max(episodes(&show["seasons"]), 1)).sum();
    list(&not_found["movies"]).len() + shows + episodes(&not_found["seasons"]) + list(&not_found["episodes"]).len()
}
