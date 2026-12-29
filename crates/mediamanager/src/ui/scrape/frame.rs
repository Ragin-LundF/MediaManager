//! What is around the desk: the way back, the counter, and the end of the queue.

use gpui_kit::{Context, FontWeight, IntoElement, ParentElement as _, Styled as _, div, px};

use super::page::MatchPage;
use super::queue::Fate;
use crate::app::actions::Back;
use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter_with, crumb_with, empty};

impl MatchPage {
    pub(super) fn crumb(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut tools = Vec::new();
        if self.queue.open().nth(1).is_some() {
            let button = PushButton::new("match-all", t("match.automatic"))
                .quiet()
                .with_icon("list-checks")
                .key("⇧⏎")
                .on_click(cx.listener(|page, _, window, cx| page.open_options(window, cx)));
            tools.push(button.into_any_element());
        }
        if self.queue.current().is_some() && self.queue.len() > 1 {
            let position = (self.queue.log().len() + 1).min(self.queue.len());
            let position = tr("common.of", &[("a", &number(position)), ("b", &number(self.queue.len()))]);
            tools.push(div().pl(px(8.)).font_weight(FontWeight::BOLD).child(position).into_any_element());
        }
        crumb_with(if self.is_single() { t("common.back") } else { t("gap.match") }, tools)
    }

    pub(super) fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let last = self.queue.log().iter().rev().map(|index| self.queue.entry(*index));
        let last = last.into_iter().find(|entry| entry.fate != Fate::Matched).map(|entry| match &entry.fate {
            Fate::Taken(result) => tr("match.taken", &[("name", &result.title)]),
            Fate::Dismissed => tr("match.dismissed", &[("name", &entry.title.name())]),
            _ => tr("match.skipped", &[("name", &entry.title.name())]),
        });
        let left = div().flex().items_center().gap(px(8.)).min_w_0().children(last.map(|text| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .child(
                    PushButton::new("undo", t("common.undo"))
                        .quiet()
                        .with_icon("undo-2")
                        .key("Z")
                        .on_click(cx.listener(|page, _, window, cx| page.undo(window, cx))),
                )
                .child(div().min_w_0().truncate().text_color(theme.colors.text_muted).child(text))
        }));
        let mut buttons = Vec::new();
        if !self.is_music(cx) {
            let no_title = t(if self.is_show() { "match.no_series" } else { "match.no_movie" });
            buttons.push(
                PushButton::new("no-title", no_title)
                    .key("N")
                    .on_click(cx.listener(|page, _, window, cx| page.no_title(window, cx)))
                    .into_any_element(),
            );
        }
        buttons.push(
            PushButton::new("skip", t("match.skip"))
                .key("S")
                .on_click(cx.listener(|page, _, window, cx| page.skip(window, cx)))
                .into_any_element(),
        );
        if !self.results().is_empty() {
            buttons.push(
                PushButton::new("primary", tr("match.take", &[("n", &(self.chosen + 1))]))
                    .primary()
                    .large()
                    .key("⏎")
                    .hint(self.obstacle(cx))
                    .on_click(cx.listener(|page, _, window, cx| page.take(page.chosen, window, cx)))
                    .into_any_element(),
            );
        }
        counter_with(left.into_any_element(), buttons, cx)
    }

    /// Nothing is open any more.
    pub(super) fn done(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_music = self.is_music(cx);
        let done = t(if is_music { "match.music_done" } else { "match.done" });
        if self.queue.len() == 0 {
            let is_loading = self.titles.is_none();
            let (title, text) = if is_loading {
                (t("library.loading"), String::new())
            } else {
                (if is_music { done } else { t("match.nothing") }, t("match.nothing_text").to_owned())
            };
            return empty(title, &text, true, Vec::new(), cx).into_any_element();
        }
        let count = |is_counted: fn(&Fate) -> bool| self.queue.entries().filter(|(_, e)| is_counted(&e.fate)).count();
        let on_shelf = count(|fate| matches!(fate, Fate::Taken(_) | Fate::Matched));
        let mut text =
            tr(if is_music { "match.music_done_text" } else { "match.done_text" }, &[("n", &number(on_shelf))]);
        let skipped = count(|fate| *fate == Fate::Skipped);
        if skipped > 0 {
            text = format!("{text} {}", tr("match.done_skipped", &[("n", &number(skipped))]));
        }
        let through = if is_music { "match.music_through" } else { "match.through" };
        let title = if skipped > 0 { t(through) } else { done };
        let back = PushButton::new("primary", t("match.leave"))
            .primary()
            .large()
            .key("⏎")
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
        let undo = PushButton::new("undo", t("match.undo_last"))
            .large()
            .key("Z")
            .on_click(cx.listener(|page, _, window, cx| page.undo(window, cx)));
        empty(title, &text, false, vec![back.into_any_element(), undo.into_any_element()], cx).into_any_element()
    }
}
