//! A list of words or names: each can be removed, a field at the end adds more.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use mm_domain::settings::Settings;

use crate::app::i18n::{t, tr};
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::SettingRow;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

/// The list within the settings.
type Part = fn(&mut Settings) -> &mut Vec<String>;

pub struct WordList {
    title: &'static str,
    detail: &'static str,
    part: Part,
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl WordList {
    pub fn new(
        title: &'static str,
        detail: &'static str,
        part: Part,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |list, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => list.add(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self { title, detail, part, input, _subscription: subscription }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.input.read(cx).value().trim().to_owned();
        if word.is_empty() {
            return;
        }
        let part = self.part;
        change_settings(cx, |settings| {
            let words = part(settings);
            if !words.iter().any(|known| known.to_lowercase() == word.to_lowercase()) {
                words.push(word);
            }
        });
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }
}

impl Render for WordList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = self.part;
        let words: Vec<SharedString> = part(&mut settings(cx).clone()).iter().map(Into::into).collect();
        let chips = words.into_iter().map(|word| {
            let gone: Rc<str> = Rc::from(word.as_ref());
            let remove = move |_: &mut Window, cx: &mut App| {
                change_settings(cx, |settings| part(settings).retain(|word| **word != *gone));
            };
            chip(&word, remove, cx)
        });
        let chips: Vec<_> = chips.collect();
        let is_empty = self.input.read(cx).value().trim().is_empty();
        let add = PushButton::new("add", t("settings.add_word"))
            .with_icon("plus")
            .disabled(is_empty)
            .on_click(cx.listener(|list, _, window, cx| list.add(window, cx)));
        let entry = div()
            .flex()
            .gap(px(8.))
            .child(div().w(px(220.)).child(input(&self.input, cx).aria_label(t(self.title))))
            .child(add);
        let title = self.title;
        SettingRow::new(title).detail(t(self.detail)).below(
            div()
                .debug_selector(move || format!("words {title}"))
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .children(chips)
                .child(entry),
        )
    }
}

/// A word that can be removed.
pub fn chip(word: &SharedString, on_remove: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Div {
    let theme = theme(cx);
    let label = tr("settings.remove_word", &[("word", &word)]);
    div()
        .flex()
        .items_center()
        .pl(px(10.))
        .rounded(theme.radius_control)
        .border_1()
        .border_color(theme.colors.line_strong)
        .bg(theme.colors.surface_raised)
        .child(word.clone())
        .child(
            PushButton::icon(SharedString::from(format!("remove {word}")), "x", label)
                .on_click(move |_, window, cx| on_remove(window, cx)),
        )
}
