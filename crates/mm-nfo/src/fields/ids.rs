use mm_domain::metadata::{ExternalId, Provider};

use crate::links::Subject;
use crate::xml::Element;

/// Elements that hold an id besides `uniqueid`. They are read as a fallback; stale ones are not written again.
pub const OWN: &[&str] = &["id", "ids", "uniqueid", "imdbid", "imdb_id", "imdb", "tmdbid", "tvdbid"];

pub fn read(root: &Element, subject: Subject) -> Vec<ExternalId> {
    let mut ids = Vec::new();
    for element in root.children_named("uniqueid") {
        let value = element.text();
        add(&mut ids, provider(element.attribute("type"), &value, subject), value);
    }
    let is_legacy = ids.is_empty();
    let named = [
        ("imdbid", Provider::Imdb),
        ("imdb_id", Provider::Imdb),
        ("imdb", Provider::Imdb),
        ("tmdbid", Provider::Tmdb),
        ("tvdbid", Provider::Tvdb),
    ];
    for (name, provider) in named {
        add(&mut ids, provider, root.child_text(name).unwrap_or_default());
    }
    if let Some(value) = root.child_text("id")
        && (is_legacy || is_imdb(&value))
    {
        add(&mut ids, provider(None, &value, subject), value);
    }
    // Written by old versions of tinyMediaManager.
    for entry in root.children_named("ids").flat_map(Element::children) {
        if let (Some(key), Some(value)) = (entry.child_text("key"), entry.child_text("value")) {
            add(&mut ids, Provider::from(key), value);
        }
    }
    ids
}

/// Adds an id unless it is empty, zero, or the provider already has one.
pub fn add(ids: &mut Vec<ExternalId>, provider: Provider, value: String) {
    if !value.is_empty() && value != "0" && !ids.iter().any(|id| id.provider == provider) {
        ids.push(ExternalId { provider, value });
    }
}

fn provider(name: Option<&str>, value: &str, subject: Subject) -> Provider {
    match name.unwrap_or("unknown").to_ascii_lowercase().as_str() {
        "themoviedb" => Provider::Tmdb,
        "thetvdb" => Provider::Tvdb,
        "unknown" if is_imdb(value) => Provider::Imdb,
        // Before `uniqueid`, Kodi's own scrapers were TMDB for movies and TheTVDB for series.
        "unknown" if value.bytes().all(|byte| byte.is_ascii_digit()) => match subject {
            Subject::Movie | Subject::MovieSet => Provider::Tmdb,
            Subject::Show | Subject::Season | Subject::Episode => Provider::Tvdb,
            Subject::Music => Provider::from("unknown"),
        },
        _ => Provider::from(name.unwrap_or("unknown")),
    }
}

fn is_imdb(value: &str) -> bool {
    value
        .strip_prefix("tt")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

pub fn find<'a>(ids: &'a [ExternalId], provider: &Provider) -> Option<&'a str> {
    ids.iter().find(|id| id.provider == *provider).map(|id| id.value.as_str())
}

pub fn write_unique_ids(root: &mut Element, ids: &[ExternalId]) {
    let main = [Provider::Imdb, Provider::Tvdb, Provider::Tmdb]
        .iter()
        .find_map(|provider| ids.iter().find(|id| id.provider == *provider))
        .or(ids.first());
    for id in ids {
        let is_main = main.is_some_and(|main| main.provider == id.provider);
        root.push(
            Element::with_text("uniqueid", &id.value)
                .with_attribute("type", id.provider.as_str())
                .with_attribute("default", if is_main { "true" } else { "false" }),
        );
    }
}
