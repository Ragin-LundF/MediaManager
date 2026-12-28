//! One page to look at, print or send: everything is in the file, and it loads nothing from anywhere. It says no paths.

use std::fmt::Write as _;

use mm_app::ListedTitle;
use mm_domain::ids::Timestamp;
use time::OffsetDateTime;

use crate::app::i18n::{self, decimal, number, t, tr};
use crate::ui::widgets::media::resolution_text;

const STYLE: &str = include_str!("list.css");

pub fn page(heading: &str, titles: &[ListedTitle]) -> String {
    let shows = titles.iter().filter(|title| title.kind == "show").count();
    let language = if i18n::is_german() { "de" } else { "en" };
    let heading = escape(heading);
    let count = match titles.len() {
        1 => t("export.count_one").to_owned(),
        count => tr("export.count", &[("n", &number(count))]),
    };
    let day = i18n::date(Timestamp(OffsetDateTime::now_utc().unix_timestamp()));
    let length = match shows {
        0 => t("sort.runtime").to_owned(),
        shows if shows == titles.len() => t("library.episodes").to_owned(),
        _ => format!("{} / {}", t("sort.runtime"), t("library.episodes")),
    };
    let columns = [t("sort.title"), t("sort.year"), t("facet.genre"), &length, t("sort.rating")];
    let columns = columns.map(|name| format!("<th scope=\"col\">{}</th>", escape(name))).concat();
    let rows: String = titles.iter().map(row).collect();
    format!(
        "<!DOCTYPE html>\n<html lang=\"{language}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{heading}</title>\n\
         <style>\n{STYLE}</style>\n</head>\n<body>\n<header><h1>{heading}</h1><p>{count} · {day}</p></header>\n\
         <table>\n<thead><tr>{columns}</tr></thead>\n<tbody>\n{rows}</tbody>\n</table>\n</body>\n</html>\n",
    )
}

fn row(title: &ListedTitle) -> String {
    let mut name = format!("<b>{}</b>", escape(&title.title));
    if let Some(edition) = &title.edition {
        let _ = write!(name, " <i>{}</i>", escape(edition.as_str()));
    }
    if let Some(resolution) = title.resolution {
        let _ = write!(name, " <i>{}</i>", resolution_text(resolution));
    }
    if title.watched {
        let _ = write!(name, " <i class=\"seen\">✓ {}</i>", escape(t("facet.is_watched")));
    }
    if let Some(original) = title.original_title.as_ref().filter(|original| **original != title.title) {
        let _ = write!(name, "<small>{}</small>", escape(original));
    }
    let length = match (title.episodes, title.runtime_minutes) {
        (Some(episodes), _) => number(episodes as usize),
        (None, Some(minutes)) => tr("common.duration", &[("h", &(minutes / 60)), ("m", &(minutes % 60))]),
        (None, None) => String::new(),
    };
    format!(
        "<tr><th scope=\"row\">{name}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
        title.year.map_or_default(|year| year.to_string()),
        escape(&title.genres.join(", ")),
        escape(&length),
        title.rating.map_or_default(decimal),
    )
}

/// For text and for attributes in quotes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(letter),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mm_domain::release::Edition;

    use super::super::tests::title;
    use super::*;

    #[test]
    fn nothing_of_a_title_becomes_markup_and_nothing_is_loaded() {
        let bad = "</title><script src=\"http://x\">&'";
        let mut listed = title(bad);
        (listed.original_title, listed.genres) = (Some("<img src=x>".to_owned()), vec!["<b>".to_owned()]);
        listed.edition = Some(Edition::from("<i onclick=x>"));
        listed.path = Some("/Volumes/Private".into());
        let page = page(bad, &[listed]);
        for wrong in ["<script", "<img", "<i onclick", "<link", "url(", "@import", "Private"] {
            assert!(!page.contains(wrong), "{wrong}");
        }
        assert_eq!(page.matches("&lt;/title&gt;&lt;script src=&quot;http://x&quot;&gt;&amp;&#39;").count(), 3);
        assert_eq!(page.matches("</title>").count(), 1);
    }
}
