use std::collections::BTreeSet;

use mm_domain::profile::MediaServer;
use time::{OffsetDateTime, UtcOffset};

use crate::xml::Element;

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

    /// Plex advises against actors in an NFO, all others need them.
    pub(crate) fn writes_cast(&self, existing: Option<&Element>) -> bool {
        self.servers.iter().any(|server| *server != MediaServer::Plex) || has(existing, "actor")
    }

    /// Whether to write an element only some servers read. One that is in the file already is kept up to date: some
    /// program wanted it.
    pub(crate) fn writes(&self, name: &str, servers: &[MediaServer], existing: Option<&Element>) -> bool {
        servers.iter().any(|server| self.serves(*server)) || has(existing, name)
    }
}

/// The servers that read a few more elements than the others.
pub(crate) const EMBY_AND_JELLYFIN: &[MediaServer] = &[MediaServer::Emby, MediaServer::Jellyfin];

fn has(existing: Option<&Element>, name: &str) -> bool {
    existing.is_some_and(|existing| existing.child(name).is_some())
}
