//! An image that no provider has: from a link or a file.

use std::cell::Cell;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, PathPromptOptions, Render, Styled as _,
    Subscription, Window, div, px, relative,
};

use super::page::ArtworkPage;
use crate::app::backend::online::Source;
use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

struct OwnImage {
    page: Entity<ArtworkPage>,
    link: Entity<InputState>,
    /// The text is no link.
    is_wrong: bool,
    _typed: Subscription,
}

pub(super) fn open(page: &Entity<ArtworkPage>, window: &mut Window, cx: &mut App) {
    let page = page.clone();
    let own = cx.new(|cx| {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://"));
        let typed = cx.subscribe_in(&link, window, |own: &mut OwnImage, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => own.take_link(window, cx),
            InputEvent::Change => {
                own.is_wrong = false;
                cx.notify();
            }
            _ => {}
        });
        OwnImage { page, link, is_wrong: false, _typed: typed }
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let link = own.read(cx).link.clone();
            link.update(cx, |link, cx| link.focus(window, cx));
        }
        let own = own.clone();
        dialog
            .w(px(520.))
            .rounded(theme(cx).radius_panel)
            .title(t("artwork.own"))
            // Enter in the field is handled there and may leave the dialog open.
            .on_ok(|_, _, _| false)
            .content(move |content: DialogContent, _, _| content.child(own.clone()))
    });
}

impl OwnImage {
    fn take_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_owned();
        if link.starts_with("https://") || link.starts_with("http://") {
            self.take(Source::Url(link), window, cx);
        } else {
            self.is_wrong = true;
            cx.notify();
        }
    }

    fn take(&self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        self.page.update(cx, |page, cx| page.use_own(source, window, cx));
    }

    fn choose_file(window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("artwork.choose").into()),
        };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |own, cx| {
            // No answer means the same as cancelling.
            let path = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
            if let Some(path) = path {
                let _ = own.update_in(cx, |own, window, cx| own.take(Source::File(path), window, cx));
            }
        })
        .detach();
    }
}

impl Render for OwnImage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let button = PushButton::new("use-link", t("artwork.take"))
            .primary()
            .on_click(cx.listener(|own, _, window, cx| own.take_link(window, cx)));
        let file = PushButton::new("choose-file", t("artwork.choose_file"))
            .with_icon("folder-open")
            .on_click(cx.listener(|_, _, window, cx| Self::choose_file(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_color(theme.colors.text_muted).line_height(relative(1.5)).child(t("artwork.own_text")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(input(&self.link, cx)))
                    .child(button),
            )
            .when(self.is_wrong, |column| {
                column.child(div().text_color(theme.colors.error).child(t("artwork.no_link")))
            })
            .child(div().flex().child(file))
    }
}
