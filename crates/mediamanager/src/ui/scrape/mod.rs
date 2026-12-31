//! Matching files that nobody recognised yet: one after the other, each with its likeliest titles.
//!
//! [`queue`] decides what comes next, [`answers`] asks the sources, [`search`] is for what the
//! user looks for instead, [`saving`] saves, the rest draws.

mod answers;
mod candidates;
mod edition;
mod file;
mod flight;
mod frame;
mod options;
mod page;
mod progress;
mod queue;
mod saving;
mod search;
mod shelf;
pub mod trouble;

use std::sync::Arc;

use gpui_kit::{Action, App, AppContext as _, Global, KeyBinding, Window, actions};
use mm_domain::ids::{ItemRef, LibraryId};

use crate::ui::shell::Page;

actions!(
    matching,
    [
        /// Comes back to it later.
        Skip,
        /// Never asks again.
        NoTitle,
        UndoLast,
        FocusSearch,
        LeaveSearch,
        MatchAll
    ]
);

/// Takes a suggestion, counted from 0.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = matching, no_json)]
pub struct Take(pub usize);

/// The keys are known to this app already.
struct Keys;

impl Global for Keys {}

/// For the given titles, or for all that need it. Titles with a match can be matched again.
pub fn page(library: LibraryId, titles: Option<&[ItemRef]>, window: &mut Window, cx: &mut App) -> Page {
    bind_keys(cx);
    let titles = titles.map(Arc::from);
    let view = cx.new(|cx| page::MatchPage::new(library, titles, window, cx));
    Page::new(&view, cx)
}

const MATCH: Option<&str> = Some("Match && !Input");

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Keys>() {
        return;
    }
    cx.set_global(Keys);
    let digits = ["1", "2", "3", "4", "5"].into_iter().enumerate();
    cx.bind_keys(digits.map(|(place, key)| KeyBinding::new(key, Take(place), MATCH)));
    cx.bind_keys([
        KeyBinding::new("s", Skip, MATCH),
        KeyBinding::new("n", NoTitle, MATCH),
        KeyBinding::new("z", UndoLast, MATCH),
        KeyBinding::new("cmd-z", UndoLast, MATCH),
        KeyBinding::new("/", FocusSearch, MATCH),
        KeyBinding::new("escape", LeaveSearch, Some("Match > Input")),
        KeyBinding::new("shift-enter", MatchAll, MATCH),
    ]);
}
