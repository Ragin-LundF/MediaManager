use std::collections::HashSet;
use std::path::Path;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, MovieId, RootId, Timestamp};
use mm_domain::library::LibraryRoot;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::movies::{Movie, MovieLayout, MovieMetadata};
use mm_domain::parsed::ParsedName;
use mm_naming::names::{recognize_movie_image, video_bases};
use mm_nfo::movies::MovieNfo;
use mm_scan::{FileChange, MovieGroup};
use rayon::prelude::*;

use super::assigned::{self, ByHand, Found};
use super::nfo::{self, Note};
use super::{Import, files, index};
use crate::jobs::Stop;
use crate::sets::Sets;

/// Movies per transaction. The UI sees them as soon as they are stored.
const BATCH: usize = 100;

struct Imported {
    movie: Movie,
    /// Differs from what is stored.
    changed: bool,
    notes: Vec<Note>,
}

pub fn import(import: &Import, groups: &[Found], by_hand: &ByHand) -> Result<(), Stop> {
    let bad_words = import.core.store.settings()?.scan.bad_words;
    let ids = match_movies(import, groups, &bad_words, by_hand);
    let (store, job) = (&import.core.store, import.job);
    for (groups, ids) in groups.chunks(BATCH).zip(ids.chunks(BATCH)) {
        let _changes = import.core.change_items();
        job.check()?;
        let imported: Vec<_> = groups
            .par_iter()
            .zip(ids)
            .filter_map(|(group, id)| {
                let label = group.group.folder.display().to_string();
                match job.guard(&label, || build(import, group, *id))? {
                    Ok(movie) => Some(movie),
                    Err(error) => {
                        import.report(&label, &error);
                        None
                    }
                }
            })
            .collect();
        save(import, &imported)?;
        for Found { group, .. } in groups {
            job.advance(|| group.parsed.title.clone());
        }
        job.items_changed(import.library.id);
    }
    // Movies that became a version of another one have no files any more.
    let _changes = import.core.change_items();
    job.check()?;
    let taken: HashSet<_> = ids.into_iter().flatten().collect();
    let former = groups.iter().flat_map(|found| &found.group.files).flat_map(|file| import.index.owners(file));
    let former: HashSet<_> = former.filter_map(movie_id).filter(|id| !taken.contains(id)).collect();
    for id in former {
        if store.movie(id)?.is_some_and(|movie| movie.files.is_empty()) {
            store.remove_items(&[ItemRef::Movie(id)])?;
        }
    }
    Ok(())
}

type OwnersOf<'a> = dyn Fn(&MovieGroup) -> Vec<ItemRef> + 'a;

/// Finds the stored movie of each group. The surest signs count first, over all groups. Those the user put together have
/// theirs already.
fn match_movies(import: &Import, groups: &[Found], bad_words: &[String], by_hand: &ByHand) -> Vec<Option<MovieId>> {
    let index = &import.index;
    let signs: [&OwnersOf; 4] = [
        &|group| index::videos(&group.files).flat_map(|video| index.owners(video)).copied().collect(),
        // One version that has left the others is a movie of its own, unless the user put them together.
        &|group| {
            let owners = index::videos(&group.files).flat_map(|video| index.former_owners(video)).copied();
            owners
                .filter(|item| !index.stays(item) || movie_id(item).is_some_and(|id| by_hand.contains_key(&id)))
                .collect()
        },
        // Another video in the same folder, or with the same NFO next to it.
        &|group| {
            let mut owners: Vec<_> = group.files.iter().flat_map(|file| index.owners(file)).copied().collect();
            if group.layout != MovieLayout::SharedFolder {
                owners.extend(index.gone_owners(&group.folder));
            }
            owners
        },
        // `Heat [1995].avi` made room for `Heat [1995 1080p].mkv`, in a folder with other movies.
        &|group| {
            let is_new = index::videos(&group.files).all(|video| video.change == FileChange::New);
            if is_new { index.replaced_owners(group, bad_words).to_vec() } else { Vec::new() }
        },
    ];
    let mut ids: Vec<_> = groups.iter().map(|found| found.movie).collect();
    let mut taken: HashSet<_> = ids.iter().copied().flatten().collect();
    for owners in signs {
        for (Found { group, .. }, id) in groups.iter().zip(&mut ids).filter(|(_, id)| id.is_none()) {
            *id = owners(group).iter().filter_map(movie_id).find(|id| !taken.contains(id));
            taken.extend(*id);
        }
    }
    ids
}

pub fn movie_id(item: &ItemRef) -> Option<MovieId> {
    if let ItemRef::Movie(id) = item { Some(*id) } else { None }
}

