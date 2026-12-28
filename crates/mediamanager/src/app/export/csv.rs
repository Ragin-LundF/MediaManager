//! CSV as in RFC 4180 with quotes where needed, UTF-8. The mark at the start tells Excel that it is UTF-8. The separator is
//! the one that spreadsheets expect: a semicolon when the app speaks German, otherwise a comma. With semicolons, ratings
//! have a decimal comma: such a spreadsheet takes 7.9 for a date.
//!
//! Spreadsheets run a cell that starts with `=`, `+`, `-` or `@` as a formula, and titles come from the internet. A reader
//! with another separator starts cells inside of ours too. So every part of a cell, at its start and after each comma,
//! semicolon, tab and line break, gets an apostrophe in front if such a sign comes first in it; spaces, quotes and
//! apostrophes before the sign do not count. A cell of nothing but letters, digits, spaces, `+`, `-` and `.` only
//! calculates and stays as it is: `-30-`, `+1`.
//!
//! To read a cell back, take one apostrophe away from every part that starts with apostrophes and then, after any spaces
//! and quotes, one of these signs. Nothing is lost.

use mm_app::ListedTitle;
use mm_domain::release::Edition;
use serde::Serialize;

use crate::ui::widgets::media::{hdr_text, resolution_text, source_text};

/// Where a cell may start for a reader with another separator.
const BREAKS: [char; 5] = [',', ';', '\t', '\r', '\n'];

pub fn table(titles: &[ListedTitle], separator: char) -> String {
    let mut out = String::from('\u{feff}');
    // All titles have the same columns.
    let header = columns(&ListedTitle::default(), separator);
    line(&mut out, separator, header.iter().map(|(name, _)| (*name).to_owned()));
    for title in titles {
        line(&mut out, separator, columns(title, separator).into_iter().map(|(_, value)| value));
    }
    out
}

fn columns(title: &ListedTitle, separator: char) -> Vec<(&'static str, String)> {
    fn text(value: Option<impl ToString>) -> String {
        value.map_or_default(|value| value.to_string())
    }
    let decimal = |value: Option<f32>| {
        let value = text(value);
        if separator == ';' { value.replace('.', ",") } else { value }
    };
    let list = |words: &[String]| words.join(" | ");
    let yes_no = |is: bool| if is { "yes" } else { "no" }.to_owned();
    vec![
        ("kind", title.kind.to_owned()),
        ("title", title.title.clone()),
        ("original_title", text(title.original_title.as_ref())),
        ("sort_title", text(title.sort_title.as_ref())),
        ("year", text(title.year)),
        ("edition", text(title.edition.as_ref().map(Edition::as_str))),
        ("set", text(title.set.as_ref())),
        ("genres", list(&title.genres)),
        ("tags", list(&title.tags)),
        ("studios", list(&title.studios)),
        ("countries", list(&title.countries)),
        ("certification", text(title.certification.as_ref())),
        ("rating", decimal(title.rating)),
        ("my_rating", decimal(title.my_rating)),
        ("runtime_minutes", text(title.runtime_minutes)),
        ("watched", yes_no(title.watched)),
        ("status", text(title.status.and_then(word))),
        ("seasons", text(title.seasons)),
        ("episodes", text(title.episodes)),
        ("episodes_watched", text(title.episodes_watched)),
        ("episodes_missing", text(title.episodes_missing)),
        ("resolution", text(title.resolution.map(resolution_text))),
        ("hdr", title.hdr.iter().map(|format| hdr_text(*format)).collect::<Vec<_>>().join(" | ")),
        ("video_codec", text(title.video_codec.as_ref())),
        ("audio_languages", list(&title.audio_languages)),
        ("source", text(title.source.map(source_text))),
        ("size_bytes", text(title.size_bytes)),
        ("added", title.added.clone()),
        ("imdb", text(title.imdb.as_ref())),
        ("tmdb", text(title.tmdb.as_ref())),
        ("tvdb", text(title.tvdb.as_ref())),
        ("path", text(title.path.as_ref().map(|path| path.display().to_string()))),
    ]
}

/// As in the JSON file.
fn word(value: impl Serialize) -> Option<String> {
    serde_json::to_value(value).ok()?.as_str().map(str::to_owned)
}

fn line(out: &mut String, separator: char, cells: impl Iterator<Item = String>) {
    for (index, cell) in cells.enumerate() {
        if index > 0 {
            out.push(separator);
        }
        let cell = guarded(&cell);
        if cell.contains('"') || cell.contains(BREAKS) {
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(&cell);
        }
    }
    out.push_str("\r\n");
}

