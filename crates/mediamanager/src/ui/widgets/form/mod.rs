//! Editing the data of an item: labelled fields with a lock each. A feature describes its fields as [`Group`]s, reads
//! what the user changed with [`Form::changes`], and answers with [`Form::set_problems`]. Used by movies and TV.

mod editor;
mod list;
mod reveal;
mod rows;
mod state;
mod view;

use gpui_kit::{App, KeyBinding, SharedString, actions};
use mm_domain::locks::LockableField;

pub use state::{Form, FormEvent};

use crate::app::i18n::t;

/// Text keys, translated while drawing.
type Key = &'static str;
/// Names a field within its form.
pub type FieldId = &'static str;

actions!(form, [Save, RowUp, RowDown]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-s", Save, Some("EditPage")),
        // The text fields keep escape to themselves otherwise.
        KeyBinding::new("escape", crate::app::actions::Back, Some("EditPage")),
        KeyBinding::new("alt-up", RowUp, Some("FormRows > Input")),
        KeyBinding::new("alt-down", RowDown, Some("FormRows > Input")),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Line,
    /// A short value: a year, a number.
    Short,
    /// Several lines.
    Text,
    /// Words in any number: genres, tags.
    List,
    /// A table of texts: the cast.
    Rows(&'static [Column]),
    YesNo,
    /// One of these texts, or none.
    Choice(Vec<SharedString>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Column {
    pub label: Key,
    /// Share of the width.
    pub share: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    List(Vec<String>),
    Rows(Vec<Vec<String>>),
    YesNo(bool),
    Choice(Option<usize>),
}

pub struct Field {
    pub id: FieldId,
    pub label: Key,
    pub kind: Kind,
    /// `None` for what no match ever changes. Fields with the same lock are locked together.
    pub lock: Option<LockableField>,
    /// `None` when several items differ: the field says so and stays untouched until it is changed.
    pub value: Option<Value>,
    pub hint: Option<Key>,
    /// What to say when it is empty.
    pub required: Option<Key>,
    /// Offered while typing into a list.
    pub suggestions: Vec<String>,
    /// Offers the first ones before anything is typed.
    pub offers_at_once: bool,
    /// For a switch: what to say while it is on and this list is empty.
    pub clears: Option<(FieldId, SharedString)>,
}

impl Field {
    pub fn new(id: FieldId, label: Key, kind: Kind, lock: Option<LockableField>, value: Option<Value>) -> Self {
        Self {
            id,
            label,
            kind,
            lock,
            value,
            hint: None,
            required: None,
            suggestions: Vec::new(),
            offers_at_once: false,
            clears: None,
        }
    }

    pub fn hint(mut self, hint: Key) -> Self {
        self.hint = Some(hint);
        self
    }

    pub fn required(mut self, problem: Key) -> Self {
        self.required = Some(problem);
        self
    }

    pub fn suggest(mut self, suggestions: Vec<String>) -> Self {
        self.suggestions = suggestions;
        self
    }

    pub fn offer(mut self, words: Vec<String>) -> Self {
        self.offers_at_once = true;
        self.suggest(words)
    }

    pub fn clears(mut self, list: FieldId, warning: impl Into<SharedString>) -> Self {
        self.clears = Some((list, warning.into()));
        self
    }
}

pub struct Group {
    pub title: Key,
    pub fields: Vec<Field>,
}

/// The name of what a lock protects.
pub fn lock_text(lock: LockableField) -> &'static str {
    use LockableField as F;
    t(match lock {
        F::Title => "field.title",
        F::OriginalTitle => "field.original_title",
        F::SortTitle => "field.sort_title",
        F::Tagline => "field.tagline",
        F::Plot => "field.plot",
        F::ReleaseDate => "field.release_date",
        F::Runtime => "sort.runtime",
        F::Certification => "field.certification",
        F::Status => "field.status",
        F::Genres => "field.genres",
        F::Tags => "field.tags",
        F::Studios => "field.studios",
        F::Countries => "field.countries",
        F::Languages => "field.languages",
        F::Ratings => "field.ratings",
        F::ExternalIds => "field.ids",
        F::Cast => "field.cast",
        F::Crew => "field.crew",
        F::Trailers => "field.trailers",
        F::MovieSet => "field.set",
        F::Artwork => "field.artwork",
    })
}
