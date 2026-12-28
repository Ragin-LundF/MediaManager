use gpui_kit::{App, Context, EventEmitter, FocusHandle, SharedString, Subscription, Window};
use mm_domain::locks::LockedFields;

use super::editor::Editor;
use super::reveal::Reveal;
use super::{Field, FieldId, Group, Key, Value};
use crate::app::i18n::t;
use crate::app::settings_model::SettingsModel;

/// The state of an edited item. Owns the text fields; what the values mean is up to the feature.
pub struct Form {
    pub(super) groups: Vec<(Key, std::ops::Range<usize>)>,
    pub(super) fields: Vec<FieldState>,
    /// `None` when the form shows no locks.
    pub(super) locked: Option<LockedFields>,
    saved_locks: Option<LockedFields>,
    pub(super) reveal: Reveal,
    _subscriptions: Vec<Subscription>,
}

pub(super) struct FieldState {
    pub field: Field,
    pub editor: Editor,
    /// Holds the focus of everything in the row.
    pub focus: FocusHandle,
    pub problem: Option<SharedString>,
}

/// Something was typed, chosen or locked.
pub struct FormEvent;

impl EventEmitter<FormEvent> for Form {}

impl Form {
    pub fn new(groups: Vec<Group>, locked: Option<LockedFields>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reveal = Reveal::default();
        let (mut ranges, mut fields, mut subscriptions) = (Vec::new(), Vec::new(), Vec::new());
        for group in groups {
            let start = fields.len();
            for field in group.fields {
                let (editor, changes) = Editor::new(&field, fields.len(), &reveal, window, cx);
                subscriptions.extend(changes);
                fields.push(FieldState { field, editor, focus: cx.focus_handle(), problem: None });
            }
            ranges.push((group.title, start..fields.len()));
        }
        Self { groups: ranges, fields, saved_locks: locked.clone(), locked, reveal, _subscriptions: subscriptions }
    }

    /// What differs from the values at the start.
    pub fn changes(&self, cx: &App) -> Vec<(FieldId, Value)> {
        self.fields.iter().filter_map(|state| Some((state.field.id, state.change(cx)?))).collect()
    }

    pub fn is_changed(&self, cx: &App) -> bool {
        self.locked != self.saved_locks || self.fields.iter().any(|state| state.change(cx).is_some())
    }

    pub fn locked(&self) -> Option<&LockedFields> {
        self.locked.as_ref()
    }

    /// Locks the item as a whole, or releases it.
    pub fn lock_all(&mut self, all: bool, cx: &mut Context<Self>) {
        if let Some(locked) = &mut self.locked {
            locked.all = all;
            cx.emit(FormEvent);
            cx.notify();
        }
    }

    /// Replaces what was wrong so far.
    pub fn set_problems(&mut self, problems: &[(FieldId, &'static str)], cx: &mut Context<Self>) {
        for state in &mut self.fields {
            let found = problems.iter().find(|(id, _)| *id == state.field.id);
            state.problem = found.map(|(_, text)| (*text).into());
        }
        cx.notify();
    }

    pub fn has_problems(&self) -> bool {
        self.fields.iter().any(|state| state.problem.is_some())
    }

    /// Goes to the first field that needs a correction.
    pub fn focus_problem(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.fields.iter().find(|state| state.problem.is_some()) {
            state.editor.focus(window, cx);
        }
    }

    /// What to say about a switch that empties a list now.
    pub(super) fn clears(&self, index: usize, cx: &App) -> Option<SharedString> {
        let state = &self.fields[index];
        let (list, warning) = state.field.clears.as_ref()?;
        let list = self.fields.iter().find(|state| state.field.id == *list)?;
        let is_on = state.editor.value(cx) == Some(Value::YesNo(true));
        (is_on && list.editor.value(cx) == Some(Value::List(Vec::new()))).then(|| warning.clone())
    }

    pub fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.fields.first() {
            state.editor.focus(window, cx);
        }
    }

    pub(super) fn set(&mut self, index: usize, editor: Editor, cx: &mut Context<Self>) {
        self.fields[index].editor = editor;
        self.changed(index, cx);
    }

    /// The user changed a field: from now on a match must not overwrite it, unless the settings say otherwise.
    pub(super) fn changed(&mut self, index: usize, cx: &mut Context<Self>) {
        let state = &mut self.fields[index];
        let is_empty = state.editor.value(cx) == Some(Value::Text(String::new()));
        state.problem = state.field.required.filter(|_| is_empty).map(|problem| t(problem).into());
        let state = &self.fields[index];
        let locks = cx.global::<SettingsModel>().0.lock_edited_fields && state.change(cx).is_some();
        if let (true, Some(lock), Some(locked)) = (locks, state.field.lock, &mut self.locked) {
            locked.fields.insert(lock);
        }
        cx.emit(FormEvent);
        cx.notify();
    }

    pub(super) fn toggle_lock(&mut self, index: usize, cx: &mut Context<Self>) {
        if let (Some(lock), Some(locked)) = (self.fields[index].field.lock, &mut self.locked) {
            if !locked.fields.remove(&lock) {
                locked.fields.insert(lock);
            }
            cx.emit(FormEvent);
            cx.notify();
        }
    }
}

impl FieldState {
    fn change(&self, cx: &App) -> Option<Value> {
        let value = self.editor.value(cx)?;
        if let Some(before) = &self.field.value {
            return (*before != value).then_some(value);
        }
        // An untouched field of several items is empty.
        let empty = [Value::Text(String::new()), Value::List(Vec::new()), Value::Rows(Vec::new())];
        (!empty.contains(&value)).then_some(value)
    }
}