/// By the rule at the top.
fn guarded(cell: &str) -> String {
    let is_harmless = cell.chars().all(|c| c.is_alphanumeric() || " +-.".contains(c));
    let mut out = String::with_capacity(cell.len());
    for part in cell.split_inclusive(BREAKS) {
        // Parts that look guarded already are guarded once more, so that taking the guard away is always right.
        let start = part.trim_start_matches('\'').trim_start_matches(|c: char| c == '"' || c.is_whitespace());
        if !is_harmless && start.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) {
            out.push('\'');
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::title;
    use super::*;

    const NAMES: [&str; 26] = [
        "Heat",
        "One, Two \"Three\"",
        "Two\nlines; three\r\nlines",
        "-30-",
        "+1",
        "=HYPERLINK(\"http://x\",\"y\")",
        "-2+3+cmd|' /C calc'!A0",
        "'-1+2(",
        "''=x",
        "'Allo",
        " =1+1",
        "Ämter 千と千尋",
        "",
        "a;=1+1",
        "a,=1+1",
        "a\t=1+1",
        "a\n@SUM(A1)",
        "a\r\n=1",
        "a\r＝1",
        "a; '=1",
        "a;\"=1",
        "a;\"\" -1",
        "+1,=2",
        "+1;-2",
        ";",
        "';'=x,'",
    ];

    /// Cells as spreadsheets see them: a quote counts at the start of a cell only.
    fn cells(text: &str, separator: char) -> Vec<Vec<String>> {
        let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
        let mut is_start = true;
        let mut letters = text.strip_prefix('\u{feff}').unwrap().chars().peekable();
        while let Some(letter) = letters.next() {
            let was_start = std::mem::take(&mut is_start);
            match letter {
                '"' if quoted && letters.peek() == Some(&'"') => cell.extend(letters.next()),
                '"' if quoted || was_start => quoted = !quoted,
                _ if quoted => cell.push(letter),
                '\r' if letters.peek() == Some(&'\n') => {}
                '\n' | '\r' => {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                    is_start = true;
                }
                _ if letter == separator => {
                    row.push(std::mem::take(&mut cell));
                    is_start = true;
                }
                _ => cell.push(letter),
            }
        }
        rows
    }

    /// Takes the guards away, by the rule at the top.
    fn unguarded(cell: &str) -> String {
        let parts = cell.split_inclusive([',', ';', '\t', '\r', '\n']);
        let bare = |part: &str| {
            let rest = part.trim_start_matches('\'');
            let sign = rest.trim_start_matches(|c: char| c == '"' || c.is_whitespace()).chars().next();
            let is_guarded = rest.len() < part.len() && sign.is_some_and(|sign| "=+-@＝＋－＠".contains(sign));
            part[usize::from(is_guarded)..].to_owned()
        };
        parts.map(bare).collect()
    }

    #[test]
    fn ratings_have_the_decimal_sign_that_goes_with_the_separator() {
        let rated = ListedTitle { rating: Some(7.9), ..title("Heat") };
        for (separator, rating) in [(',', "7.9"), (';', "7,9")] {
            let rows = cells(&table(std::slice::from_ref(&rated), separator), separator);
            let column = rows[0].iter().position(|name| name == "rating").unwrap();
            assert_eq!(rows[1][column], rating);
        }
    }

    #[test]
    fn every_title_reads_back_as_it_was() {
        for separator in [',', ';'] {
            let rows = cells(&table(&NAMES.map(title), separator), separator);
            assert_eq!(rows.len(), NAMES.len() + 1);
            assert_eq!(rows[0][1], "title");
            for (row, name) in rows[1..].iter().zip(NAMES) {
                assert_eq!((unguarded(&row[1]).as_str(), row.len()), (name, rows[0].len()));
            }
        }
    }

    #[test]
    fn no_cell_is_a_formula_whatever_separator_a_reader_takes() {
        let is_harmless = |cell: &str| cell.chars().all(|c| c.is_alphanumeric() || " +-.".contains(c));
        for (written, read) in [',', ';'].into_iter().flat_map(|written| [',', ';', '\t'].map(|read| (written, read))) {
            let titles = NAMES.map(|name| ListedTitle { original_title: Some(name.to_owned()), ..title(name) });
            for cell in cells(&table(&titles, written), read).iter().flatten() {
                let is_formula = cell.trim_start().starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']);
                assert!(!is_formula || is_harmless(cell), "{written:?} read as {read:?}: {cell:?}");
            }
        }
    }

    #[test]
    fn ordinary_titles_stay_as_they_are() {
        for good in ["-30-", "+1", "- 7.5", "'Allo 'Allo!", "9-5", "a=b", "tt0113277", "Me, Myself; I", "'Tis; 'Twas"] {
            assert_eq!(guarded(good), good);
        }
    }
}
