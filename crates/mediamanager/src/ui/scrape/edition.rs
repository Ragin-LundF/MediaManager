//! Asks what to call a special edition: "Dawn (Limited Edition)" or just "Dawn".

use std::cell::Cell;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, WeakEntity, Window, div, px, relative,
};
use mm_app::Files;
use mm_domain::scraped::SearchResult;

use super::page::MatchPage;
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::choices;
use crate::ui::widgets::controls::{PushButton, field, input};

struct Edition {
    page: WeakEntity<MatchPage>,
    /// Of the title in the queue, and of the suggestion.
    index: usize,
    place: usize,
    result: SearchResult,
    title: Entity<InputState>,
    _typed: Subscription,
}

/// Takes the suggestion afterwards, unless the user cancels.
pub(super) fn ask(index: usize, place: usize, result: SearchResult, window: &mut Window, cx: &mut Context<MatchPage>) {
    let page = cx.weak_entity();
    // The page is in use right now.
    window.defer(cx, move |window, cx| {
        if window.has_active_dialog(cx) {
            return;
        }
        let edition = cx.new(|cx| {
            let offered = result.music.as_ref().and_then(|music| music.edition_title.clone()).unwrap_or_default();
            let title = cx.new(|cx| InputState::new(window, cx).default_value(offered));
            let typed = cx.subscribe_in(&title, window, |edition: &mut Edition, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => edition.take(edition.typed(cx), window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            Edition { page, index, place, result, title, _typed: typed }
        });
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                let title = edition.read(cx).title.clone();
                title.update(cx, |title, cx| title.focus(window, cx));
            }
            let edition = edition.clone();
            dialog
                .w(px(520.))
                .rounded(theme(cx).radius_panel)
                .title(t("match.edition"))
                // Enter in the field is handled there.
                .on_ok(|_, _, _| false)
                .content(move |content: DialogContent, _, _| content.child(edition.clone()))
        });
    });
}

impl Edition {
    fn typed(&self, cx: &Context<Self>) -> String {
        self.title.read(cx).value().trim().to_owned()
    }

    fn take(&self, title: String, window: &mut Window, cx: &mut Context<Self>) {
        if title.is_empty() {
            return;
        }
        window.close_dialog(cx);
        let (index, place, mut result) = (self.index, self.place, self.result.clone());
        if let Some(music) = &mut result.music {
            music.edition_title = Some(title.clone());
        }
        result.title = title;
        let _ = self.page.update(cx, |page, cx| {
            // A job may have matched it meanwhile.
            if page.queue.current() == Some(index) {
                page.taken(index, place, result, Files::AppOnly, window, cx);
            }
        });
    }
}

impl Render for Edition {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plain = self.result.title.clone();
        let cancel =
            PushButton::new("cancel", t("common.cancel")).quiet().on_click(|_, window, cx| window.close_dialog(cx));
        let keep = PushButton::new("plain-title", tr("match.edition_plain", &[("name", &plain)]))
            .on_click(cx.listener(move |edition, _, window, cx| edition.take(plain.clone(), window, cx)));
        let take = PushButton::new("edition-title", t("match.edition_take"))
            .primary()
            .disabled(self.typed(cx).is_empty())
            .on_click(cx.listener(|edition, _, window, cx| edition.take(edition.typed(cx), window, cx)));
        div()
            .debug_selector(|| "edition".into())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div().line_height(relative(1.5)).text_color(theme(cx).colors.text_muted).child(t("match.edition_text")),
            )
            .child(field(t("match.edition_title"), input(&self.title, cx), None, cx))
            .child(choices().child(cancel).child(keep).child(take))
    }
}
