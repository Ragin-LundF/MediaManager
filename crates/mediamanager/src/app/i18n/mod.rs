//! UI texts in English and German: one table per language with the same keys.

mod de;
mod en;

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

/// Texts are looked up per frame, so a switch shows as soon as the windows redraw.
pub fn use_german(german: bool) {
    GERMAN.store(german, Ordering::Relaxed);
}

/// The text of `key` in the current language. An unknown key shows itself; a test finds those.
pub fn t(key: &'static str) -> &'static str {
    static TABLES: OnceLock<[HashMap<&str, &str>; 2]> = OnceLock::new();
    let [english, german] =
        TABLES.get_or_init(|| [en::TEXTS.iter().copied().collect(), de::TEXTS.iter().copied().collect()]);
    let table = if GERMAN.load(Ordering::Relaxed) { german } else { english };
    table.get(key).copied().unwrap_or(key)
}

/// [`t`] with `{name}` placeholders filled in.
#[allow(dead_code, reason = "the first text with a placeholder comes with the features")]
pub fn tr(key: &'static str, values: &[(&str, &dyn Display)]) -> String {
    values
        .iter()
        .fold(t(key).to_owned(), |text, (name, value)| text.replace(&format!("{{{name}}}"), &value.to_string()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    fn keys(texts: &[(&'static str, &str)]) -> BTreeSet<&'static str> {
        texts.iter().map(|(key, _)| *key).collect()
    }

    #[test]
    fn both_languages_have_the_same_keys_once() {
        assert_eq!(keys(en::TEXTS), keys(de::TEXTS));
        assert_eq!(keys(en::TEXTS).len(), en::TEXTS.len(), "duplicate English key");
        assert_eq!(keys(de::TEXTS).len(), de::TEXTS.len(), "duplicate German key");
    }

    #[test]
    fn both_languages_use_the_same_placeholders() {
        fn placeholders(text: &str) -> BTreeSet<&str> {
            text.split('{').skip(1).filter_map(|part| Some(part.split_once('}')?.0)).collect()
        }
        let german: HashMap<_, _> = de::TEXTS.iter().copied().collect();
        for (key, english) in en::TEXTS {
            assert_eq!(placeholders(english), placeholders(german[key]), "{key}");
        }
    }

    /// Every `t("…")` and `tr("…")` in the sources names an existing key.
    #[test]
    fn every_used_key_exists() {
        let mut used = BTreeSet::new();
        collect_used_keys(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut used);
        assert!(used.contains("menu.quit"), "the search finds keys");
        let known = keys(en::TEXTS);
        let unknown: Vec<_> = used.iter().filter(|key| !known.contains(key.as_str())).collect();
        assert!(unknown.is_empty(), "unknown keys: {unknown:?}");
    }

    fn collect_used_keys(folder: &Path, used: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_used_keys(&path, used);
            } else if !path.ends_with("i18n/mod.rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for call in ["t(\"", "tr(\""] {
                    for (start, _) in source.match_indices(call) {
                        let inside_a_name =
                            source[..start].ends_with(|before: char| before.is_alphanumeric() || before == '_');
                        if !inside_a_name && let Some(key) = source[start + call.len()..].split('"').next() {
                            used.insert(key.to_owned());
                        }
                    }
                }
            }
        }
    }
}
