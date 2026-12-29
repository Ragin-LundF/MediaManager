//! What can be done with the selected titles, or about the gap that is shown.

use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, ClipboardItem, Context, Focusable as _, IntoElement, ParentElement as _, Window, div,
};
use mm_app::BulkChange;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;
use mm_domain::library::LibraryKind;

use super::{LibraryView, export};
use crate::app::actions::{Back, Go};
use crate::app::commands::{self, Command};
use crate::app::i18n::{self, number, t, tr};
use crate::app::route::Route;
use crate::app::title::{Gap, Title};
use crate::ui::shell::WIDE;
use crate::ui::versions;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter, toast, toast_problem};

/// What the counter and the menu of a title offer for all selected titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bulk {
    Edit,
    Nfo,
    Rename,
    Artwork,
    Trailers,
    Subtitles,
    Ratings,
    Scan,
    Watched,
    NotWatched,
    Match,
    /// Several movies into one.
    Merge,
    /// Movies of a mixed library are series, or the other way round.
    AreSeries,
    AreMovies,
    Export,
    Hide,
    /// Hidden ones again.
    Show,
}

/// One of them for the selection, from the command palette.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = mediamanager, no_json)]
pub struct RunBulk(pub Bulk);

/// What a button leads to: a page, or work in the background.
#[derive(Debug, Clone)]
enum Step {
    Open(Route),
    Run(Command),
    Merge(Vec<ItemRef>),
    /// The names of the titles, for a shopping list.
    CopyList,
    Export,
}

impl Bulk {
    const MENU: [Self; 12] = [
        Self::Match,
        Self::Edit,
        Self::Nfo,
        Self::Rename,
        Self::Artwork,
        Self::Trailers,
        Self::Subtitles,
        Self::Ratings,
        Self::Watched,
        Self::NotWatched,
        Self::Scan,
        Self::Export,
    ];
    /// Left of the primary action, which is to match.
    const BUTTONS: [Self; 4] = [Self::Edit, Self::Nfo, Self::Rename, Self::Artwork];

    pub(super) fn menu(of_hidden: bool, can_merge: bool, kind: Option<Self>) -> impl Iterator<Item = Self> {
        Self::MENU.into_iter().chain(can_merge.then_some(Self::Merge)).chain(kind).chain([if of_hidden {
            Self::Show
        } else {
            Self::Hide
        }])
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Edit => t("bulk.edit"),
            Self::Nfo => t("bulk.nfo"),
            Self::Rename => t("bulk.rename"),
            Self::Artwork => t("bulk.artwork"),
            Self::Trailers => t("bulk.trailers"),
            Self::Subtitles => t("bulk.subtitles"),
            Self::Ratings => t("bulk.ratings"),
            Self::Scan => t("bulk.scan"),
            Self::Watched => t("bulk.watched"),
            Self::NotWatched => t("bulk.not_watched"),
            Self::Match => t("library.match"),
            Self::Merge => t("bulk.merge"),
            Self::AreSeries => t("kind.series"),
            Self::AreMovies => t("kind.movie"),
            Self::Export => t("bulk.export"),
            Self::Hide => t("bulk.hide"),
            Self::Show => t("bulk.show"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Edit => "pencil",
            Self::Nfo => "file-text",
            Self::Rename => "text-cursor-input",
            Self::Artwork => "image",
            Self::Trailers => "film",
            Self::Subtitles => "captions",
            Self::Ratings => "star",
            Self::Scan => "folder-sync",
            Self::Watched => "eye",
            Self::NotWatched => "eye-off",
            Self::Match => "sleeve",
            Self::Merge | Self::AreSeries | Self::AreMovies => "clapperboard",
            Self::Export => "file-output",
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
        let gap = self.filter.gap.filter(|_| !self.arranged.fitting().is_empty())?;
        let count = number(self.arranged.fitting().len());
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
        self.fitting_titles().filter(|title| self.selection.contains(title.item()))
    }

    /// More at once is hardly meant, and nobody could compare them.
    pub(super) fn can_merge(&self) -> bool {
        (2..=8).contains(&self.selection.len())
            && self.selected_titles().all(|title| matches!(title.item(), ItemRef::Movie(_)))
    }

    pub(super) fn other_kind(&self, cx: &gpui_kit::App) -> Option<Bulk> {
        let items: Vec<ItemRef> = self.selected_titles().map(Title::item).collect();
        let kind = commands::other_kind(self.library, &items, cx)?;
        Some(if kind == LibraryKind::Movies { Bulk::AreMovies } else { Bulk::AreSeries })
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
        } else if let Some(gap) = self.filter.gap.filter(|_| !self.arranged.fitting().is_empty()) {
            self.take(self.fix(gap), window, cx);
        }
    }

    pub(super) fn run_bulk(&self, bulk: Bulk, window: &mut Window, cx: &mut Context<Self>) {
        self.take(self.bulk(bulk), window, cx);
    }

    pub(super) fn bulk_obstacle(&self, bulk: Bulk, cx: &gpui_kit::App) -> Option<&'static str> {
        self.obstacle(&self.bulk(bulk), cx)
    }

    /// For the command palette: how many titles are selected, and what can be done with them.
    pub fn offers(&self, cx: &gpui_kit::App) -> Option<(usize, Vec<Bulk>)> {
        let is_offered = !self.selection.is_empty() && !self.lists_unassigned(cx);
        let of_hidden = self.selected_titles().all(Title::is_hidden);
        is_offered
            .then(|| (self.selection.len(), Bulk::menu(of_hidden, self.can_merge(), self.other_kind(cx)).collect()))
    }

    pub(super) fn run_from_palette(&self, bulk: Bulk, window: &mut Window, cx: &mut Context<Self>) {
        match self.bulk_obstacle(bulk, cx) {
            Some(reason) => toast_problem(reason, window, cx),
            None => self.run_bulk(bulk, window, cx),
        }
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
            Bulk::Trailers => Step::Run(Command::GetTrailers(self.library, items)),
            Bulk::Subtitles => Step::Run(Command::GetSubtitles(self.library, items)),
            Bulk::Ratings => Step::Run(Command::UpdateRatings(self.library, items)),
            Bulk::Scan => Step::Run(Command::ScanTitles(self.library, items)),
            Bulk::Watched => Step::Run(Command::Change(self.library, items, vec![BulkChange::Watched(true)])),
            Bulk::NotWatched => Step::Run(Command::Change(self.library, items, vec![BulkChange::Watched(false)])),
            Bulk::Match => Step::Open(Route::Match(self.library, Some(Arc::from(items)))),
            Bulk::Merge => Step::Merge(items),
            Bulk::AreSeries | Bulk::AreMovies => Step::Run(Command::ChangeKind(self.library, items)),
            Bulk::Export => Step::Export,
            Bulk::Hide => Step::Run(Command::Hide(items, true)),
            Bulk::Show => Step::Run(Command::Hide(items, false)),
        }
    }

    /// The way to close `gap` for all titles shown.
    fn fix(&self, gap: Gap) -> Step {
        let items = || self.fitting_titles().map(Title::item).collect::<Vec<_>>();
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
            Step::Open(_) => commands::read_only(cx),
            Step::CopyList | Step::Export => None,
            Step::Run(command) => commands::obstacle(command, self.library, cx),
            Step::Merge(_) => commands::no_changes(self.library, cx),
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
            Step::Merge(items) => versions::merge_items(self.library, &items, window, cx),
            Step::Export => export::open(&cx.entity(), window, cx),
            Step::CopyList => {
                let lines: Vec<String> = self.fitting_titles().map(missing_line).collect();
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
