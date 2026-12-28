use std::collections::BTreeSet;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::parsed::ParsedName;
use mm_domain::tv::{Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, Show};
use mm_nfo::tv::episodes::EpisodeNfo;
use mm_scan::{EpisodeGroup, ShowGroup};

use super::super::nfo::{self, Note};
use super::super::{Import, files, index};
use super::Change;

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
    let mut files = files::merge(&group.files, old_files, import.root.id, &import.index);
    let videos: Vec<_> =
        files.iter().filter(|file| file.role == FileRole::Video).map(|file| file.path.clone()).collect();
    let candidates = nfo::candidates(&files, |path| {
        Some(u8::from(videos.iter().all(|video| video.file_stem() != path.file_stem())))
    });
    let (nfos, notes) = nfo::read_changed(&import.root.path, &mut files, &candidates, old_files, |bytes| {
        mm_nfo::tv::episodes::read(bytes, nfo::offset_at)
    });
    let nfos = nfos.unwrap_or_default();

    let mut episodes: Vec<(Option<Episode>, Episode)> =
        owned.into_iter().map(|episode| (Some(episode.clone()), episode)).collect();
    if episodes.is_empty() {
        for numbers in numbers_of(&group.parsed, &nfos) {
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
            let nfo = nfos.iter().find(|nfo| is_alone || (nfo.number.is_some() && nfo.number == number));
            if let Some(nfo) = nfo {
                apply(nfo.clone(), &mut episode, before.is_none());
            }
            episode.files = with_old_files(import, &files, before.as_ref());
            // Every episode has the same files; one report is enough.
            let notes: Vec<Note> = notes.take().unwrap_or_default();
            Change { changed: before.as_ref() != Some(&episode), item: episode, notes }
        })
        .collect()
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

/// The numbers in the NFO are right where they differ from the file name.
fn numbers_of(parsed: &ParsedName, nfos: &[EpisodeNfo]) -> Vec<EpisodeNumbers> {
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
    let numbers = numbers.into_iter().map(|number| EpisodeNumbers {
        aired: Some(number),
        absolute: parsed.absolute_episodes.contains(&number.episode).then_some(number.episode),
        display: in_nfo.iter().find(|(known, _)| *known == number).and_then(|(_, display)| *display),
        dvd: None,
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

fn apply(nfo: EpisodeNfo, episode: &mut Episode, is_new: bool) {
    episode.metadata.merge(nfo.metadata, &episode.locked);
    nfo::merge_user(&mut episode.user, nfo.user);
    nfo::lock(&mut episode.locked, nfo.locked);
    if episode.numbers == EpisodeNumbers::default() {
        episode.numbers = EpisodeNumbers { aired: nfo.number, display: nfo.display_number, ..episode.numbers };
    }
    if is_new {
        episode.source = nfo.source.or(episode.source);
        episode.added = nfo.added.unwrap_or(episode.added);
        episode.original_filename = nfo.original_filename.or(episode.original_filename.take());
    }
}
