//! What can be done with a show, a season or some episodes. Bars and menus offer the same.

use std::sync::Arc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::{App, ElementId, FocusHandle, IntoElement, Styled as _, Window, px};
use mm_app::BulkChange;
use mm_domain::ids::{ItemRef, LibraryId, ShowId};

use super::numbers;
use crate::app::actions::{Back, Go};
use crate::app::commands::{self, Command};
use crate::app::i18n::{number, t, tr};
use crate::app::route::Route;
use crate::ui::confirm::Question;
use crate::ui::extras;
use crate::ui::theme::theme;
use crate::ui::user_commands;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::{ask_to_remove, confirm};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// One item only.
    Edit,
    Match,
    /// Shows only.
    Order,
    /// Episodes only.
    Numbers,
    Nfo,
    Rename,
    Artwork,
    /// Of a show: one of its trailers.
    Trailer,
    /// The missing ones.
    Subtitles,
    /// Of the first item, an episode: one of those that there are.
    Subtitle,
    Ratings,
    /// Whether the end of a video is missing.
    Check,
    /// Shows only.
    Scan,
    Watched,
    NotWatched,
    Lock,
    Unlock,
    /// Shows of mixed libraries only.
    IsMovie,
    /// Movies and shows only.
    Hide,
    Show,
    Remove,
    Trash,
}

/// The items an act changes, all of one library.
#[derive(Clone)]
pub struct Target {
    pub library: LibraryId,
    pub items: Vec<ItemRef>,
    pub name: String,
    /// The page: a menu that closes may still have the focus.
    pub focus: FocusHandle,
}

enum Step {
    Open(Route),
    Run(Command),
    PickTrailer(ItemRef),
    PickSubtitle(ItemRef),
    Order(ShowId),
    Numbers,
}

