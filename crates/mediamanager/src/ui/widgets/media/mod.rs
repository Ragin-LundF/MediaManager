//! What a video consists of: its files, streams and facts, for the pages of movies and episodes.

mod artwork;
mod facts;
mod files;
mod tech;
pub mod words;

pub use artwork::{artwork_slots, image_of};
pub use facts::{Fact, facts, link};
pub use files::{file_list, file_path, open_file, problem_text, reveal, trash_version, version_names, versions};
pub use tech::{Nfo, stream_facts, tech_box};
pub use words::{codec_text, hdr_text, resolution_text, source_text};
