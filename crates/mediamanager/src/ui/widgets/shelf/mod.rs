//! The shelf: covers, spines and the boards they stand on.

mod board;
mod cover;
mod gap;
mod layout;
mod spine;

pub use board::{board, board_of};
pub use cover::{Standing, cover, hole, poster_or_name, poster_or_sleeve};
pub use gap::{gap_icon, gap_text};
pub use layout::{Wall, shelf_rows};
pub use spine::{SPINE_HEIGHT, SPINE_TOP, spine, spine_width};
