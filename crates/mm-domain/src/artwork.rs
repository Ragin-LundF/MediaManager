//! Artwork kinds and the images providers offer.

use serde::{Deserialize, Serialize};

use crate::metadata::Provider;

/// The kind alone; whether it belongs to a movie, show, season or episode follows from its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtworkKind {
    Poster,
    Fanart,
    Banner,
    /// A 16:9 image with the title in it.
    Landscape,
    /// The still of an episode.
    Thumb,
    Clearlogo,
    Clearart,
    Disc,
    Characterart,
    Keyart,
    Squareart,
    /// Additional backgrounds (`extrafanart/`).
    Extrafanart,
}

/// The provider of pictures inside audio files.
pub const EMBEDDED: &str = "in-track";

/// An image a provider offers. Nothing is downloaded yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkCandidate {
    pub kind: ArtworkKind,
    pub provider: Provider,
    pub url: String,
    pub preview_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// `None` for images without text.
    pub language: Option<String>,
    /// Popularity at the provider; only comparable within one provider.
    pub votes: u32,
}

impl ArtworkCandidate {
    /// It is inside an audio file of the album.
    #[must_use]
    pub fn is_embedded(&self) -> bool {
        matches!(&self.provider, Provider::Other(name) if name == EMBEDDED)
    }
}
