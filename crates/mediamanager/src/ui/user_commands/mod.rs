//! Programs of the user in menus, the question before they run for the first time, and what they wrote.

mod output;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{App, BorrowAppContext as _, Window, px};
use mm_app::CommandProblem;
use mm_domain::commands::UserCommand;
use mm_domain::ids::{ItemRef, LibraryId};

use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::settings_model::SettingsModel;
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::icon;
pub use output::output_button;

/// Adds the commands of the user, apart from the others.
pub fn fill(menu: PopupMenu, library: LibraryId, items: &[ItemRef], cx: &App) -> PopupMenu {
    let known = &cx.global::<SettingsModel>().0.commands;
    if known.is_empty() {
        return menu;
    }
    known.iter().fold(menu.separator(), |menu, known| {
        let command = Command::RunProgram(library, items.to_vec(), known.clone());
        let obstacle = commands::obstacle(&command, library, cx);
        let label = obstacle.map_or(known.name.clone(), |reason| format!("{} ({reason})", known.name));
        menu.item(
            PopupMenuItem::new(label)
                .icon(icon("terminal", px(16.)))
                .disabled(obstacle.is_some())
                .on_click(move |_, window, cx| commands::run(command.clone(), window, cx)),
        )
    })
}

/// Shows exactly what would run. `then` gets the command once the user has allowed it.
pub fn ask_to_allow(
    command: &UserCommand,
    then: impl Fn(UserCommand, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let command = command.clone();
    confirm(
        tr("command.allow_title", &[("name", &command.name)]),
        what_is_allowed(&command),
        t("command.allow"),
        false,
        move |window, cx| {
            let allowed = UserCommand { is_allowed: true, ..command.clone() };
            cx.update_global::<SettingsModel, _>(|settings, _| {
                // Only what was shown.
                let shown = settings.0.commands.iter_mut().find(|known| **known == command);
                if let Some(known) = shown {
                    known.is_allowed = true;
                }
            });
            then(allowed, window, cx);
        },
        window,
        cx,
    );
}

/// All that the permission counts for.
#[expect(clippy::unnecessary_debug_formatting, reason = "signs that cannot be seen are spelled out")]
fn what_is_allowed(command: &UserCommand) -> String {
    let mut lines = Vec::new();
    if command.after_match {
        lines.push(t("command.allow_after_match").to_owned());
    }
    if command.after_rename {
        lines.push(t("command.allow_after_rename").to_owned());
    }
    // With quotes, and signs that cannot be seen spelled out.
    lines.extend([t("command.allow_text").to_owned(), format!("{:?}", command.program)]);
    lines.extend(command.arguments.iter().map(|argument| format!("{argument:?}")));
    if command.arguments.is_empty() {
        lines.push(t("command.no_arguments").to_owned());
    }
    lines.join("\n")
}

pub fn problem_text(problem: &CommandProblem) -> String {
    match problem {
        CommandProblem::NoProgram => t("command.no_program").to_owned(),
        CommandProblem::UnknownPlaceholder(name) => tr("command.unknown_stand_in", &[("name", name)]),
        CommandProblem::NotAlone(name) => tr("command.not_alone", &[("name", name)]),
        CommandProblem::TitlesAsCode => t("command.titles_as_code").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_says_when_a_command_runs_by_itself() {
        let command = UserCommand { program: "/bin/a".into(), ..UserCommand::default() };
        let (after_match, after_rename) = (t("command.allow_after_match"), t("command.allow_after_rename"));
        let text = what_is_allowed(&command);
        assert!(!text.contains(after_match) && !text.contains(after_rename));
        let text = what_is_allowed(&UserCommand { after_match: true, ..command.clone() });
        assert!(text.contains(after_match) && !text.contains(after_rename));
        let text = what_is_allowed(&UserCommand { after_rename: true, ..command });
        assert!(!text.contains(after_match) && text.contains(after_rename));
    }
}