impl Act {
    pub fn text(self) -> &'static str {
        t(match self {
            Self::Edit => "bulk.edit",
            Self::Match => "movie.match_again",
            Self::Order => "order.open",
            Self::Numbers => "numbers.open",
            Self::Nfo => "bulk.nfo",
            Self::Rename => "bulk.rename",
            Self::Artwork => "bulk.artwork",
            Self::Trailer => "trailer.pick",
            Self::Subtitles => "bulk.subtitles",
            Self::Subtitle => "subtitle.pick",
            Self::Ratings => "bulk.ratings",
            Self::Check => "bulk.check",
            Self::Scan => "bulk.scan",
            Self::Watched => "bulk.watched",
            Self::NotWatched => "bulk.not_watched",
            Self::Lock => "tv.lock",
            Self::Unlock => "tv.unlock",
            Self::IsMovie => "kind.movie",
            Self::Hide => "bulk.hide",
            Self::Show => "bulk.show",
            Self::Remove => "movie.remove",
            Self::Trash => "movie.trash",
        })
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Edit => "pencil",
            Self::Match => "refresh-cw",
            Self::Order => "list-ordered",
            Self::Numbers => "hash",
            Self::Nfo => "file-text",
            Self::Rename => "text-cursor-input",
            Self::Artwork => "image",
            Self::Trailer => "film",
            Self::Subtitles | Self::Subtitle => "captions",
            Self::Ratings => "star",
            Self::Check => "scan-search",
            Self::Scan => "folder-sync",
            Self::Watched => "eye",
            Self::NotWatched => "eye-off",
            Self::Lock => "lock",
            Self::Unlock => "lock-open",
            Self::IsMovie => "clapperboard",
            Self::Hide => "archive",
            Self::Show => "archive-restore",
            Self::Remove => "x",
            Self::Trash => "trash",
        }
    }

    pub fn watch(watched: bool) -> Self {
        if watched { Self::Watched } else { Self::NotWatched }
    }

    pub fn lock(locked: bool) -> Self {
        if locked { Self::Lock } else { Self::Unlock }
    }

    pub fn hide(hidden: bool) -> Self {
        if hidden { Self::Hide } else { Self::Show }
    }

    fn asks_first(self) -> bool {
        matches!(self, Self::Remove | Self::Trash)
    }

    /// `None` without anything to act on.
    fn step(self, target: &Target) -> Option<Step> {
        let (library, items) = (target.library, target.items.clone());
        let first = *items.first()?;
        let change = |change| Step::Run(Command::Change(library, target.items.clone(), vec![change]));
        Some(match self {
            Self::Edit => Step::Open(Route::Edit(first)),
            Self::Match => Step::Open(Route::Match(library, Some(Arc::from(items)))),
            Self::Order => match first {
                ItemRef::Show(show) => Step::Order(show),
                _ => return None,
            },
            Self::Numbers => Step::Numbers,
            Self::Rename => Step::Open(Route::Rename(library, Some(Arc::from(items)))),
            Self::Nfo => Step::Run(Command::WriteNfo(library, items)),
            Self::Artwork => Step::Run(Command::GetArtwork(library, items, None)),
            Self::Trailer => Step::PickTrailer(first),
            Self::Subtitles => Step::Run(Command::GetSubtitles(library, items)),
            Self::Subtitle => Step::PickSubtitle(first),
            Self::Ratings => Step::Run(Command::UpdateRatings(library, items)),
            Self::Check => Step::Run(Command::CheckVideos(library, Some(items))),
            Self::Scan => Step::Run(Command::ScanTitles(library, items)),
            Self::Watched => change(BulkChange::Watched(true)),
            Self::NotWatched => change(BulkChange::Watched(false)),
            Self::Lock => change(BulkChange::Lock(true)),
            Self::Unlock => change(BulkChange::Lock(false)),
            Self::IsMovie => Step::Run(Command::ChangeKind(library, items)),
            Self::Hide => Step::Run(Command::Hide(items, true)),
            Self::Show => Step::Run(Command::Hide(items, false)),
            Self::Remove => Step::Run(Command::Remove(items)),
            Self::Trash => Step::Run(Command::Trash(library, items)),
        })
    }

    /// Why it cannot be done now, for a tooltip.
    pub fn obstacle(self, target: &Target, cx: &App) -> Option<&'static str> {
        match self.step(target)? {
            Step::Open(_) => commands::read_only(cx),
            Step::PickTrailer(_) | Step::PickSubtitle(_) | Step::Order(_) | Step::Numbers => {
                commands::no_changes(target.library, cx)
            }
            Step::Run(command) => commands::obstacle(&command, target.library, cx),
        }
    }

    pub fn run(self, target: &Target, window: &mut Window, cx: &mut App) {
        if self.obstacle(target, cx).is_some() {
            return;
        }
        match self.step(target) {
            Some(Step::Open(route)) => target.focus.dispatch_action(&Go(route), window, cx),
            Some(Step::Order(show)) => numbers::open_order(target.library, show, window, cx),
            Some(Step::Numbers) => numbers::open_files(target.library, &target.items, window, cx),
            Some(Step::Run(Command::ChangeKind(library, items))) => {
                let focus = target.focus.clone();
                let leave = move |window: &mut Window, cx: &mut App| focus.dispatch_action(&Back, window, cx);
                commands::change_kind(library, items, leave, window, cx);
            }
            Some(Step::Run(command)) if self.asks_first() => self.ask(command, target, window, cx),
            Some(Step::Run(command)) => commands::run(command, window, cx),
            Some(Step::PickTrailer(show)) => extras::pick_trailer(target.library, show, &target.name, window, cx),
            Some(Step::PickSubtitle(episode)) => {
                extras::pick_subtitle(target.library, episode, &target.name, window, cx);
            }
            None => {}
        }
    }

    fn ask(self, command: Command, target: &Target, window: &mut Window, cx: &mut App) {
        let is_show = matches!(target.items[..], [ItemRef::Show(_)]);
        let title = match (self, &target.items[..]) {
            (Self::Remove, _) => tr("movie.remove_ask", &[("name", &target.name)]),
            (_, [_]) => tr("movie.trash_ask", &[("name", &target.name)]),
            (_, items) => tr("tv.trash_ask", &[("n", &number(items.len()))]),
        };
        let text = match self {
            Self::Remove => t("tv.remove_text"),
            _ if is_show => t("tv.trash_show_text"),
            _ => t("tv.trash_text"),
        };
        let focus = target.focus.clone();
        let leave = move |window: &mut Window, cx: &mut App| {
            // There is nothing to see on the page of a show that is gone.
            if is_show {
                focus.dispatch_action(&Back, window, cx);
            }
        };
        if self == Self::Trash {
            return commands::run_after(Question::new(title).about(text), command, leave, window, cx);
        }
        let on_confirm = move |window: &mut Window, cx: &mut App| {
            commands::run(command.clone(), window, cx);
            leave(window, cx);
        };
        if is_show {
            let hidden = target.clone();
            let hide = move |window: &mut Window, cx: &mut App| Self::Hide.run(&hidden, window, cx);
            return ask_to_remove(title, on_confirm, hide, window, cx);
        }
        confirm(title, text, self.text(), true, on_confirm, window, cx);
    }
}

/// Adds the acts; those that take something away stand apart.
pub fn fill(menu: PopupMenu, acts: &[Act], target: &Target, cx: &App) -> PopupMenu {
    let mut is_apart = false;
    let menu = acts.iter().fold(menu, |menu, act| {
        let act = *act;
        let menu = if act.asks_first() && !std::mem::replace(&mut is_apart, true) { menu.separator() } else { menu };
        let obstacle = act.obstacle(target, cx);
        let label = obstacle.map_or(act.text().to_owned(), |reason| format!("{} ({reason})", act.text()));
        let target = target.clone();
        menu.item(
            PopupMenuItem::new(label)
                .icon(icon(act.icon(), px(16.)))
                .disabled(obstacle.is_some())
                .on_click(move |_, window, cx| act.run(&target, window, cx)),
        )
    });
    // They run for whole shows.
    if matches!(target.items[..], [ItemRef::Show(_)]) {
        user_commands::fill(menu, target.library, &target.items, cx)
    } else {
        menu
    }
}

/// A button with a menu of what is needed less often.
pub fn more<I: Into<ElementId>>(id: I, acts: Vec<Act>, target: Target, cx: &App) -> impl IntoElement + use<I> {
    Button::new(id)
        .ghost()
        .small()
        .size(px(32.))
        .rounded(theme(cx).radius_control)
        .icon(icon("ellipsis", px(16.)))
        .accessibility_label(t("movie.more"))
        .tooltip(t("movie.more"))
        .dropdown_menu(move |menu, _, cx| fill(menu, &acts, &target, cx))
}
