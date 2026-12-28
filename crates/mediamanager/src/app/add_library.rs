//! Adds a library from a folder: the system asks for the folder, an alert for what is in it. The settings can change the
//! rest later.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, App, AsyncApp, PathPromptOptions, PromptLevel, Window};
use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};

use super::actions::Go;
use super::backend::{self, Backend, error_text};
use super::i18n::{self, t, tr};
use super::library_data::LibraryData;
use super::route::Route;
use crate::ui::widgets::{toast, toast_anywhere};

/// In the order they are given to new libraries.
const COLORS: [&str; 8] = ["red", "teal", "orange", "blue", "green", "violet", "pink", "graphite"];

pub fn start(window: &mut Window, cx: &mut App) {
    if Backend::app(cx).is_none() {
        toast(t("command.demo"), window, cx);
        return;
    }
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        if let Err(error) = add(window, cx).await {
            cx.update(|cx| toast_anywhere(error_text(&error), cx));
        }
    })
    .detach();
}

async fn add(window: AnyWindowHandle, cx: &mut AsyncApp) -> mm_app::Result<()> {
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("add_library.choose").into()),
    };
    let chosen = cx.update(|cx| cx.prompt_for_paths(options)).await;
    // No answer means the same as cancelling.
    let Some(folder) = chosen.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next()) else {
        return Ok(());
    };
    let Some(kind) = ask_kind(&folder, window, cx).await else { return Ok(()) };
    let Some((app, library)) = cx.update(|cx| Some((Backend::app(cx)?, library(folder, kind, cx)))) else {
        return Ok(());
    };
    let id = app.save_library(library).await?;
    app.start_scan(id);
    backend::reload_libraries(&app, cx).await;
    // The window may be closed by now.
    let _ = window.update(cx, |_, window, cx| window.dispatch_action(Box::new(Go(Route::library(id))), cx));
    Ok(())
}

async fn ask_kind(folder: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<LibraryKind> {
    let path = folder.display().to_string();
    let answers = [t("add_library.movies"), t("add_library.series"), t("common.cancel")];
    let answer = window
        .update(cx, |_, window, cx| window.prompt(PromptLevel::Info, t("add_library.kind"), Some(&path), &answers, cx))
        .ok()?;
    match answer.await {
        Ok(0) => Some(LibraryKind::Movies),
        Ok(1) => Some(LibraryKind::Tv),
        _ => None,
    }
}

fn library(folder: PathBuf, kind: LibraryKind, cx: &App) -> Library {
    let known = LibraryData::global(cx).libraries();
    let color = COLORS.iter().find(|color| known.iter().all(|library| library.color != **color));
    let folder_name = folder.file_name().map(|name| name.to_string_lossy().into_owned());
    let name = folder_name.unwrap_or_else(|| tr("add_library.name", &[("n", &(known.len() + 1))]));
    Library {
        id: LibraryId::NEW,
        name,
        kind,
        color: (*color.unwrap_or(&COLORS[known.len() % COLORS.len()])).to_owned(),
        icon: if kind == LibraryKind::Movies { "film" } else { "tv" }.to_owned(),
        roots: vec![LibraryRoot { id: RootId::NEW, path: folder }],
        metadata_language: if i18n::is_german() { "de" } else { "en" }.to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    }
}
