//! Reads titles, numbers and release facts from file and folder names. Pure, no I/O.
//!
//! Paths are given as text; both `/` and `\` separate folders. No input makes these functions fail: a name without
//! known parts comes back as the title.

mod episode_numbers;
mod extensions;
mod facts;
mod languages;
mod name_ids;
mod text;
mod title;
mod tokens;
mod vocabulary;

mod artwork;
mod episodes;
mod movies;
mod music;
mod roles;
mod stacks;
mod subtitles;

pub use artwork::artwork_season;
pub use episodes::{names_an_episode, parse_episode, season_folder};
pub use movies::parse_movie;
pub use roles::classify;
pub use stacks::{Stack, find_stacks};
pub use subtitles::is_subtitle_tags;
