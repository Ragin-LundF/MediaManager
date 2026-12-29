//! Everything on screen: the frame (`shell`), the shared parts (`theme`, `images`, `widgets`) and one folder per feature.

pub mod artwork;
pub mod cleanup;
pub mod confirm;
pub mod edit;
pub mod extras;
pub mod firstrun;
pub mod images;
pub mod jobs;
pub mod library;
pub mod log;
pub mod movie;
pub mod music;
pub mod rename;
pub mod scrape;
pub mod sets;
pub mod settings;
pub mod shell;
pub mod storage;
pub mod theme;
pub mod tv;
pub mod user_commands;
pub mod versions;
pub mod widgets;

/// Width of the rail with the library spines, in points.
pub const RAIL_WIDTH: f32 = 68.;
