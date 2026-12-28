use gpui_kit::component::button::Button;
use gpui_kit::component::input::{IndentInline, InputEvent, InputState, OutdentInline, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled, Subscription, Window, div, px,
};

use super::list::{Changed, ListEditor};
use super::reveal::Reveal;
use super::rows::RowsEditor;
use super::{Field, Form, Kind, Value};
use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{Segment, input, segments};

/// The control of a field.
pub enum Editor {
    Line(Entity<InputState>),
    Text(Entity<TextareaState>),
    List(Entity<ListEditor>),
    Rows(Entity<RowsEditor>),
    YesNo(Option<bool>),
    /// `None` until something is chosen.
    Choice(Option<Value>),
}

impl Editor {
    /// `index` is the place of the field in the form.
    pub fn new(
        field: &Field,
        index: usize,
        reveal: &Reveal,
        window: &mut Window,
        cx: &mut Context<Form>,
    ) -> (Self, Option<Subscription>) {
        let text = match &field.value {
            Some(Value::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let placeholder = if field.value.is_none() { t("form.several") } else { "" };
        match &field.kind {
            Kind::Line | Kind::Short => {
                let state = cx.new(|cx| InputState::new(window, cx).default_value(text).placeholder(placeholder));
                let changes = cx.subscribe(&state, move |form, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        form.changed(index, cx);
                    }
                });
                (Self::Line(state), Some(changes))
            }
            Kind::Text => {
                let state = cx.new(|cx| {
                    TextareaState::new(window, cx).auto_grow(3, 12).default_value(text).placeholder(placeholder)
                });
                let changes = cx.subscribe(&state, move |form, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        form.changed(index, cx);
                    }
                });
                (Self::Text(state), Some(changes))
            }
            Kind::List => {
                let entries = match &field.value {
                    Some(Value::List(entries)) => entries.clone(),
                    _ => Vec::new(),
                };
                let (suggestions, reveal) = (field.suggestions.clone(), reveal.clone());
                let (label, at_once) = (field.label, field.offers_at_once);
                let list = cx.new(|cx| ListEditor::new(label, entries, suggestions, at_once, reveal, window, cx));
                let changes = cx.subscribe(&list, move |form, _, _: &Changed, cx| form.changed(index, cx));
                (Self::List(list), Some(changes))
            }
            Kind::Rows(columns) => {
                let values = match &field.value {
                    Some(Value::Rows(rows)) => rows.clone(),
                    _ => Vec::new(),
                };
                let (columns, reveal) = (*columns, reveal.clone());
                let rows = cx.new(|cx| RowsEditor::new(columns, values, reveal, window, cx));
                let changes = cx.subscribe(&rows, move |form, _, _: &Changed, cx| form.changed(index, cx));
                (Self::Rows(rows), Some(changes))
            }
            Kind::YesNo => {
                let value = field.value.as_ref().map(|value| *value == Value::YesNo(true));
                (Self::YesNo(value), None)
            }
            Kind::Choice(_) => (Self::Choice(field.value.clone()), None),
        }
    }

    /// `None` while nothing is chosen.
    pub fn value(&self, cx: &App) -> Option<Value> {
        match self {
            Self::Line(state) => Some(Value::Text(state.read(cx).value().trim().to_owned())),
            Self::Text(state) => Some(Value::Text(state.read(cx).value().trim().to_owned())),
            Self::List(list) => Some(Value::List(list.read(cx).entries(cx))),
            Self::Rows(rows) => Some(Value::Rows(rows.read(cx).values(cx))),
            Self::YesNo(value) => value.map(Value::YesNo),
            Self::Choice(value) => value.clone(),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Form>) {
        match self {
            Self::Line(state) => state.update(cx, |state, cx| state.focus(window, cx)),
            Self::Text(state) => state.update(cx, |state, cx| state.focus(window, cx)),
            Self::List(list) => list.update(cx, |list, cx| list.focus(window, cx)),
            Self::Rows(rows) => rows.update(cx, |rows, cx| rows.focus(window, cx)),
            Self::YesNo(_) | Self::Choice(_) => {}
        }
    }

    pub fn control(
        &self,
        field: &Field,
        index: usize,
        locked: bool,
        reveal: &Reveal,
        cx: &mut Context<Form>,
    ) -> AnyElement {
        let theme = theme(cx);
        let edge = if locked { theme.colors.text } else { theme.colors.line_strong };
        let label = t(field.label);
        match self {
            Self::Line(state) => div()
                .relative()
                .when(field.kind == Kind::Short, |cell| cell.w(px(150.)))
                .child(input(state, cx).border_color(edge).aria_label(label))
                .child(reveal.watch(state.focus_handle(cx)))
                .into_any_element(),
            Self::Text(state) => div()
                .relative()
                // Tab leaves the text, as everywhere in a form.
                .capture_action(|_: &IndentInline, window, cx| {
                    window.focus_next(cx);
                    cx.stop_propagation();
                })
                .capture_action(|_: &OutdentInline, window, cx| {
                    window.focus_prev(cx);
                    cx.stop_propagation();
                })
                .child(Textarea::new(state).bg(theme.colors.surface_sunken).border_color(edge).aria_label(label))
                .child(reveal.watch(state.focus_handle(cx)))
                .into_any_element(),
            Self::List(list) => list.clone().into_any_element(),
            Self::Rows(rows) => rows.clone().into_any_element(),
            Self::YesNo(value) => {
                let choice = |text, answer: bool| {
                    let form = cx.entity();
                    Segment::new(t(text), *value == Some(answer), move |_, cx| {
                        form.update(cx, |form, cx| form.set(index, Editor::YesNo(Some(answer)), cx));
                    })
                };
                let choices = vec![choice("form.no", false), choice("form.yes", true)];
                div().flex().child(segments(field.id, label, choices, cx)).into_any_element()
            }
            Self::Choice(value) => {
                let Kind::Choice(texts) = &field.kind else { return div().into_any_element() };
                let text = match value {
                    Some(Value::Choice(Some(choice))) => texts[*choice].clone(),
                    Some(_) => t("form.none").into(),
                    None => t("form.several").into(),
                };
                let (texts, current, form) = (texts.clone(), value.clone(), cx.entity());
                let menu = Button::new(field.id)
                    .h(px(32.))
                    .text_size(theme.text.body)
                    .rounded(theme.radius_control)
                    .label(text.clone())
                    .accessibility_label(format!("{label}: {text}"))
                    .when(value.is_none(), |button| button.text_color(theme.colors.text_muted))
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu, _, _| {
                        let choices = std::iter::once((None, SharedString::from(t("form.none"))));
                        let choices =
                            choices.chain(texts.iter().enumerate().map(|(index, text)| (Some(index), text.clone())));
                        choices.fold(menu.scrollable(true).max_h(px(360.)), |menu, (choice, text)| {
                            let form = form.clone();
                            let item = PopupMenuItem::new(text).checked(current == Some(Value::Choice(choice)));
                            menu.item(item.on_click(move |_, _, cx| {
                                form.update(cx, |form, cx| {
                                    form.set(index, Editor::Choice(Some(Value::Choice(choice))), cx);
                                });
                            }))
                        })
                    });
                div().flex().child(menu).into_any_element()
            }
        }
    }
}
