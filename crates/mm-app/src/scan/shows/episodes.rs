use std::collections::BTreeSet;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{EpisodeId, ItemRef, Timestamp};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::parsed::ParsedName;
use mm_domain::tv::{Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Show};
use mm_naming::names::{number_of_kodi_nfo, video_bases};
use mm_nfo::tv::episodes::EpisodeNfo;
use mm_scan::{EpisodeGroup, ShowGroup};

use super::super::nfo::{self, Note};
use super::super::{Import, files, index};
use super::Change;
use crate::nfo::block_of;

/// Builds the episodes of all groups, and lists the stored ones whose files are all somewhere else now.
pub fn build(
    import: &Import,
    group: &ShowGroup,
    show: &Show,
    mut stored: Vec<Episode>,
) -> mm_store::Result<(Vec<Change<Episode>>, Vec<EpisodeId>)> {
    // Files say for sure which episodes they are; numbers only fill what is left.
    let mut owned = Vec::new();
    for group in &group.episodes {
        owned.push(take_owners(import, group, &mut stored)?);
    }
    let mut episodes = Vec::new();
    for (group, owned) in group.episodes.iter().zip(owned) {
        episodes.extend(build_group(import, group, show, owned, &mut stored));
    }
    let index = &import.index;
    let is_absorbed =
        |episode: &&Episode| !episode.files.is_empty() && episode.files.iter().all(|file| index.is_found(file.id));
    let absorbed = stored.iter().filter(is_absorbed).map(|episode| episode.id).collect();
    Ok((episodes, absorbed))
}

/// The episodes that had one of the videos until now, also under another name or in another show.
fn take_owners(import: &Import, group: &EpisodeGroup, stored: &mut Vec<Episode>) -> mm_store::Result<Vec<Episode>> {
    let index = &import.index;
    let known = index::videos(&group.files).map(|video| index.owners(video));
    let former = index::videos(&group.files).map(|video| index.former_owners(video));
    for owners in known.chain(former) {
        let mut episodes = Vec::new();
        for owner in owners {
            let ItemRef::Episode(id) = *owner else { continue };
            if let Some(position) = stored.iter().position(|episode| episode.id == id) {
                episodes.push(stored.swap_remove(position));
            } else if let Some(episode) = import.core.store.episode(id)?
                && episode.files.iter().all(|file| index.is_gone(file.id) || is_in(group, file))
            {
                episodes.push(episode);
            }
        }
        if !episodes.is_empty() {
            return Ok(episodes);
        }
    }
    Ok(Vec::new())
}

fn is_in(group: &EpisodeGroup, file: &MediaFile) -> bool {
    group.files.iter().any(|found| found.path == file.path)
}

