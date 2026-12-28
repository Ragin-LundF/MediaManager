//! What can be done with the selected titles, or about the gap that is shown.

use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, ClipboardItem, Context, Focusable as _, IntoElement, ParentElement as _, Window, div};
use mm_app::BulkChange;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;

use super::LibraryView;
use crate::app::actions::{Back, Go};
use crate::app::commands::{self, Command};
use crate::app::i18n::{self, number, t, tr};
use crate::app::route::Route;
use crate::app::title::{Gap, Title};
use crate::ui::shell::WIDE;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter, toast};

/// What the counter and the menu of a title offer for all selected titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bulk {
    Edit,
    Nfo,
    Rename,
    Artwork,
    Watched,
    NotWatched,
    Match,
    Hide,
    /// Hidden ones again.
    Show,
}

/// What a button leads to: a page, or work in the background.
#[derive(Debug, Clone)]
enum Step {
    Open(Route),
    Run(Command),
    /// The names of the titles, for a shopping list.
    CopyList,
}

impl Bulk {
    const MENU: [Self; 7] =
        [Self::Match, Self::Edit, Self::Nfo, Self::Rename, Self::Artwork, Self::Watched, Self::NotWatched];
    /// Left of the primary action, which is to match.
    const BUTTONS: [Self; 4] = [Self::Edit, Self::Nfo, Self::Rename, Self::Artwork];

    pub(super) fn menu(of_hidden: bool) -> impl Iterator<Item = Self> {
        Self::MENU.into_iter().chain([if of_hidden { Self::Show } else { Self::Hide }])
    }

    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Edit => t("bulk.edit"),
            Self::Nfo => t("bulk.nfo"),
            Self::Rename => t("bulk.rename"),
            Self::Artwork => t("bulk.artwork"),
            Self::Watched => t("bulk.watched"),
            Self::NotWatched => t("bulk.not_watched"),
            Self::Match => t("library.match"),
            Self::Hide => t("bulk.hide"),
            Self::Show => t("bulk.show"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Edit => "pencil",
            Self::Nfo => "file-text",
            Self::Rename => "text-cursor-input",
            Self::Artwork => "image",
            Self::Watched => "eye",
            Self::NotWatched => "eye-off",
            Self::Match => "sleeve",
            Self::Hide => "archive",
            Self::Show => "archive-restore",
        }
    }
}

