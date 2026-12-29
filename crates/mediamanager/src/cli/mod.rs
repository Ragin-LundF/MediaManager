//! The app without a window, for scripts and schedules. It does what the pages do, with the same calls of `mm-app`.

mod arguments;
mod run;
#[cfg(test)]
pub mod tests;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use gpui_kit::block_on;
use mm_app::App;
use mm_domain::settings::UiLanguage;

use crate::app::backend::Refused;
use crate::app::i18n::{t, tr};
use crate::app::{backend, log, settings_model};
use arguments::{Call, Request, Wrong, parse};
use run::{Console, End, run};

/// Gives the folder if the window shall show an offline library.
///
/// # Errors
/// The code to end with, when the arguments ask for no window.
pub fn start(arguments: impl IntoIterator<Item = OsString>) -> Result<Option<PathBuf>, ExitCode> {
    let Some(call) = parse(arguments) else { return Ok(None) };
    settings_model::use_language(UiLanguage::System);
    // Whoever reads the output may stop reading; the work goes on.
    let mut output = io::stdout();
    let end = match call {
        Ok(Call::Help) => {
            let _ = writeln!(output, "{}", t("cli.help"));
            End::Fine
        }
        Ok(Call::Version) => {
            let _ = writeln!(output, "MediaManager {}", env!("CARGO_PKG_VERSION"));
            End::Fine
        }
        Ok(Call::Work(request)) => work(&request),
        Ok(Call::Offline(folder)) => return Ok(Some(folder)),
        Err(wrong) => {
            let _ = writeln!(io::stderr(), "{}\n{}", text_of(&wrong), t("cli.see_help"));
            End::Misused
        }
    };
    Err(end.code())
}

fn work(request: &Request) -> End {
    let mut console = Console { output: Box::new(io::stdout()), problems: Box::new(io::stderr()) };
    let folder = match backend::data_folder() {
        Ok(folder) => folder,
        Err(refused) => {
            console.problem(&match refused {
                Refused::Unconfirmed(folder) => tr("cli.unconfirmed", &[("path", &folder.display())]),
                Refused::Foreign(folder) => tr("portable.foreign", &[("path", &folder.display())]),
            });
            return End::Failed;
        }
    };
    log::start(Some(folder.clone()), false);
    let end = match App::open(&folder, &backend::config_folder(&folder)) {
        Ok((app, _)) => {
            if let Err(error) = app.stop_on_signals() {
                tracing::warn!(%error, "a signal ends this call at once");
            }
            if let Ok(settings) = block_on(app.settings()) {
                settings_model::use_language(settings.appearance.language);
            }
            run(&app, request, &mut console)
        }
        Err(error) => {
            console.problem(&backend::error_text(&error));
            if matches!(error, mm_app::Error::InUse) { End::InUse } else { End::Failed }
        }
    };
    log::flush();
    end
}

fn text_of(wrong: &Wrong) -> String {
    match wrong {
        Wrong::Unknown(argument) => tr("cli.unknown", &[("argument", argument)]),
        Wrong::NoCommand => t("cli.no_command").to_owned(),
        Wrong::NoLibrary => t("cli.no_library").to_owned(),
        Wrong::FolderMissing => t("cli.folder_missing").to_owned(),
        Wrong::NameMissing => t("cli.name_missing").to_owned(),
        Wrong::OnlyRenameTrashes => t("cli.only_rename_trashes").to_owned(),
        Wrong::ScanWritesNothing => t("cli.scan_writes_nothing").to_owned(),
    }
}
