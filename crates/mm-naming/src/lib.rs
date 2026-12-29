//! File names per media server, rename templates and rename plans. Pure, no I/O.
//!
//! - [`names`]: which NFO, artwork, trailer and subtitle files a profile writes, and what an existing image is.
//! - [`template`]: the rename templates of a profile, with validation and an example for the settings page.
//! - [`plan`]: every file operation a rename will do, including its conflicts.

mod discs;
mod paths;
mod sanitize;

pub mod names;
pub mod plan;
pub mod template;

pub use discs::piece_of;
pub use paths::path_key;
pub use sanitize::sanitize;
