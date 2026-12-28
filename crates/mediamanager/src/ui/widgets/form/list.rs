use gpui_kit::base::Button;
use gpui_kit::component::input::{Backspace, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use super::reveal::Reveal;
use crate::app::i18n::{t, tr};
use crate::app::title::fold;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon, input};

const MOST_SUGGESTIONS: usize = 6;

/// Words as labels, and a text field that adds more: Enter or a comma adds, Backspace in the empty field removes the
/// last.
pub struct ListEditor {
    label: &'static str,
    entries: Vec<String>,
    suggestions: Vec<String>,
    offers_at_once: bool,
    input: Entity<InputState>,
    reveal: Reveal,
    _subscription: Subscription,
}

pub struct Changed;

impl EventEmitter<Changed> for ListEditor {}

impl ListEditor {
    pub fn new(
        label: &'static str,
        entries: Vec<String>,
        suggestions: Vec<String>,
        offers_at_once: bool,
        reveal: Reveal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = if offers_at_once { t("form.choose") } else { t("form.add") };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&input, window, |list, input, event, window, cx| match event {
            InputEvent::Change => {
                if input.read(cx).value().contains([',', ';']) {
                    list.take_text(window, cx);
                }
                cx.emit(Changed);
                cx.notify();
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => list.take_text(window, cx),
            InputEvent::Focus => {}
        });
        Self { label, entries, suggestions, offers_at_once, input, reveal, _subscription: subscription }
    }

    /// The entries, and what is typed but not added yet.
    pub fn entries(&self, cx: &gpui_kit::App) -> Vec<String> {
        let mut entries = self.entries.clone();
        add(&mut entries, &self.input.read(cx).value());
        entries
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn take_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if text.is_empty() {
            return;
        }
        add(&mut self.entries, &text);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.emit(Changed);
        cx.notify();
    }

    fn remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.entries.remove(index);
        self.focus(window, cx);
        cx.emit(Changed);
        cx.notify();
    }

    fn matching(&self, cx: &gpui_kit::App) -> Vec<String> {
        let text = fold(self.input.read(cx).value().trim());
        if text.is_empty() && !self.offers_at_once {
            return Vec::new();
        }
        let fits = |known: &&String| fold(known).contains(&text) && !self.entries.contains(known);
        self.suggestions.iter().filter(fits).take(MOST_SUGGESTIONS).cloned().collect()
    }
}

/// Adds the parts of `text`, each once.
fn add(entries: &mut Vec<String>, text: &str) {
    for part in text.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
        if entries.iter().all(|entry| entry != part) {
            entries.push(part.to_owned());
        }
    }
}

impl Render for ListEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let entries: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                Button::new(("entry", index))
                    .debug_selector(|| format!("{}-entry-{index}", self.label))
                    .accessibility_label(tr("form.remove", &[("name", entry)]))
                    .h(px(26.))
                    .max_w_full()
                    .pl(px(9.))
                    .pr(px(6.))
                    .gap(px(5.))
                    .rounded(theme.radius_control)
                    .bg(theme.colors.selected)
                    .text_size(theme.text.body)
                    .hover(|style| style.bg(theme.colors.hover))
                    .focus_visible(|style| style.border_2().border_color(theme.colors.focus))
                    .child(div().min_w_0().truncate().child(entry.clone()))
                    .child(icon("x", px(13.)))
                    .on_click(cx.listener(move |list, _, window, cx| list.remove(index, window, cx)))
            })
            .collect();
        let suggestions: Vec<_> = self
            .matching(cx)
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                PushButton::new(("suggestion", index), name.clone()).quiet().with_icon("plus").on_click(cx.listener(
                    move |list, _, window, cx| {
                        list.input.update(cx, |input, cx| input.set_value(name.clone(), window, cx));
                        list.take_text(window, cx);
                        list.focus(window, cx);
                    },
                ))
            })
            .collect();
        let focus = self.input.focus_handle(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .p(px(3.))
                    .min_h(px(34.))
                    .border_1()
                    .border_color(theme.colors.line_strong)
                    .rounded(theme.radius_control.min(px(8.)))
                    .bg(theme.colors.surface_sunken)
                    .children(entries)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w(px(110.))
                            .capture_action(cx.listener(|list, _: &Backspace, window, cx| {
                                if !list.entries.is_empty() && list.input.read(cx).value().is_empty() {
                                    list.remove(list.entries.len() - 1, window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(input(&self.input, cx).h(px(26.)).appearance(false).aria_label(t(self.label)))
                            .child(self.reveal.watch(focus)),
                    ),
            )
            .when(!suggestions.is_empty(), |column| {
                column.child(div().flex().flex_wrap().gap(px(2.)).children(suggestions))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_are_split_and_added_once() {
        let mut entries = vec!["Drama".to_owned()];
        add(&mut entries, " Crime , Drama;Film noir,,");
        assert_eq!(entries, ["Drama", "Crime", "Film noir"]);
    }
}
