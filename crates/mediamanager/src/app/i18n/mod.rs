//! UI texts in English and German. Every feature has its own file in `texts/`; one line holds both languages.

mod format;
mod texts;

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub use format::{clock, date, decimal, language, moment, number, size};

/// Key, English, German.
type Text = (&'static str, &'static str, &'static str);

#[cfg(not(test))]
static GERMAN: AtomicBool = AtomicBool::new(false);

// Tests run side by side, each on a thread of its own.
#[cfg(test)]
thread_local!(static GERMAN: AtomicBool = const { AtomicBool::new(false) });

/// Texts are looked up per frame, so a switch shows as soon as the windows redraw.
pub fn use_german(german: bool) {
    #[cfg(not(test))]
    GERMAN.store(german, Ordering::Relaxed);
    #[cfg(test)]
    GERMAN.with(|is_german| is_german.store(german, Ordering::Relaxed));
}

/// The text of `key` in the current language. An unknown key shows itself; a test finds those.
pub fn t(key: &'static str) -> &'static str {
    static TABLE: LazyLock<HashMap<&str, [&'static str; 2]>> =
        LazyLock::new(|| all().map(|(key, english, german)| (*key, [*english, *german])).collect());
    TABLE.get(key).map_or(key, |texts| texts[usize::from(is_german())])
}

/// [`t`] with `{name}` placeholders filled in.
pub fn tr(key: &'static str, values: &[(&str, &dyn Display)]) -> String {
    values
        .iter()
        .fold(t(key).to_owned(), |text, (name, value)| text.replace(&format!("{{{name}}}"), &value.to_string()))
}

pub fn is_german() -> bool {
    #[cfg(not(test))]
    return GERMAN.load(Ordering::Relaxed);
    #[cfg(test)]
    GERMAN.with(|is_german| is_german.load(Ordering::Relaxed))
}

fn all() -> impl Iterator<Item = &'static Text> {
    texts::ALL.iter().copied().flatten()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn both_languages_have_every_key_once() {
        let mut keys = BTreeSet::new();
        for (key, english, german) in all() {
            assert!(keys.insert(key), "duplicate key {key}");
            assert!(!english.is_empty() && !german.is_empty(), "{key} lacks a language");
        }
    }

    #[test]
    fn both_languages_use_the_same_placeholders() {
        fn placeholders(text: &str) -> BTreeSet<&str> {
            text.split('{').skip(1).filter_map(|part| Some(part.split_once('}')?.0)).collect()
        }
        for (key, english, german) in all() {
            assert_eq!(placeholders(english), placeholders(german), "{key}");
        }
    }

    /// Every string in the sources that looks like the argument of `t` or `tr`, or like a key of a known group, exists.
    #[test]
    fn every_used_key_exists() {
        let mut used = BTreeSet::new();
        let known: BTreeSet<_> = all().map(|(key, ..)| *key).collect();
        let groups: BTreeSet<_> = known.iter().filter_map(|key| Some(key.split_once('.')?.0)).collect();
        collect_used_keys(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &groups, &mut used);
        assert!(used.contains("menu.quit"), "the search finds keys");
        let unknown: Vec<_> = used.iter().filter(|key| !known.contains(key.as_str())).collect();
        assert!(unknown.is_empty(), "unknown keys: {unknown:?}");
    }

    fn collect_used_keys(folder: &Path, groups: &BTreeSet<&str>, used: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !path.ends_with("i18n") {
                    collect_used_keys(&path, groups, used);
                }
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for literal in source.split('"').skip(1) {
                let Some((group, rest)) = literal.split_once('.') else { continue };
                let is_key = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                if groups.contains(group) && rest.split('.').all(is_key) {
                    used.insert(literal.to_owned());
                }
            }
        }
    }
}
