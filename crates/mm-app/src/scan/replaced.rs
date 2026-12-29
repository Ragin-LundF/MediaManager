//! Movies whose files are gone while the library has the same movie with other files, e.g. a better version with another
//! name or in another folder. Two entries would be one too many.

use std::collections::HashSet;
use std::path::Path;

use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, MovieId};
use mm_domain::library::Library;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::Movie;
use mm_scan::looks_empty;

use super::index::is_movie_video;
use super::nfo::merge_user;
use crate::app::Core;
use crate::jobs::{JobContext, Stop};
use crate::sets::Sets;

/// Gives what the user did with a movie that is gone to the one that is there, and forgets the first. What the user did
/// with the second one counts more.
pub fn join(core: &Core, library: &Library, job: &JobContext) -> Result<(), Stop> {
    let store = &core.store;
    let away = store.offline_roots()?;
    let known = store.known_files(library.id)?;
    let (mut there, mut gone) = (HashSet::new(), HashSet::new());
    for file in known.iter().filter(|file| is_movie_video(file)) {
        // On a drive that is away, nobody knows.
        let place = if file.missing && !away.contains(&file.root_id) { &mut gone } else { &mut there };
        place.extend(file.owners.iter().filter_map(super::movies::movie_id));
    }
    gone.retain(|movie| !there.contains(movie));
    if gone.is_empty() {
        return Ok(());
    }
    let _changes = core.change_items();
    for group in store.duplicate_movies()? {
        let (old, new): (Vec<MovieId>, Vec<MovieId>) = group.into_iter().partition(|movie| gone.contains(movie));
        for old in old {
            job.check()?;
            // An uncertain match is no proof.
            if store.needs_review(ItemRef::Movie(old))? {
                continue;
            }
            let Some(old) = store.movie(old)?.filter(|old| is_deleted(old, library)) else { continue };
            for new in new.iter().filter(|movie| there.contains(movie)) {
                let Some(new) = store.movie(*new)? else { continue };
                if new.library_id == library.id && is_same(&old, &new) {
                    tracing::info!(title = %old.metadata.title, "its files were replaced");
                    let id = old.id;
                    let mut movie = combined(old, new);
                    Sets::load(store)?.link(store, &mut movie)?;
                    store.replace_movie(&movie, id)?;
                    job.note_news();
                    job.items_changed(library.id);
                    break;
                }
            }
        }
    }
    Ok(())
}

/// The new movie with what the user locked or noted in the old one, unless the user did so in the new one too.
fn combined(mut old: Movie, mut new: Movie) -> Movie {
    let is_own = new.locked.all || (old.locked.all && !new.locked.fields.is_empty());
    if !is_own {
        let locked = LockedFields { all: old.locked.all, fields: &old.locked.fields - &new.locked.fields };
        old.metadata.merge(new.metadata, &locked);
        new.metadata = old.metadata;
        new.locked.all |= locked.all;
        new.locked.fields.extend(locked.fields);
    }
    if let (Some(note), Some(other)) = (&mut new.user.note, &old.user.note)
        && note != other
    {
        *note = format!("{note}\n\n{other}");
    }
    merge_user(&mut new.user, old.user);
    new.added = new.added.min(old.added);
    new
}

/// Whether the place of its videos is there without them. An empty folder can be one that a drive was mounted at.
fn is_deleted(movie: &Movie, library: &Library) -> bool {
    let Some(root) = library.roots.iter().find(|root| root.id == movie.root_id) else { return false };
    let place_of =
        |path: &Path| root.path.join(path).ancestors().skip(1).find(|folder| folder.exists()).map(Path::to_owned);
    let mut videos = movie.files.iter().filter(|file| file.role == FileRole::Video);
    videos.all(|video| {
        place_of(&video.path).is_some_and(|folder| looks_empty(&folder, library.kind).is_ok_and(|is_empty| !is_empty))
    })
}

/// A common id of the sources that number movies, and none that differs. Others, like a website, can stand for several.
fn is_same(old: &Movie, new: &Movie) -> bool {
    let id_of = |movie: &Movie, provider: &Provider| -> Option<ExternalId> {
        movie.metadata.ids.iter().find(|id| id.provider == *provider).cloned()
    };
    let same = [Provider::Tmdb, Provider::Imdb, Provider::Tvdb]
        .map(|provider| id_of(old, &provider).zip(id_of(new, &provider)).map(|(old, new)| old.value == new.value));
    same.contains(&Some(true)) && !same.contains(&Some(false)) && old.edition == new.edition
}
