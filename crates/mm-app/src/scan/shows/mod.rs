mod episodes;
mod images;
mod seasons;

use std::collections::HashSet;
use std::path::Path;

use mm_domain::ids::{EpisodeId, ItemRef, ShowId};
use mm_domain::locks::LockedFields;
use mm_domain::tv::{Episode, EpisodeOrder, Season, Show, ShowMetadata};
use mm_nfo::tv::shows::ShowNfo;
use mm_scan::ShowGroup;
use rayon::prelude::*;

use super::nfo::{self, Note};
use super::{Import, files, index};
use crate::jobs::Stop;

/// Shows that are read at the same time. The UI sees them as soon as they are stored.
const BATCH: usize = 8;

/// An item to store.
struct Change<T> {
    item: T,
    /// Differs from what is stored.
    changed: bool,
    notes: Vec<Note>,
}

struct Imported {
    show: Change<Show>,
    seasons: Vec<Change<Season>>,
    episodes: Vec<Change<Episode>>,
    /// Episodes whose files are all somewhere else now.
    absorbed: Vec<EpisodeId>,
}

pub fn import(import: &Import, mut groups: Vec<ShowGroup>) -> Result<(), Stop> {
    let job = import.job;
    if !import.profile.artwork_names.is_empty() {
        for group in &mut groups {
            images::recognize(import.profile, group);
        }
    }
    let mut taken = HashSet::new();
    for groups in groups.chunks(BATCH) {
        let _changes = import.core.change_items();
        job.check()?;
        let mut stored = Vec::new();
        for group in groups {
            let show = find_show(import, group, &taken)?;
            taken.extend(show.as_ref().map(|show| show.id));
            stored.push(show);
        }
        let imported: Vec<_> = groups
            .par_iter()
            .zip(stored)
            .map(|(group, show)| {
                let label = group.folder.display().to_string();
                let imported = job.guard(&label, || build(import, group, show));
                (label, imported)
            })
            .collect();
        for (label, imported) in imported {
            if let Some(Err(error)) = imported.map(|imported| save(import, imported?)) {
                import.report(&label, &error);
            }
            job.advance(|| label);
        }
        job.items_changed(import.library.id);
    }
    Ok(())
}

/// The stored show in the folder of the group, or one whose folder was renamed or moved outside the app.
fn find_show(import: &Import, group: &ShowGroup, taken: &HashSet<ShowId>) -> mm_store::Result<Option<Show>> {
    let index = &import.index;
    let videos = || group.episodes.iter().flat_map(|episode| index::videos(&episode.files));
    // All episodes of a file belong to the same show, and so do most files, so one of each kind is enough.
    let owners = group
        .files
        .iter()
        .flat_map(|file| index.owners(file))
        .chain(videos().flat_map(|video| index.owners(video)).take(1));
    let owners: Vec<ItemRef> = owners
        .copied()
        .chain(index.gone_owners(&group.folder))
        .chain(videos().flat_map(|video| index.former_owners(video)).take(1).copied())
        .collect();
    let mut seen = taken.clone();
    for owner in owners {
        let id = match owner {
            ItemRef::Show(id) => Some(id),
            ItemRef::Episode(id) => import.core.store.episode(id)?.map(|episode| episode.show_id),
            _ => None,
        };
        let Some(id) = id.filter(|id| seen.insert(*id)) else { continue };
        let Some(show) = import.core.store.show(id)? else { continue };
        let same_folder = show.root_id == import.root.id && show.folder == group.folder;
        if same_folder || !index.is_in_use(&show.folder) {
            return Ok(Some(show));
        }
    }
    Ok(None)
}

fn build(import: &Import, group: &ShowGroup, stored: Option<Show>) -> mm_store::Result<Imported> {
    let store = &import.core.store;
    let (seasons, episodes) = match &stored {
        Some(show) => (store.seasons(show.id)?, store.episodes(show.id)?),
        None => (Vec::new(), Vec::new()),
    };
    let (show, nfo_seasons) = build_show(import, group, stored);
    let (episodes, absorbed) = episodes::build(import, group, &show.item, episodes)?;
    let seasons = seasons::build(import, group, &show.item, seasons, &nfo_seasons, &episodes);
    Ok(Imported { show, seasons, episodes, absorbed })
}

