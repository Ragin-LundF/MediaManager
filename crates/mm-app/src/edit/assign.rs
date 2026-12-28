use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockedFields;

use crate::items::{Picked, Scope, videos};
use crate::nfo::NfoMode;
use crate::series::Series;
use crate::{App, AppEvent, Error, Files, Reply};

impl App {
    /// Gives the files of `from` to `missing`, an episode of the same show without a video, with what the user noted
    /// about them. `from` is missing afterwards, or gone if no provider knows it. Gives what went wrong with files.
    pub fn assign_episode(&self, missing: EpisodeId, from: EpisodeId, files: Files) -> Reply<Vec<ItemError>> {
        self.change(files, ItemRef::Episode(missing), move |core| {
            let show = core.store.show_of(ItemRef::Episode(missing))?.ok_or(Error::NotFound)?;
            let before = Series::load(&core.store, show)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(&core.store, before.show.library_id)?;
            let mut series = before.clone();
            let position = series.episodes.iter().position(|episode| episode.id == from).ok_or(Error::NotFound)?;
            let mut old = series.episodes.remove(position);
            let episode = series.episodes.iter_mut().find(|episode| episode.id == missing).ok_or(Error::NotFound)?;
            if videos(&episode.files).next().is_some() || videos(&old.files).next().is_none() {
                return Err(Error::NotFound);
            }
            episode.files = std::mem::take(&mut old.files);
            episode.user = std::mem::take(&mut old.user);
            episode.source = old.source.take();
            episode.added = old.added;
            episode.original_filename = old.original_filename.take();
            let is_known = series.number_of(&old).is_some() && !old.metadata.ids.is_empty();
            if is_known {
                old.locked = LockedFields::default();
                // Saved last: files without an owner would be forgotten.
                series.episodes.push(old);
            }
            let problems = series.save(core, &scope, Some(&before), NfoMode::Auto, &Picked::default())?;
            if !is_known {
                core.store.remove_items(&[ItemRef::Episode(from)])?;
            }
            core.events.send(AppEvent::ItemsChanged(scope.library.id));
            Ok(problems)
        })
    }
}