fn build_group(
    import: &Import,
    group: &EpisodeGroup,
    show: &Show,
    mut owned: Vec<Episode>,
    stored: &mut Vec<Episode>,
) -> Vec<Change<Episode>> {
    for episode in &mut owned {
        files::sort(&mut episode.files);
    }
    let old_files = owned.first().map_or(&[][..], |episode| &episode.files);
    let mut files = files::merge(&group.files, old_files, import.root.id, &import.index, false);
    let bases = video_bases(&files);
    let own = own_nfos(&files, &bases, group.parsed.episodes.len().max(owned.len()));
    let candidates = nfo::candidates(&files, |path| {
        if own.iter().any(|(_, index)| files[*index].path == path) {
            return None;
        }
        let stem = path.file_stem()?.to_str()?.to_lowercase();
        Some(u8::from(bases.iter().all(|base| base.to_lowercase() != stem)))
    });
    let read = |bytes: &[u8]| mm_nfo::tv::episodes::read(bytes, nfo::offset_at);
    let (nfos, mut notes) = nfo::read_changed(&import.root.path, &mut files, &candidates, old_files, read);
    let nfos = nfos.unwrap_or_default();
    let common_time =
        notes.last().and_then(|note| files.iter().find(|file| file.path == note.path)).map(|file| file.modified);
    let mut own_nfos: Vec<(EpisodeNfo, Timestamp)> = Vec::new();
    for (number, index) in own {
        let (read, more) = nfo::read_changed(&import.root.path, &mut files, &[index], old_files, read);
        notes.extend(more);
        let Some(mut nfo) = read.and_then(|nfos| block_of(nfos, number)) else { continue };
        nfo.number = Some(number);
        own_nfos.push((nfo, files[index].modified));
    }

    let mut episodes: Vec<(Option<Episode>, Episode)> =
        owned.into_iter().map(|episode| (Some(episode.clone()), episode)).collect();
    if episodes.is_empty() {
        // One of an old number may still lie there; the common file knows better.
        let own: Vec<EpisodeNfo> = own_nfos.iter().filter(|_| nfos.is_empty()).map(|(nfo, _)| nfo.clone()).collect();
        for numbers in numbers_of(&group.parsed, if nfos.is_empty() { &own } else { &nfos }, show.order) {
            let waiting = take_waiting(import, show, &numbers, &group.parsed, stored);
            let episode = waiting.clone().unwrap_or_else(|| new_episode(import, show, group, numbers, &files));
            episodes.push((waiting, episode));
        }
    }
    let is_alone = episodes.len() == 1 && nfos.len() == 1;
    let mut notes = Some(notes);
    episodes
        .into_iter()
        .map(|(before, mut episode)| {
            let number = episode.numbers.in_order(show.order);
            let common = nfos.iter().find(|nfo| is_alone || (nfo.number.is_some() && nfo.number == number)).cloned();
            let own = own_nfos.iter().find(|(nfo, _)| nfo.number == number).cloned();
            let nfo = match (common, own) {
                // The newer file is right, and the other one has what it lacks. Kodi prefers its own when in doubt.
                (Some(common), Some((own, time))) if common_time.is_some_and(|common| common > time) => {
                    Some(combined(own, common))
                }
                (Some(common), Some((own, _))) => Some(combined(common, own)),
                (common, own) => common.or(own.map(|(own, _)| own)),
            };
            if let Some(nfo) = nfo {
                apply(nfo, &mut episode, show.order, before.is_none());
            }
            episode.files = with_old_files(import, &files, before.as_ref());
            // Every episode has the same files; one report is enough.
            let notes: Vec<Note> = notes.take().unwrap_or_default();
            Change { changed: before.as_ref() != Some(&episode), item: episode, notes }
        })
        .collect()
}

/// The newer of two files about an episode, with what only the older one knows.
fn combined(old: EpisodeNfo, new: EpisodeNfo) -> EpisodeNfo {
    let EpisodeNfo { mut metadata, user, .. } = old;
    metadata.merge(new.metadata.clone(), &LockedFields::default());
    let mut both = EpisodeNfo {
        metadata,
        display_number: new.display_number.or(old.display_number),
        locked: new.locked || old.locked,
        added: new.added.or(old.added),
        source: new.source.or(old.source),
        original_filename: new.original_filename.clone().or(old.original_filename),
        ..new
    };
    nfo::merge_user(&mut both.user, user);
    both
}

/// The NFO files that Kodi has for each episode of a video with several, and the episodes they are about.
fn own_nfos(files: &[MediaFile], bases: &[String], episodes: usize) -> Vec<(EpisodeNumber, usize)> {
    let nfos = files.iter().enumerate().filter(|(_, file)| file.role == FileRole::Nfo && !file.missing);
    let own = nfos.filter_map(|(index, file)| {
        let name = file.path.file_name()?.to_str()?;
        Some((bases.iter().find_map(|base| number_of_kodi_nfo(base, name))?, index))
    });
    let own: Vec<_> = own.collect();
    if episodes.max(own.len()) > 1 { own } else { Vec::new() }
}

/// An episode found by its number may still have files that are gone.
fn with_old_files(import: &Import, files: &[MediaFile], before: Option<&Episode>) -> Vec<MediaFile> {
    let mut files = files.to_vec();
    let is_left = |old: &MediaFile| {
        !import.index.is_found(old.id) && files.iter().all(|file| file.role != old.role && file.path != old.path)
    };
    let old = before.into_iter().flat_map(|episode| &episode.files).filter(|old| is_left(old));
    let old: Vec<_> = old.map(|old| MediaFile { missing: import.index.is_gone(old.id), ..old.clone() }).collect();
    files.extend(old);
    files::sort(&mut files);
    files
}

