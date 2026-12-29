//! The counter: what can be done with the chosen episodes, or the next thing the show lacks.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action as _, AnyElement, ClipboardItem, Context, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;
use mm_domain::rows::AttentionFlag;

use super::acts::{Act, Target};
use super::code;
use super::page::{ShowPage, Shown, Subject, go};
use crate::app::actions::Back;
use crate::app::commands;
use crate::app::edit_values::date_text;
use crate::app::i18n::{number, t, tr};
use crate::app::route::Route;
use crate::app::title::Gap;
use crate::ui::shell::WIDE;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter, toast};

/// For the chosen episodes, beside the primary action.
const BUTTONS: [Act; 3] = [Act::Nfo, Act::Rename, Act::Artwork];

/// Those that a click closes come first; missing episodes stay as long as the collection has holes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lack {
    /// That many episodes, with the block of the next one.
    Damaged(usize, usize),
    Match,
    Poster,
    Nfo,
    /// Only episodes, that many.
    EpisodeNfo(usize),
    Name,
    Episodes(usize),
}

impl ShowPage {
    pub(super) fn bar(
        &self,
        shown: &Shown,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let bar =
            if self.selection.is_empty() { self.gap_bar(shown, cx)? } else { self.selection_bar(shown, window, cx) };
        Some(div().flex_none().child(bar))
    }

    /// The chosen episodes; a file with several of them is chosen as a whole.
    pub(super) fn selected(&self, shown: &Shown) -> Target {
        let items = self.seasons.items(self.selected_blocks());
        let first = self.selected_blocks().next().and_then(|block| self.seasons.rows(block).first());
        let name = first.map_or_default(|row| format!("{} {}", code(row.number), row.title));
        self.target(shown.library, items, name)
    }

    /// Watched ones become unwatched only when all of them are.
    pub(super) fn watch_act(&self) -> Act {
        Act::watch(!self.selected_blocks().all(|block| self.seasons.blocks[block].is_watched))
    }

    fn selection_bar(&self, shown: &Shown, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let is_wide = window.viewport_size().width >= gpui_kit::px(WIDE);
        let target = self.selected(shown);
        let text = match target.items.len() {
            1 => t("tv.selected_one").to_owned(),
            count => tr("tv.selected", &[("n", &number(count))]),
        };
        let clear = PushButton::new("clear", t("library.clear"))
            .quiet()
            .key("esc")
            .on_click(|_, window, cx| window.dispatch_action(Back.boxed_clone(), cx));
        let mut buttons = vec![clear.into_any_element()];
        // An icon alone: there is no room for one more word.
        let renumbered = target.clone();
        buttons.push(
            PushButton::icon(Act::Numbers.icon(), Act::Numbers.icon(), Act::Numbers.text())
                .hint(Act::Numbers.obstacle(&target, cx))
                .on_click(move |_, window, cx| Act::Numbers.run(&renumbered, window, cx))
                .into_any_element(),
        );
        let edits = (target.items.len() == 1).then_some(Act::Edit);
        buttons.extend(edits.into_iter().chain(BUTTONS).map(|act| {
            let target = target.clone();
            PushButton::new(act.icon(), act.text())
                .when(is_wide, |button| button.with_icon(act.icon()))
                .hint(act.obstacle(&target, cx))
                .on_click(move |_, window, cx| act.run(&target, window, cx))
                .into_any_element()
        }));
        let act = self.watch_act();
        buttons.push(self.primary_button(act.text(), act.obstacle(&target, cx), cx));
        counter(&text, buttons, cx).into_any_element()
    }

    fn lack(&self, shown: &Shown) -> Option<Lack> {
        let title = &shown.title;
        let without_nfo = |row: &&mm_domain::rows::EpisodeRow| row.attention.contains(&AttentionFlag::MissingNfo);
        let without_nfo = self.seasons.episodes.iter().filter(without_nfo).count();
        let missing = self.seasons.missing(self.today).count();
        if let Some(damaged) = self.next_damaged() {
            Some(damaged)
        } else if title.has(Gap::Match) {
            Some(Lack::Match)
        } else if title.has(Gap::Poster) {
            Some(Lack::Poster)
        } else if title.has(Gap::Nfo) {
            Some(Lack::Nfo)
        } else if without_nfo > 0 {
            Some(Lack::EpisodeNfo(without_nfo))
        } else if title.has(Gap::Name) {
            Some(Lack::Name)
        } else {
            (missing > 0).then_some(Lack::Episodes(missing))
        }
    }

