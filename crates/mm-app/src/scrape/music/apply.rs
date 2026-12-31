//! Takes over what the services said about an album or artist. Only the database changes, never a file.

use std::collections::BTreeSet;

use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{Album, Artist, Track, has_other_album_id, has_other_artist_id};
use mm_domain::scraped::{ScrapedAlbum, ScrapedArtist};
use mm_scan::music::{album_facts, artist_key};

use crate::app::Core;
use crate::edit::Fields;
use crate::scrape::meanwhile::{is_other_album, is_other_artist};
use crate::scrape::{ScrapeOptions, Title, identify};

type Applied = mm_store::Result<Result<(), ErrorCode>>;

/// `asked` is the album as it was when the services were asked: what the user changed since stays. `is_picked`: the user
/// chose this one, so a locked id does not keep the old one. The caller holds `Core::change_items`.
pub fn album(core: &Core, asked: &Album, found: ScrapedAlbum, options: &ScrapeOptions, is_picked: bool) -> Applied {
    let Some(mut album) = core.store.album(asked.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    if album.locked.all || !is_picked && is_other_album(asked, &album) {
        return Ok(Err(ErrorCode::ChangedMeanwhile));
    }
    let tracks = core.store.tracks(album.id)?;
    let before = album.clone();
    let asked = if album.metadata.ids == asked.metadata.ids { asked } else { &before };
    let locks = locks(options, &album.locked, album.metadata.changed_since(&asked.metadata), is_picked);
    let is_other = is_picked && is_other_album_pick(&album.metadata.ids, &found.metadata.ids);
    if !is_picked && !options.only_empty {
        drop_replaced(&mut album.metadata.ids, &found.metadata.ids, &locks);
    }
    if is_other && !options.only_empty {
        let title = album.metadata.title.clone();
        album.metadata.forget(&locks);
        album.metadata.title = title;
    }
    let ids = found.metadata.ids.clone();
    options.merge(&mut album.metadata, |metadata| metadata.merge(found.metadata, &locks));
    if let Some(title) = options.title.as_ref().filter(|_| is_picked && !locks.contains(LockableField::Title)) {
        album.metadata.title.clone_from(title);
    }
    if !locks.contains(LockableField::ExternalIds) {
        if is_picked && is_other {
            album.metadata.ids.clone_from(&ids);
        }
        // An edition the services do not know any more, or one of another album.
        let is_release = |id: &ExternalId| id.provider == Provider::MusicBrainzAlbum;
        let is_known = ids.iter().any(is_release) || is_picked && group(&ids) == group(&before.metadata.ids);
        if group(&ids).is_some() && !is_known {
            album.metadata.ids.retain(|id| !is_release(id));
        }
    }
    if is_other {
        fill_from_tags(&mut album, &tracks, &locks);
    }
    let item = ItemRef::Album(album.id);
    core.store.save_albums(&[(album, tracks)])?;
    finish(core, item, is_picked.then(|| Title::Album(Box::new(before))))
}

/// What the tags say went with the old match, but it is true for every one.
fn fill_from_tags(album: &mut Album, tracks: &[Track], locks: &LockedFields) {
    let tags = album_facts(&album.folder, tracks);
    let metadata = &mut album.metadata;
    if metadata.genres.is_empty() && !locks.contains(LockableField::Genres) {
        metadata.genres = tags.genres;
    }
    if metadata.labels.is_empty() && !locks.contains(LockableField::Studios) {
        metadata.labels = tags.labels;
    }
    if metadata.year.is_none() && !locks.contains(LockableField::ReleaseDate) {
        metadata.year = tags.year;
    }
}

/// Like [`album`].
pub fn artist(core: &Core, asked: &Artist, found: ScrapedArtist, options: &ScrapeOptions, is_picked: bool) -> Applied {
    let Some(mut artist) = core.store.artist(asked.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    if artist.locked.all || !is_picked && is_other_artist(asked, &artist) {
        return Ok(Err(ErrorCode::ChangedMeanwhile));
    }
    let before = artist.clone();
    let asked = if artist.metadata.ids == asked.metadata.ids { asked } else { &before };
    let locks = locks(options, &artist.locked, artist.metadata.changed_since(&asked.metadata), is_picked);
    let mut found = found.metadata;
    let is_other = is_picked && is_other_artist_pick(&artist.metadata.ids, &found.ids);
    if !is_picked && !options.only_empty {
        drop_replaced(&mut artist.metadata.ids, &found.ids, &locks);
    }
    if is_other && !options.only_empty {
        let name = artist.metadata.name.clone();
        artist.metadata.forget(&locks);
        artist.metadata.name = name;
    }
    // The tags say who it is: with another name, the next scan would not find the artist again.
    if artist_key(&found.name) != artist_key(&artist.metadata.name) {
        found.name.clear();
    }
    let ids = found.ids.clone();
    options.merge(&mut artist.metadata, |metadata| metadata.merge(found, &locks));
    if is_picked && is_other {
        artist.metadata.ids = ids;
    }
    let item = ItemRef::Artist(artist.id);
    core.store.save_artists(&[artist])?;
    finish(core, item, is_picked.then(|| Title::Artist(Box::new(before))))
}

fn finish(core: &Core, item: ItemRef, before: Option<Title>) -> Applied {
    if let Some(before) = before {
        core.matches.remember(core, item, before)?;
    }
    identify::set_review(core, item, false)?;
    core.suggestions.forget(item);
    Ok(Ok(()))
}

fn locks(
    options: &ScrapeOptions,
    item: &LockedFields,
    changed: BTreeSet<LockableField>,
    is_picked: bool,
) -> LockedFields {
    let mut locks = options.locks(item);
    locks.fields.extend(changed);
    if is_picked {
        locks.fields.remove(&LockableField::ExternalIds);
    }
    locks
}

/// Whatever is taken without the user is the same album or artist as before, also with other ids: services merge their
/// entries. So its new ids must not look like those of another one, whose data would go.
fn drop_replaced(ids: &mut Vec<ExternalId>, new: &[ExternalId], locks: &LockedFields) {
    if !locks.contains(LockableField::ExternalIds) {
        ids.retain(|old| new.iter().all(|new| new.provider != old.provider));
    }
}

/// With no id in common, nothing says that it is still the same album. That of its artist tells nothing.
fn is_other_album_pick(before: &[ExternalId], now: &[ExternalId]) -> bool {
    let mut of_album = before.iter().filter(|id| !id.provider.is_artist()).peekable();
    has_other_album_id(before, now) || of_album.peek().is_some() && !of_album.any(|id| now.contains(id))
}

/// Like [`is_other_album_pick`].
fn is_other_artist_pick(before: &[ExternalId], now: &[ExternalId]) -> bool {
    has_other_artist_id(before, now) || !before.is_empty() && !before.iter().any(|id| now.contains(id))
}

fn group(ids: &[ExternalId]) -> Option<&ExternalId> {
    ids.iter().find(|id| id.provider == Provider::MusicBrainzReleaseGroup)
}