impl LibraryView {
    /// Nothing selected and no gap: no bar.
    pub(super) fn bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.selection.is_empty() {
            return Some(div().child(self.selection_bar(window, cx)));
        }
        let gap = self.filter.gap.filter(|_| !self.arranged.shown.is_empty())?;
        let count = number(self.arranged.shown.len());
        let (sentence, button) = fix_keys(gap);
        let hint = self.obstacle(&self.fix(gap), cx);
        Some(div().child(counter(
            &tr(sentence, &[("n", &count)]),
            vec![primary(tr(button, &[("n", &count)]), hint, cx)],
            cx,
        )))
    }

    fn selection_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wide = window.viewport_size().width >= gpui_kit::px(WIDE);
        let mut text = match self.selection.len() {
            1 => t("library.selected_one").to_owned(),
            count => tr("library.selected", &[("n", &number(count))]),
        };
        let size: u64 = self.selected_titles().filter_map(Title::size).sum();
        if size > 0 && wide {
            text = format!("{text}, {}", i18n::size(size));
        }
        let mut buttons = vec![
            PushButton::new("clear", t("library.clear"))
                .quiet()
                .key("esc")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx))
                .into_any_element(),
        ];
        buttons.extend(Bulk::BUTTONS.into_iter().map(|bulk| {
            PushButton::new(bulk.icon(), bulk.text())
                .when(wide, |button| button.with_icon(bulk.icon()))
                .hint(self.bulk_obstacle(bulk, cx))
                .on_click(cx.listener(move |view, _, window, cx| view.run_bulk(bulk, window, cx)))
                .into_any_element()
        }));
        buttons.push(primary(t("library.match").to_owned(), self.bulk_obstacle(Bulk::Match, cx), cx));
        counter(&text, buttons, cx)
    }

    pub(super) fn selected_titles(&self) -> impl Iterator<Item = &Title> {
        self.shown_titles().filter(|title| self.selection.contains(title.item()))
    }

    pub(super) fn primary(&self, window: &mut Window, cx: &mut Context<Self>) {
        // On a button, Enter belongs to the button.
        if self.focus.is_focused(window) || self.titles_focus.is_focused(window) {
            self.act(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn act(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            self.run_bulk(Bulk::Match, window, cx);
        } else if let Some(gap) = self.filter.gap.filter(|_| !self.arranged.shown.is_empty()) {
            self.take(self.fix(gap), window, cx);
        }
    }

    pub(super) fn run_bulk(&self, bulk: Bulk, window: &mut Window, cx: &mut Context<Self>) {
        self.take(self.bulk(bulk), window, cx);
    }

    pub(super) fn bulk_obstacle(&self, bulk: Bulk, cx: &gpui_kit::App) -> Option<&'static str> {
        self.obstacle(&self.bulk(bulk), cx)
    }

    fn bulk(&self, bulk: Bulk) -> Step {
        let items: Vec<ItemRef> = self.selected_titles().map(Title::item).collect();
        match bulk {
            Bulk::Edit => match items[..] {
                [item] => Step::Open(Route::Edit(item)),
                _ => Step::Open(Route::EditMany(self.library, Arc::from(items))),
            },
            Bulk::Nfo => Step::Run(Command::WriteNfo(self.library, items)),
            Bulk::Rename => Step::Open(Route::Rename(self.library, Some(Arc::from(items)))),
            Bulk::Artwork => Step::Run(Command::GetArtwork(self.library, items, None)),
            Bulk::Watched => Step::Run(Command::Change(self.library, items, BulkChange::Watched(true))),
            Bulk::NotWatched => Step::Run(Command::Change(self.library, items, BulkChange::Watched(false))),
            Bulk::Match => Step::Open(Route::Match(self.library, Some(Arc::from(items)))),
            Bulk::Hide => Step::Run(Command::Hide(items, true)),
            Bulk::Show => Step::Run(Command::Hide(items, false)),
        }
    }

    /// The way to close `gap` for all titles shown.
    fn fix(&self, gap: Gap) -> Step {
        let items = || self.shown_titles().map(Title::item).collect::<Vec<_>>();
        match gap {
            Gap::Match => Step::Open(Route::Match(self.library, Some(Arc::from(items())))),
            Gap::Name => Step::Open(Route::Rename(self.library, Some(Arc::from(items())))),
            Gap::Poster => Step::Run(Command::GetArtwork(self.library, items(), Some(ArtworkKind::Poster))),
            Gap::Backdrop => Step::Run(Command::GetArtwork(self.library, items(), Some(ArtworkKind::Fanart))),
            Gap::Nfo => Step::Run(Command::WriteNfo(self.library, items())),
            Gap::Episodes => Step::CopyList,
        }
    }

    fn obstacle(&self, step: &Step, cx: &gpui_kit::App) -> Option<&'static str> {
        match step {
            Step::Open(_) | Step::CopyList => None,
            Step::Run(command) => commands::obstacle(command, self.library, cx),
        }
    }

    fn take(&self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if self.obstacle(&step, cx).is_some() {
            return;
        }
        match step {
            Step::Open(route) => {
                // From the page, because a menu that closes may still have the focus.
                self.focus_handle(cx).dispatch_action(&Go(route), window, cx);
            }
            Step::Run(command) => commands::run(command, window, cx),
            Step::CopyList => {
                let lines: Vec<String> = self.shown_titles().map(missing_line).collect();
                cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
                toast(t("fix.copied"), window, cx);
            }
        }
    }
}

fn missing_line(title: &Title) -> String {
    let year = title.year().map_or_else(String::new, |year| format!(" ({year})"));
    let missing = match title.missing_episodes() {
        1 => t("fix.missing_one").to_owned(),
        count => tr("fix.missing", &[("n", &count)]),
    };
    format!("{}{year}: {missing}", title.name())
}

fn primary(label: String, hint: Option<&'static str>, cx: &mut Context<LibraryView>) -> AnyElement {
    PushButton::new("primary", label)
        .primary()
        .large()
        .key("⏎")
        .hint(hint)
        .on_click(cx.listener(|view, _, window, cx| view.act(window, cx)))
        .into_any_element()
}

/// The sentence and the button for a gap.
fn fix_keys(gap: Gap) -> (&'static str, &'static str) {
    match gap {
        Gap::Match => ("fix.match", "fix.match_do"),
        Gap::Poster => ("fix.poster", "fix.poster_do"),
        Gap::Nfo => ("fix.nfo", "fix.nfo_do"),
        Gap::Name => ("fix.name", "fix.name_do"),
        Gap::Backdrop => ("fix.backdrop", "fix.backdrop_do"),
        Gap::Episodes => ("fix.episodes", "fix.episodes_do"),
    }
}