fn build_show(import: &Import, group: &ShowGroup, mut stored: Option<Show>) -> (Change<Show>, seasons::Texts) {
    if let Some(show) = &mut stored {
        files::sort(&mut show.files);
    }
    let old_files = stored.as_ref().map_or(&[][..], |show| &show.files);
    let mut files = files::merge(&group.files, old_files, import.root.id, &import.index, false);
    let is_show_nfo = |path: &Path| {
        let name = path.file_name()?.to_str()?;
        (path.parent() == Some(&group.folder) && name.eq_ignore_ascii_case("tvshow.nfo")).then_some(0)
    };
    let candidates = nfo::candidates(&files, is_show_nfo);
    let (nfo, notes) = nfo::read_changed(&import.root.path, &mut files, &candidates, old_files, |bytes| {
        mm_nfo::tv::shows::read(bytes, nfo::offset_at)
    });

    let mut show = stored.clone().unwrap_or_else(|| new_show(import, group));
    show.root_id = import.root.id;
    show.folder.clone_from(&group.folder);
    show.files = files;
    let mut seasons = seasons::Texts::default();
    if let Some(nfo) = nfo {
        seasons = apply(nfo, &mut show, stored.is_none());
    }
    (Change { changed: stored.as_ref() != Some(&show), item: show, notes }, seasons)
}

fn new_show(import: &Import, group: &ShowGroup) -> Show {
    Show {
        id: ShowId::NEW,
        library_id: import.library.id,
        root_id: import.root.id,
        folder: group.folder.clone(),
        metadata: ShowMetadata {
            title: group.parsed.title.clone(),
            year: group.parsed.year,
            ids: group.parsed.ids.clone(),
            ..ShowMetadata::default()
        },
        locked: LockedFields::default(),
        order: EpisodeOrder::default(),
        alternative: None,
        user_rating: None,
        note: None,
        added: import.now,
        files: Vec::new(),
    }
}

fn apply(nfo: ShowNfo, show: &mut Show, is_new: bool) -> seasons::Texts {
    show.metadata.merge(nfo.metadata, &show.locked);
    nfo::lock(&mut show.locked, nfo.locked);
    show.user_rating = show.user_rating.or(nfo.user_rating);
    show.note = show.note.take().or(nfo.note);
    if is_new {
        show.added = nfo.added.unwrap_or(show.added);
    }
    nfo.seasons
}

fn save(import: &Import, imported: Imported) -> mm_store::Result<()> {
    let store = &import.core.store;
    let Imported { show, mut seasons, mut episodes, absorbed } = imported;
    if show.changed || seasons.iter().any(|season| season.changed) || episodes.iter().any(|episode| episode.changed) {
        import.job.note_news();
    }
    let mut show_id = show.item.id;
    if show.changed {
        show_id = store.save_shows(std::slice::from_ref(&show.item))?.first().copied().unwrap_or(show_id);
    }
    import.note([(ItemRef::Show(show_id), &show.notes[..])].into_iter())?;

    seasons.retain(|season| season.changed);
    let items: Vec<_> = seasons.iter().map(|season| Season { show_id, ..season.item.clone() }).collect();
    let ids = store.save_seasons(&items)?;
    import.note(ids.into_iter().map(ItemRef::Season).zip(seasons.iter().map(|season| &season.notes[..])))?;

    episodes.retain(|episode| episode.changed);
    let items: Vec<_> = episodes.iter().map(|episode| Episode { show_id, ..episode.item.clone() }).collect();
    let ids = store.save_episodes(&items)?;
    import.note(ids.into_iter().map(ItemRef::Episode).zip(episodes.iter().map(|episode| &episode.notes[..])))?;
    for id in absorbed {
        if store.episode(id)?.is_some_and(|episode| episode.files.is_empty()) {
            store.remove_items(&[ItemRef::Episode(id)])?;
        }
    }
    Ok(())
}
