//! Dialogs that change which episode a file is: another order for the whole show, or other numbers for some files.

mod files;
mod order;

use gpui_kit::App;
use mm_app::{EpisodeChanges, Result};
use mm_domain::tv::EpisodeNumber;

pub use files::open as open_files;
pub use order::open as open_order;

use super::code;
use crate::app::backend::{code_text, error_text};
use crate::app::edit_values::Problem;
use crate::app::i18n::{t, tr};
use crate::ui::widgets::{problem_anywhere, toast_anywhere};

/// More episodes in one file are a typing mistake.
const MOST_IN_FILE: u32 = 100;

/// Tells what came of it.
fn tell(done: &'static str, answer: &Result<EpisodeChanges>, cx: &mut App) {
    match answer {
        Err(error) => problem_anywhere(error_text(error), cx),
        Ok(changes) => match changes.problems.first() {
            None => toast_anywhere(t(done), cx),
            Some(first) => {
                let values: [(&str, &dyn std::fmt::Display); 2] =
                    [("n", &changes.problems.len()), ("cause", &code_text(first.code))];
                problem_anywhere(tr("form.saved_without_files", &values), cx);
            }
        },
    }
}

/// "S02E05-E07", or "S02E05E09" when some are left out between.
fn range(numbers: &[EpisodeNumber]) -> String {
    let (Some(first), Some(last)) = (numbers.first(), numbers.last()) else { return String::new() };
    let is_row =
        numbers.windows(2).all(|pair| pair[1].season == pair[0].season && pair[1].episode == pair[0].episode + 1);
    if numbers.len() > 1 && is_row {
        return format!("{}-E{:02}", code(Some(*first)), last.episode);
    }
    let more = numbers[1..].iter().map(|number| format!("E{:02}", number.episode));
    code(Some(*first)) + &more.collect::<String>()
}

/// Reads what [`range`] writes, and "2x05".
fn read_range(text: &str) -> std::result::Result<Vec<EpisodeNumber>, Problem> {
    let problem = || t("numbers.bad");
    let text: String = text.to_lowercase().split_whitespace().collect();
    let (season, episodes) = text.trim_start_matches('s').split_once(['e', 'x']).ok_or_else(problem)?;
    let read = |part: &str| part.parse::<u32>().map_err(|_| problem());
    let season = read(season)?;
    let mut numbers = Vec::new();
    for part in episodes.replace("-e", "-").split('e') {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let (first, last) = (read(first)?, read(last)?);
        if last < first || last - first >= MOST_IN_FILE {
            return Err(problem());
        }
        numbers.extend((first..=last).map(|episode| EpisodeNumber { season, episode }));
    }
    numbers.sort_unstable();
    numbers.dedup();
    Ok(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_a_file_are_read_as_they_are_shown() {
        let numbers = |episodes: &[u32]| -> Vec<EpisodeNumber> {
            episodes.iter().map(|episode| EpisodeNumber { season: 2, episode: *episode }).collect()
        };
        for (text, episodes) in
            [("S02E05", &[5][..]), ("S02E05-E07", &[5, 6, 7]), ("S02E05E09", &[5, 9]), ("S02E05-E06", &[5, 6])]
        {
            assert_eq!(read_range(text), Ok(numbers(episodes)));
            assert_eq!(range(&numbers(episodes)), text);
        }
        for text in ["2x05-06", "s2e5e6", " S02 E06 E05 "] {
            assert_eq!(read_range(text), Ok(numbers(&[5, 6])), "{text}");
        }
        for text in ["", "5", "S02", "S02E", "S02E05-", "S02E07-E05", "S02E1-E99999", "-1x2"] {
            assert!(read_range(text).is_err(), "{text}");
        }
    }
}
