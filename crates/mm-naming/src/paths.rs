//! Comparing names the way the strictest file system does: without regard to case and Unicode form.

use std::path::{Component, Path};

use unicode_normalization::UnicodeNormalization;

/// Equal for names that cannot exist side by side on macOS or Windows.
pub fn fold(name: &str) -> String {
    name.nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// Folds a path; `/` separates folders on every system.
#[must_use]
pub fn path_key(path: &Path) -> String {
    fold(&slashed(path))
}

pub fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    parts.join("/")
}

/// Whether both are spelled alike. Some volumes return "ü" in another Unicode form than it was written.
pub fn is_same_spelling(left: &Path, right: &Path) -> bool {
    left == right || slashed(left).nfc().eq(slashed(right).nfc())
}

pub fn is_inside_root(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|part| matches!(part, Component::Normal(_)))
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Name without extension.
pub fn stem(file_name: &str) -> &str {
    split_extension(file_name).0
}

pub fn split_extension(file_name: &str) -> (&str, &str) {
    match file_name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, extension),
        _ => (file_name, ""),
    }
}

/// What follows `base` in the name of a file that belongs to it: `.de.srt` for `Heat (1995).de.srt`.
pub fn strip_base<'a>(name: &'a str, base: &str) -> Option<&'a str> {
    let rest = if let Some(rest) = name.strip_prefix(base) {
        rest
    } else {
        let base = fold(base);
        if !fold(name).starts_with(&base) {
            return None;
        }
        let mut ends = name.char_indices().map(|(index, _)| index).chain([name.len()]);
        // The last match takes the accents of a decomposed letter along.
        let end = ends.rfind(|end| fold(&name[..*end]) == base)?;
        &name[end..]
    };
    (!base.is_empty() && !rest.starts_with(char::is_alphanumeric)).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_belongs_to_a_base_in_any_spelling() {
        assert_eq!(strip_base("Heat (1995).de.srt", "Heat (1995)"), Some(".de.srt"));
        assert_eq!(strip_base("HEAT-poster.jpg", "heat"), Some("-poster.jpg"));
        assert_eq!(strip_base("Mu\u{308}-poster.jpg", "Mü"), Some("-poster.jpg"));
        assert_eq!(strip_base("Heater.jpg", "Heat"), None);
        assert_eq!(strip_base("Heat.jpg", ""), None);
    }
}
