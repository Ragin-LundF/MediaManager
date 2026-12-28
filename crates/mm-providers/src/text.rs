//! Small readers for texts and dates in answers.

use time::Date;
use time::macros::format_description;

/// `None` for a missing or blank text.
pub fn filled(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

pub fn date(text: Option<&str>) -> Option<Date> {
    Date::parse(text?, format_description!("[year]-[month]-[day]")).ok()
}

pub fn year(date: Option<Date>) -> Option<u16> {
    date.and_then(|date| u16::try_from(date.year()).ok())
}

/// "Episode 5", "Folge 5" or "Staffel 1": a name that says no more than the number.
#[must_use]
pub fn is_generic_name(name: &str, number: u32) -> bool {
    let mut words = name.split_whitespace();
    let is_word = words.next().is_some_and(|word| word.chars().all(char::is_alphabetic));
    is_word && words.next().is_some_and(|word| word.parse() == Ok(number)) && words.next().is_none()
}

/// Turns the simple HTML of `TVmaze` summaries into plain text; paragraphs become lines.
pub fn plain_text(html: &str) -> String {
    let html = html.replace("</p>", "\n").replace("<br>", "\n").replace("<br />", "\n");
    let mut parts = html.split('<');
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        // Without an end it is a tag that was cut off.
        if let Some((_tag, after)) = part.split_once('>') {
            text.push_str(after);
        }
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(plain_text("<p><b>Dark</b> &amp; cold.</p><p>Is 1 &lt; 2?</p>"), "Dark & cold.\nIs 1 < 2?");
        assert_eq!(plain_text("cut off <b"), "cut off");
        assert_eq!(plain_text("cut <i>off</i> <"), "cut off");
    }

    #[test]
    fn only_names_without_content_are_generic() {
        for generic in ["Episode 5", "Folge 5", "Épisode 5"] {
            assert!(is_generic_name(generic, 5), "{generic}");
        }
        for real in ["Apollo 13", "Chapter 5: The Gunslinger", "Folge", "5", ""] {
            assert!(!is_generic_name(real, 5), "{real}");
        }
    }
}
