#![allow(dead_code, reason = "every test file uses a part of it")]

use std::path::PathBuf;

use mm_domain::profile::MediaServer;
use mm_nfo::WriteOptions;
use time::{OffsetDateTime, UtcOffset};

pub fn utc(_: OffsetDateTime) -> UtcOffset {
    UtcOffset::UTC
}

pub fn options(servers: &[MediaServer]) -> WriteOptions {
    WriteOptions { servers: servers.iter().copied().collect(), artwork_urls: true, offset_at: utc }
}

pub fn all_servers() -> WriteOptions {
    options(&[MediaServer::Plex, MediaServer::Emby, MediaServer::Jellyfin, MediaServer::Kodi])
}

pub fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
