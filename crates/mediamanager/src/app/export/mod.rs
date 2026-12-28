//! Lists of titles as files for other programs and people. Pure: `mm-app` collects the facts and writes the file.

mod csv;
mod html;

use mm_app::ListedTitle;

use crate::app::i18n::is_german;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Html,
    Csv,
    Json,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Html, Self::Csv, Self::Json];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    /// The content of the file. `heading` only shows in HTML. The language of the app also decides the separator of CSV;
    /// the names in CSV and JSON are the same everywhere. Takes a moment for thousands of titles, so run it on a worker.
    pub fn render(self, heading: &str, titles: &[ListedTitle]) -> serde_json::Result<Vec<u8>> {
        Ok(match self {
            Self::Html => html::page(heading, titles).into_bytes(),
            Self::Csv => csv::table(titles, if is_german() { ';' } else { ',' }).into_bytes(),
            Self::Json => serde_json::to_vec_pretty(titles)?,
        })
    }
}

/// A name for the file that every system takes.
pub fn file_name(heading: &str, format: Format) -> String {
    let name: String =
        heading.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    format!("{}.{}", name.trim().trim_start_matches('.'), format.extension())
}

#[cfg(test)]
mod tests {
    use mm_domain::release::Resolution;

    use super::*;

    pub fn title(name: &str) -> ListedTitle {
        ListedTitle { kind: "movie", title: name.to_owned(), ..ListedTitle::default() }
    }

    #[test]
    fn json_has_stable_names_and_plain_values() {
        let heat = ListedTitle { rating: Some(7.9), resolution: Some(Resolution::P2160), ..title("Heat \"95\"") };
        let json: serde_json::Value = serde_json::from_slice(&Format::Json.render("", &[heat]).unwrap()).unwrap();
        assert_eq!((&json[0]["title"], &json[0]["resolution"]), (&"Heat \"95\"".into(), &"p2160".into()));
        assert!(json[0]["genres"].is_array() && json[0]["year"].is_null(), "every title has every field");
    }

    #[test]
    fn a_library_can_have_any_name() {
        assert_eq!(file_name("Movies 1/2: \"A\"", Format::Csv), "Movies 1-2- -A-.csv");
        assert_eq!(file_name("..x", Format::Html), "x.html");
    }
}
