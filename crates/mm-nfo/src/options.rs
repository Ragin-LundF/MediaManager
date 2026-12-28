use std::collections::BTreeSet;

use mm_domain::profile::MediaServer;
use time::{OffsetDateTime, UtcOffset};

/// The offset of the local time zone at a point in time. NFO files hold local times without a zone.
pub type OffsetAt = fn(OffsetDateTime) -> UtcOffset;

/// What was read from an NFO file.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadNfo<T> {
    pub nfo: T,
    /// The XML was broken in a way that may have lost data. Do not rewrite such a file unasked.
    pub damaged: bool,
}

#[derive(Debug, Clone)]
pub struct WriteOptions {
    pub servers: BTreeSet<MediaServer>,
    /// Write links to images. With no links at hand, those of the existing file stay.
    pub artwork_urls: bool,
    pub offset_at: OffsetAt,
}

impl WriteOptions {
    pub(crate) fn serves(&self, server: MediaServer) -> bool {
        self.servers.contains(&server)
    }

    pub(crate) fn serves_emby_or_jellyfin(&self) -> bool {
        self.serves(MediaServer::Emby) || self.serves(MediaServer::Jellyfin)
    }

    /// Plex advises against actors in an NFO, all others need them.
    pub(crate) fn writes_cast(&self) -> bool {
        self.servers.iter().any(|server| *server != MediaServer::Plex)
    }
}
