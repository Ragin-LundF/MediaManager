//! Saves what the settings window changes. App-wide settings go through the `SettingsModel` global, which the backend
//! saves; changes of a library wait in line here, so that quick ones never overwrite each other.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use gpui_kit::{App, BorrowAppContext as _, Global};
use mm_domain::ids::LibraryId;
use mm_domain::library::Library;
use mm_domain::settings::Settings;

use crate::app::backend::{self, Backend, error_text};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;

type Edit = Rc<dyn Fn(&mut Library)>;

struct Waiting {
    library: LibraryId,
    edit: Edit,
    /// Folders or the kind changed, so the library has to be read again.
    scan: bool,
}

#[derive(Default)]
pub struct LibraryEdits {
    waiting: VecDeque<Waiting>,
    is_saving: bool,
    problems: HashMap<LibraryId, String>,
    /// Counts what was saved, so that the window can say so.
    pub saved: usize,
}

impl Global for LibraryEdits {}

pub fn settings(cx: &App) -> &Settings {
    &cx.global::<SettingsModel>().0
}

/// Changes settings that are neither look nor language; those go through `theme::change`.
pub fn change_settings(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    cx.update_global::<SettingsModel, _>(|settings, _| edit(&mut settings.0));
}

/// The library as the user left it, also while that is being saved.
pub fn library(id: LibraryId, cx: &App) -> Option<Library> {
    let mut library = LibraryData::global(cx).library(id)?.clone();
    if let Some(edits) = cx.try_global::<LibraryEdits>() {
        edits.waiting.iter().filter(|waiting| waiting.library == id).for_each(|waiting| (waiting.edit)(&mut library));
    }
    Some(library)
}

/// Why the last change of a library was not saved.
pub fn problem(id: LibraryId, cx: &App) -> Option<&String> {
    cx.try_global::<LibraryEdits>()?.problems.get(&id)
}

pub fn change_library(id: LibraryId, edit: impl Fn(&mut Library) + 'static, cx: &mut App) {
    change(Waiting { library: id, edit: Rc::new(edit), scan: false }, cx);
}

/// Changes the folders or the kind of a library and reads it again.
pub fn change_folders(id: LibraryId, edit: impl Fn(&mut Library) + 'static, cx: &mut App) {
    change(Waiting { library: id, edit: Rc::new(edit), scan: true }, cx);
}

fn change(waiting: Waiting, cx: &mut App) {
    let id = waiting.library;
    cx.default_global::<LibraryEdits>();
    if Backend::app(cx).is_none() {
        // Demo mode has nowhere to save to.
        let mut libraries = LibraryData::global(cx).libraries().to_vec();
        libraries.iter_mut().filter(|library| library.id == id).for_each(|library| (waiting.edit)(library));
        LibraryData::update(cx, |data| data.set_libraries(libraries));
        cx.update_global::<LibraryEdits, _>(|edits, _| edits.saved += 1);
        return;
    }
    let was_saving = cx.update_global::<LibraryEdits, _>(|edits, _| {
        edits.problems.remove(&id);
        edits.waiting.push_back(waiting);
        std::mem::replace(&mut edits.is_saving, true)
    });
    if !was_saving {
        save_all(cx);
    }
}

/// Saves one change after the other, each on top of what is stored by then.
fn save_all(cx: &App) {
    cx.spawn(async move |cx| {
        while let Some((app, library, scan)) = cx.update(next) {
            let id = library.map(|library| (library.id, app.save_library(library)));
            let result = match id {
                Some((id, saving)) => Some((id, saving.await)),
                // Removed meanwhile.
                None => None,
            };
            backend::reload_libraries(&app, cx).await;
            if scan && let Some((id, Ok(_))) = &result {
                app.start_scan(*id);
            }
            cx.update(|cx| {
                cx.update_global::<LibraryEdits, _>(|edits, _| {
                    edits.waiting.pop_front();
                    match result {
                        Some((_, Ok(_))) => edits.saved += 1,
                        Some((id, Err(error))) => {
                            edits.problems.insert(id, error_text(&error));
                        }
                        None => {}
                    }
                });
            });
        }
    })
    .detach();
}

/// The first change in line, made to the stored library. `None` when all is saved.
fn next(cx: &mut App) -> Option<(std::sync::Arc<mm_app::App>, Option<Library>, bool)> {
    let app = Backend::app(cx);
    cx.update_global::<LibraryEdits, _>(|edits, cx| {
        let Some((app, first)) = app.zip(edits.waiting.front()) else {
            edits.is_saving = false;
            return None;
        };
        let mut library = LibraryData::global(cx).library(first.library).cloned();
        if let Some(library) = &mut library {
            (first.edit)(library);
        }
        Some((app, library, first.scan))
    })
}
