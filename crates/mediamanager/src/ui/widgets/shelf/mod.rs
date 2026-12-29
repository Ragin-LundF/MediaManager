//! The shelf: covers, spines and the boards they stand on.

mod board;
mod cover;
mod gap;
mod layout;
mod peek;
mod small;
mod spine;

pub use board::{board, board_of};
pub use cover::{Standing, cover, hole, poster_or_name, poster_or_sleeve};
pub use gap::{gap_icon, gap_text};
pub use layout::{Shape, Wall, aspect, shelf_rows};
pub use peek::peek;
pub use small::{small_shelf, small_shelf_window, small_slot, small_spine};
pub use spine::{SPINE_HEIGHT, SPINE_TOP, spine, spine_width};
