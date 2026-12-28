//! The window and the frame around all features.

mod page;
mod palette;
mod rail;
mod title_bar;
pub mod window;
mod workspace;

pub use page::{GoOn, Page, placeholder};
pub use workspace::Workspace;

/// Below this window width labels get smaller and lesser controls go.
pub const WIDE: f32 = 1180.;