/// The numbers in the NFO are right where they differ from the file name. Both are in the order of the show.
fn numbers_of(parsed: &ParsedName, nfos: &[EpisodeNfo], order: EpisodeOrder) -> Vec<EpisodeNumbers> {
    let parsed_season = parsed.season.unwrap_or(1);
    let mut numbers: BTreeSet<_> =
        parsed.episodes.iter().map(|episode| EpisodeNumber { season: parsed_season, episode: *episode }).collect();
    let in_nfo: Vec<_> = nfos.iter().filter_map(|nfo| Some((nfo.number?, nfo.display_number))).collect();
    if !in_nfo.is_empty() && !in_nfo.iter().any(|(number, _)| numbers.contains(number)) {
        numbers.clear();
    }
    numbers.extend(in_nfo.iter().map(|(number, _)| *number));
    if numbers.is_empty() {
        return vec![EpisodeNumbers::default()];
    }
    let numbers = numbers.into_iter().map(|number| {
        let is_absolute = order != EpisodeOrder::Alternative && parsed.absolute_episodes.contains(&number.episode);
        let mut numbers = EpisodeNumbers {
            absolute: is_absolute.then_some(number.episode),
            display: in_nfo.iter().find(|(known, _)| *known == number).and_then(|(_, display)| *display),
            ..EpisodeNumbers::default()
        };
        numbers.set(order, number);
        numbers
    });
    numbers.collect()
}

/// A stored episode with this number or air date and no video: it is gone, or was never there.
fn take_waiting(
    import: &Import,
    show: &Show,
    numbers: &EpisodeNumbers,
    parsed: &ParsedName,
    stored: &mut Vec<Episode>,
) -> Option<Episode> {
    let number = numbers.in_order(show.order);
    let position = stored.iter().position(|episode| {
        let has_video = episode.files.iter().any(|file| file.role == FileRole::Video && !import.index.is_gone(file.id));
        let same_number = number.is_some() && episode.numbers.in_order(show.order) == number;
        let same_date = parsed.air_date.is_some() && episode.metadata.first_aired == parsed.air_date;
        !has_video && (same_number || number.is_none() && same_date)
    })?;
    let mut episode = stored.swap_remove(position);
    files::sort(&mut episode.files);
    Some(episode)
}

fn new_episode(
    import: &Import,
    show: &Show,
    group: &EpisodeGroup,
    numbers: EpisodeNumbers,
    files: &[MediaFile],
) -> Episode {
    let parsed = &group.parsed;
    let name = files::video_name(files);
    // Without a number, the file name is all there is to tell what this is.
    let name_as_title = || {
        let name = name.as_deref().filter(|_| numbers.in_order(show.order).is_none())?;
        Some(name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_owned())
    };
    Episode {
        id: EpisodeId::NEW,
        show_id: show.id,
        numbers,
        metadata: EpisodeMetadata {
            title: parsed.episode_title.clone().or_else(name_as_title).unwrap_or_default(),
            first_aired: parsed.air_date,
            ids: parsed.ids.clone(),
            ..EpisodeMetadata::default()
        },
        locked: LockedFields::default(),
        user: UserState::default(),
        source: parsed.source,
        added: import.now,
        original_filename: name,
        files: Vec::new(),
    }
}

fn apply(nfo: EpisodeNfo, episode: &mut Episode, order: EpisodeOrder, is_new: bool) {
    episode.metadata.merge(nfo.metadata, &episode.locked);
    nfo::merge_user(&mut episode.user, nfo.user);
    nfo::lock(&mut episode.locked, nfo.locked);
    if episode.numbers == EpisodeNumbers::default() {
        episode.numbers.display = nfo.display_number;
        if let Some(number) = nfo.number {
            episode.numbers.set(order, number);
        }
    }
    if is_new {
        episode.source = nfo.source.or(episode.source);
        episode.added = nfo.added.unwrap_or(episode.added);
        episode.original_filename = nfo.original_filename.or(episode.original_filename.take());
    }
}
