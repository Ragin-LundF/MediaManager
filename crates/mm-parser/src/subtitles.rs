//! Language and kind of a subtitle from its name.

use mm_domain::files::SubtitleTags;
use mm_domain::languages::{REGIONAL, to_subtitle_language};

use crate::languages;

const REGIONS: [&str; 9] = ["br", "us", "gb", "at", "ch", "cn", "tw", "hans", "hant"];

/// Reads the tags at the end of a subtitle name without extension: `Movie.de.forced`, `2_English`.
pub fn tags_of(stem: &str) -> SubtitleTags {
    read(stem).0
}

/// Whether this is made of nothing but tags: `de.forced`, but not `Extended.de`.
#[must_use]
pub fn is_subtitle_tags(text: &str) -> bool {
    read(text).1
}

/// The tags, and whether there is nothing in front of them.
fn read(stem: &str) -> (SubtitleTags, bool) {
    let mut tags = SubtitleTags::default();
    // "hi" is Hindi or "hearing impaired"; it depends on whether another language stands next to it.
    let mut has_hi = false;
    let mut region: Option<String> = None;
    let mut is_all = true;
    for word in stem.rsplit(['.', '_', '-', ' ', '(', ')', '[', ']']).filter(|word| !word.is_empty()) {
        let lower = word.to_lowercase();
        match lower.as_str() {
            "forced" | "foreign" => tags.forced = true,
            "sdh" | "cc" => tags.sdh = true,
            "full" | "default" => {}
            "hi" => has_hi = true,
            // `pt-PT`: the region has the name of the language.
            "pt" if region.is_none() && tags.language.as_deref() == Some("pt") => region = Some(lower),
            _ if tags.language.is_some() => {
                is_all = false;
                break;
            }
            _ => match languages::code_of(&lower) {
                Some(code) if is_code_or_name(word) => {
                    tags.language = Some(code.to_owned());
                }
                // The region of `pt-BR` and `zh-Hans`; only once, and only a language may stand before it.
                _ if region.is_none() && REGIONS.contains(&lower.as_str()) => region = Some(lower),
                _ => {
                    is_all = false;
                    break;
                }
            },
        }
    }
    if let Some((language, region)) = tags.language.as_mut().zip(region) {
        let code = to_subtitle_language(&format!("{language}-{region}"));
        if REGIONAL.contains(&code.as_str()) {
            *language = code;
        }
    }
    if has_hi {
        if tags.language.is_some() {
            tags.sdh = true;
        } else {
            tags.language = Some("hi".to_owned());
        }
    }
    (tags, is_all)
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
            ("Heat.pt-BR", Some("pt-BR"), false, false),
            ("Heat.pt-PT.forced", Some("pt-PT"), true, false),
            ("Heat.zh_tw", Some("zh-TW"), false, false),
            ("Heat.zh-Hans", Some("zh-CN"), false, false),
            ("Heat.de-AT", Some("de"), false, false),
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

    #[test]
    fn tells_tags_from_other_words() {
        for (text, is_only) in
            [("pt", true), ("pt-BR.sdh", true), ("en.hi", true), ("Extended.pt", false), ("x", false)]
        {
            assert_eq!(is_subtitle_tags(text), is_only, "{text}");
        }
    }
}
