//! What can be done about an episode without a file.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, Styled as _, Window, px,
};
use mm_domain::ids::EpisodeId;
use mm_domain::rows::EpisodeRow;

use super::super::code;
use super::super::page::{ShowPage, Shown};
use super::super::seasons::State;
use crate::app::backend::{self, code_text, error_text};
use crate::app::commands;
use crate::app::i18n::{t, tr};
use crate::ui::confirm::{Question, ask};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{problem_anywhere, toast_anywhere};

type NamedFile = (EpisodeId, String);

/// Files of the same season to choose from: the ones with the nearest numbers.
const MOST_OF_SEASON: usize = 12;

impl ShowPage {
    /// Give it a file, or say that it is not wanted.
    pub(super) fn fill_hole(
        &self,
        shown: &Shown,
        row: &EpisodeRow,
        state: State,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let id = row.id;
        let obstacle = commands::no_changes(shown.library, cx);
        let collect = |key: &'static str, not_collecting| {
            PushButton::new("collect", t(key))
                .hint(obstacle)
                .on_click(move |_, _, cx| commands::set_not_collecting(vec![id], not_collecting, cx))
                .into_any_element()
        };
        match state {
            State::Unwanted => vec![collect("tv.collect", false)],
            State::Missing | State::Later => {
                self.assign(row, obstacle, cx).into_iter().chain([collect("tv.not_collecting", true)]).collect()
            }
            State::Present | State::Gone => Vec::new(),
        }
    }

    /// `None` when no file could be this episode.
    fn assign(&self, hole: &EpisodeRow, obstacle: Option<&'static str>, cx: &App) -> Option<AnyElement> {
        let (unnumbered, of_season) = self.files_for(hole);
        if unnumbered.is_empty() && of_season.is_empty() {
            return None;
        }
        let id = hole.id;
        let theme = theme(cx);
        let mut button = Button::new("assign")
            .debug_selector(|| "assign".into())
            .small()
            .h(px(32.))
            .text_size(theme.text.body)
            .rounded(theme.radius_control)
            .font_weight(FontWeight::SEMIBOLD)
            .label(t("tv.assign"))
            .dropdown_caret(true);
        if let Some(reason) = obstacle {
            button = button.tooltip(reason);
        }
        let menu = button.dropdown_menu(move |menu, _, _| {
            let entry = |(from, name): &NamedFile| {
                let from = *from;
                PopupMenuItem::new(name.clone())
                    .disabled(obstacle.is_some())
                    .on_click(move |_, window, cx| assign(id, from, window, cx))
            };
            let menu = unnumbered.iter().fold(menu, |menu, file| menu.item(entry(file)));
            let menu = if unnumbered.is_empty() || of_season.is_empty() { menu } else { menu.separator() };
            of_season.iter().fold(menu, |menu, file| menu.item(entry(file)))
        });
        Some(menu.into_any_element())
    }

    /// The files without a number, and those of the season. A file with several episodes stays with them.
    fn files_for(&self, hole: &EpisodeRow) -> (Vec<NamedFile>, Vec<NamedFile>) {
        let single = (0..self.seasons.blocks.len()).filter_map(|block| match self.seasons.rows(block) {
            [row] if row.has_video() => Some(row),
            _ => None,
        });
        let (mut unnumbered, mut of_season) = (Vec::new(), Vec::new());
        for row in single {
            match (row.number, hole.number) {
                (None, _) => unnumbered.push(row),
                (Some(number), Some(wanted)) if number.season == wanted.season => {
                    of_season.push((number.episode.abs_diff(wanted.episode), row));
                }
                _ => {}
            }
        }
        of_season.sort_by_key(|(distance, _)| *distance);
        of_season.truncate(MOST_OF_SEASON);
        of_season.sort_by_key(|(_, row)| row.number);
        let named = |row: &EpisodeRow| {
            let title = if row.title.is_empty() { t("tv.no_title") } else { &row.title };
            (row.id, format!("{} {title}", code(row.number)))
        };
        (unnumbered.into_iter().map(named).collect(), of_season.into_iter().map(|(_, row)| named(row)).collect())
    }
}

fn assign(hole: EpisodeId, from: EpisodeId, window: &Window, cx: &App) {
    let question = Question::new(t("confirm.assign")).can_keep_files();
    let assign = move |files, cx: &mut App| backend::assign_episode(hole, from, files, cx);
    let assigned = ask(question, assign, window, cx);
    cx.spawn(async move |cx| {
        let Some(assigned) = assigned.await else { return };
        cx.update(|cx| match assigned {
            Err(error) => problem_anywhere(error_text(&error), cx),
            Ok(problems) => match problems.first() {
                None => toast_anywhere(t("tv.assigned"), cx),
                Some(first) => {
                    let values: [(&str, &dyn std::fmt::Display); 2] =
                        [("n", &problems.len()), ("cause", &code_text(first.code))];
                    problem_anywhere(tr("form.saved_without_files", &values), cx);
                }
            },
        });
    })
    .detach();
}
