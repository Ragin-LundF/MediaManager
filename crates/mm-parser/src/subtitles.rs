//! Language and kind of a subtitle from its name.

use mm_domain::files::SubtitleTags;

use crate::languages;

/// Reads the tags at the end of a subtitle name without extension: `Movie.de.forced`, `2_English`.
pub fn tags_of(stem: &str) -> SubtitleTags {
    let mut tags = SubtitleTags::default();
    // "hi" is Hindi or "hearing impaired"; it depends on whether another language stands next to it.
    let mut has_hi = false;
    let mut region = false;
    for word in stem.rsplit(['.', '_', '-', ' ', '(', ')', '[', ']']).filter(|word| !word.is_empty()) {
        let lower = word.to_lowercase();
        match lower.as_str() {
            "forced" | "foreign" => tags.forced = true,
            "sdh" | "cc" => tags.sdh = true,
            "full" | "default" => {}
            "hi" => has_hi = true,
            _ if tags.language.is_some() => break,
            _ => match languages::code_of(&lower) {
                Some(code) if is_code_or_name(word) => {
                    tags.language = Some(code.to_owned());
                }
                // The region of `pt-BR` and `zh-Hans`; only skipped once, and only a language may stand before it.
                _ if !region && matches!(lower.as_str(), "br" | "us" | "gb" | "at" | "ch" | "hans" | "hant") => {
                    region = true;
                }
                _ => break,
            },
        }
    }
    if has_hi {
        if tags.language.is_some() {
            tags.sdh = true;
        } else {
            tags.language = Some("hi".to_owned());
        }
    }
    tags
}

/// "It" and "No" at the end of a title are words, `it` and `IT` are codes.
fn is_code_or_name(word: &str) -> bool {
    word.len() > 2 || !(word.starts_with(char::is_uppercase) && word.ends_with(char::is_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_language_and_kind() {
        let cases = [
            ("Heat (1995).de", Some("de"), false, false),
            ("Heat (1995).ger.forced", Some("de"), true, false),
            ("Heat (1995).forced.en", Some("en"), true, false),
            ("Heat (1995).eng.sdh", Some("en"), false, true),
            ("Heat (1995).en.hi", Some("en"), false, true),
            ("Heat (1995).hi", Some("hi"), false, false),
            ("Heat.pt-BR", Some("pt"), false, false),
            ("2_German", Some("de"), false, false),
            ("Deutsch", Some("de"), false, false),
            ("Heat (1995)", None, false, false),
            ("Let.It", None, false, false),
        ];
        for (stem, language, forced, sdh) in cases {
            let expected = SubtitleTags { language: language.map(str::to_owned), forced, sdh };
            assert_eq!(tags_of(stem), expected, "{stem}");
        }
    }
}