    /// `None` when the only one is on the panel, which says what is wrong with it.
    fn next_damaged(&self) -> Option<Lack> {
        let is_damaged = |block: &usize| {
            self.seasons.rows(*block).iter().any(|row| row.attention.contains(&AttentionFlag::DamagedVideo))
        };
        let damaged: Vec<usize> = (0..self.seasons.blocks.len()).filter(is_damaged).collect();
        let shown = match self.subject {
            Subject::Episode(id) => self.seasons.block_of(id),
            _ => None,
        };
        let next = damaged.iter().find(|block| shown.is_none_or(|shown| **block > shown)).or(damaged.first())?;
        (Some(*next) != shown).then_some(Lack::Damaged(damaged.len(), *next))
    }

    fn gap_bar(&self, shown: &Shown, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lack = self.lack(shown)?;
        let (text, button) = match lack {
            Lack::Damaged(1, _) => ("tv.fix_damaged_one", "tv.fix_damaged_do"),
            Lack::Damaged(..) => ("tv.fix_damaged", "tv.fix_damaged_do"),
            Lack::Match => ("tv.fix_match", "movie.fix_match_do"),
            Lack::Poster => ("tv.fix_poster", "movie.fix_poster_do"),
            Lack::Nfo => ("tv.fix_nfo", "movie.fix_nfo_do"),
            Lack::EpisodeNfo(1) => ("tv.fix_episode_nfo_one", "movie.fix_nfo_do"),
            Lack::EpisodeNfo(_) => ("tv.fix_episode_nfo", "movie.fix_nfo_do"),
            Lack::Name => ("tv.fix_name", "tv.fix_name_do"),
            Lack::Episodes(1) => ("tv.fix_missing_one", "fix.episodes_do"),
            Lack::Episodes(_) => ("tv.fix_missing", "fix.episodes_do"),
        };
        let count = match lack {
            Lack::Damaged(count, _) | Lack::EpisodeNfo(count) | Lack::Episodes(count) => number(count),
            _ => String::new(),
        };
        let hint = match lack {
            Lack::Nfo | Lack::EpisodeNfo(_) => Act::Nfo.obstacle(&self.whole(shown), cx),
            Lack::Damaged(..) | Lack::Episodes(_) => None,
            _ => commands::read_only(cx),
        };
        let buttons = vec![self.primary_button(t(button), hint, cx)];
        Some(counter(&tr(text, &[("n", &count)]), buttons, cx).into_any_element())
    }

    fn whole(&self, shown: &Shown) -> Target {
        self.target(shown.library, vec![self.item()], shown.title.name())
    }

    #[expect(clippy::unused_self, reason = "a listener of the page")]
    fn primary_button(&self, text: &'static str, hint: Option<&'static str>, cx: &mut Context<Self>) -> AnyElement {
        PushButton::new("primary", text)
            .primary()
            .large()
            .key("⏎")
            .hint(hint)
            .on_click(cx.listener(|page, _, window, cx| page.act(window, cx)))
            .into_any_element()
    }

    pub(super) fn primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On a button, Enter belongs to the button.
        if self.focus.is_focused(window) || self.blocks_focus.is_focused(window) {
            self.act(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.shown(cx) else { return };
        if !self.selection.is_empty() {
            self.watch_act().run(&self.selected(&shown), window, cx);
            return;
        }
        match self.lack(&shown) {
            Some(Lack::Damaged(_, block)) => self.go_to(block, cx),
            Some(Lack::Match) => Act::Match.run(&self.whole(&shown), window, cx),
            Some(Lack::Poster) => go(Route::Artwork(ItemRef::Show(self.id), ArtworkKind::Poster), window, cx),
            Some(Lack::Nfo | Lack::EpisodeNfo(_)) => Act::Nfo.run(&self.whole(&shown), window, cx),
            Some(Lack::Name) => Act::Rename.run(&self.whole(&shown), window, cx),
            Some(Lack::Episodes(_)) => self.copy_missing(shown.title.name(), window, cx),
            None => {}
        }
    }

    /// A shopping list.
    fn copy_missing(&self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.seasons.missing(self.today).map(|row| {
            let aired = row.first_aired.map_or_else(String::new, |date| format!(" ({})", date_text(date)));
            format!("{show} {} {}{aired}", code(row.number), row.title)
        });
        cx.write_to_clipboard(ClipboardItem::new_string(lines.collect::<Vec<_>>().join("\n")));
        toast(t("fix.copied"), window, cx);
    }
}
