//! One show with its seasons and episodes, and editing their data.
//!
//! [`page`] holds the state, [`seasons`] says what stands where, [`shelf`] draws it. The panel at the side is in [`side`], the forms are in [`edit`].

mod acts;
mod bar;
mod edit;
mod navigation;
mod numbers;
mod page;
mod seasons;
mod shelf;
mod side;

use gpui_kit::{App, Hsla};
use mm_domain::ids::LibraryId;
use mm_domain::tv::EpisodeNumber;

pub use edit::page as edit_page;
#[cfg(test)]
pub use numbers::{open_files as open_numbers, open_order};
pub use page::page;

use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::theme::theme;
use seasons::SPECIALS;

fn library_color(library: LibraryId, cx: &App) -> Hsla {
    let name = LibraryData::global(cx).library(library).map_or_default(|library| library.color.clone());
    theme(cx).library_color(&name)
}

/// Whether saving something in this library writes NFO files.
fn writes_nfo(library: LibraryId, cx: &App) -> bool {
    LibraryData::global(cx).library(library).is_some_and(|library| {
        let profile = library.effective_profile(&cx.global::<SettingsModel>().0.default_profile);
        profile.write_nfo && !profile.servers.is_empty()
    })
}

/// "S02E05"
fn code(number: Option<EpisodeNumber>) -> String {
    match number {
        Some(EpisodeNumber { season, episode }) => format!("S{season:02}E{episode:02}"),
        None => t("tv.no_number").to_owned(),
    }
}

/// "Season 3: The Silt". Names that only repeat the number are left out.
fn season_name(number: Option<u32>, title: &str) -> String {
    let name = match number {
        None => t("tv.unnumbered").to_owned(),
        Some(SPECIALS) => return t("tv.specials").to_owned(),
        Some(number) => tr("tv.season", &[("n", &number)]),
    };
    let words: Vec<&str> = title.split_whitespace().collect();
    let repeats = matches!(words[..], [_, last] if last.parse().ok() == number);
    if words.is_empty() || repeats { name } else { format!("{name}: {title}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_season_shows_only_a_name_of_its_own() {
        crate::app::i18n::use_german(false);
        assert_eq!(season_name(Some(3), "Staffel 3"), "Season 3");
        assert_eq!(season_name(Some(3), ""), "Season 3");
        assert_eq!(season_name(Some(3), "The Silt"), "Season 3: The Silt");
        assert_eq!(season_name(Some(3), "Part 4"), "Season 3: Part 4");
        assert_eq!(season_name(Some(0), "Extras"), "Specials");
    }
}