fn build(import: &Import, found: &Found, id: Option<MovieId>) -> mm_store::Result<Imported> {
    let group = &found.group;
    let mut stored = id.map(|id| import.core.store.movie(id)).transpose()?.flatten();
    if let Some(movie) = &mut stored {
        files::sort(&mut movie.files);
    }
    let old_files = stored.as_ref().map_or(&[][..], |movie| &movie.files);
    let mut files = files::merge(&group.files, old_files, import.root.id, &import.index, found.movie.is_some());
    if found.is_sorted {
        assigned::keep_versions(&mut files, old_files);
    }
    let bases = video_bases(&files);
    recognize_images(import, group, &mut files, &bases);
    let mut movie = stored.clone().unwrap_or_else(|| {
        let place = (import.root.id, &*group.folder, group.layout);
        new_movie(import.library.id, place, &group.parsed, &files, import.now)
    });
    movie.root_id = import.root.id;
    if !(found.is_sorted && assigned::is_at_home(&movie, group, &import.index)) {
        movie.folder.clone_from(&group.folder);
        movie.layout = group.layout;
    }
    // Beside another version lies the NFO file of the movie it was before the user merged them.
    let counts = |path: &Path| found.movie.is_none() || movie.is_home(path);
    let rank = |path: &Path| nfo_rank(path, &movie.folder, &bases).filter(|_| counts(path));
    let candidates = nfo::candidates(&files, rank);
    let (nfo, notes) = nfo::read_changed(&import.root.path, &mut files, &candidates, old_files, |bytes| {
        mm_nfo::movies::read(bytes, nfo::offset_at)
    });
    movie.files = files;
    if let Some(nfo) = nfo {
        apply(nfo, &mut movie, stored.is_none());
    }
    Ok(Imported { changed: stored.as_ref() != Some(&movie), movie, notes })
}

fn new_movie(
    library: LibraryId,
    (root, folder, layout): (RootId, &Path, MovieLayout),
    parsed: &ParsedName,
    files: &[MediaFile],
    now: Timestamp,
) -> Movie {
    Movie {
        id: MovieId::NEW,
        library_id: library,
        root_id: root,
        folder: folder.to_owned(),
        layout,
        metadata: MovieMetadata {
            title: parsed.title.clone(),
            year: parsed.year,
            ids: parsed.ids.clone(),
            ..MovieMetadata::default()
        },
        locked: LockedFields::default(),
        user: UserState::default(),
        edition: parsed.edition.clone(),
        source: parsed.source,
        set_id: None,
        added: now,
        original_filename: files::video_name(files),
        files: Vec::new(),
    }
}

/// The movie a scan would make of these files, which the library has already.
pub fn read_new(
    library: LibraryId,
    root: &LibraryRoot,
    (folder, layout): (&Path, MovieLayout),
    parsed: &ParsedName,
    mut files: Vec<MediaFile>,
    now: Timestamp,
) -> Movie {
    let bases = video_bases(&files);
    let candidates = nfo::candidates(&files, |path| nfo_rank(path, folder, &bases));
    let read = |bytes: &[u8]| mm_nfo::movies::read(bytes, nfo::offset_at);
    let (nfo, _) = nfo::read_changed(&root.path, &mut files, &candidates, &[], read);
    let mut movie = new_movie(library, (root.id, folder, layout), parsed, &files, now);
    movie.files = files;
    if let Some(nfo) = nfo {
        apply(nfo, &mut movie, true);
    }
    movie
}

fn apply(nfo: MovieNfo, movie: &mut Movie, is_new: bool) {
    movie.metadata.merge(nfo.metadata, &movie.locked);
    nfo::merge_user(&mut movie.user, nfo.user);
    nfo::lock(&mut movie.locked, nfo.locked);
    if is_new {
        // The file name only says what the NFO does not.
        movie.edition = nfo.edition.or(movie.edition.take());
        movie.source = nfo.source.or(movie.source);
        movie.added = nfo.added.unwrap_or(movie.added);
        movie.original_filename = nfo.original_filename.or(movie.original_filename.take());
    }
}

/// Named like the video, then `movie.nfo`, then any other in the folder.
fn nfo_rank(path: &Path, folder: &Path, bases: &[String]) -> Option<u8> {
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    if bases.iter().any(|base| base.to_lowercase() == stem) {
        Some(0)
    } else if ["movie", "video_ts", "index"].contains(&stem.as_str()) {
        Some(1)
    } else {
        (path.parent() == Some(folder)).then_some(2)
    }
}

/// Images with names only the profile of the user knows.
fn recognize_images(import: &Import, group: &MovieGroup, files: &mut [MediaFile], bases: &[String]) {
    if import.profile.artwork_names.is_empty() {
        return;
    }
    for file in files.iter_mut().filter(|file| file.role == FileRole::Other) {
        let path = file.path.strip_prefix(&group.folder).ok().and_then(Path::to_str);
        if let Some(kind) = path.and_then(|path| recognize_movie_image(import.profile, path, bases)) {
            file.role = FileRole::Artwork(kind);
        }
    }
}

fn save(import: &Import, imported: &[Imported]) -> Result<(), Stop> {
    let store = &import.core.store;
    let changed: Vec<_> = imported.iter().filter(|imported| imported.changed).collect();
    if !changed.is_empty() {
        import.job.note_news();
    }
    let mut movies: Vec<_> = changed.iter().map(|imported| imported.movie.clone()).collect();
    if movies.iter().any(|movie| movie.metadata.set.is_some() || movie.set_id.is_some()) {
        let mut sets = Sets::load(store)?;
        movies.iter_mut().try_for_each(|movie| sets.link(store, movie))?;
    }
    let ids = match store.save_movies(&movies) {
        Ok(ids) => ids.into_iter().map(Some).collect(),
        // One of them is the problem; the others can be stored.
        Err(_) => movies
            .iter()
            .map(|movie| match store.save_movies(std::slice::from_ref(movie)) {
                Ok(ids) => ids.first().copied(),
                Err(error) => {
                    import.report(&movie.metadata.title, &error);
                    None
                }
            })
            .collect::<Vec<_>>(),
    };
    let stored = ids.iter().zip(&changed);
    import.note(stored.filter_map(|(id, imported)| Some((ItemRef::Movie((*id)?), &imported.notes[..]))))?;
    Ok(())
}
