//! Appearance, shortcuts and system: what concerns the whole app.

mod appearance;
mod backup;
mod gallery;
mod offline;
mod shortcuts;
mod system;
mod tag_backups;
mod word_list;

pub use appearance::{AppearancePane, language_choice, mode_choice};
pub use gallery::theme_gallery;
pub use offline::open_offline_buttons;
pub use shortcuts::{SHORTCUTS, ShortcutsPane};
pub use system::SystemPane;
pub use word_list::chip;
