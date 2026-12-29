//! What the user does not want to be asked about.

use mm_domain::ids::{EpisodeId, ItemRef, LibraryId};

use crate::app::Core;
use crate::items::{Target, targets};
use crate::{App, AppEvent, Reply};

impl App {
    /// Hides movies and shows that are none, or shows them again. They stay in the library, so a scan does not bring them
    /// back, but need no attention any more.
    pub fn set_hidden(&self, items: Vec<ItemRef>, hidden: bool) -> Reply<()> {
        self.run(move |core| {
            core.store.set_hidden(&items, hidden)?;
            for library in libraries_of(core, &items)? {
                core.events.send(AppEvent::ItemsChanged(library));
            }
            Ok(())
        })
    }

    /// Marks episodes the user does not want to have, or clears the mark. Without a file they do not count as missing.
    pub fn set_not_collecting(&self, episodes: Vec<EpisodeId>, not_collecting: bool) -> Reply<()> {
        self.run(move |core| {
            core.store.set_episodes_not_collecting(&episodes, not_collecting)?;
            let items: Vec<ItemRef> = episodes.into_iter().map(ItemRef::Episode).collect();
            for library in libraries_of(core, &items)? {
                core.events.send(AppEvent::ItemsChanged(library));
            }
            Ok(())
        })
    }
}

/// Without those of sets, which belong to no library.
pub(crate) fn libraries_of(core: &Core, items: &[ItemRef]) -> mm_store::Result<Vec<LibraryId>> {
    let mut libraries = Vec::new();
    for target in targets(&core.store, items)? {
        let library = match target {
            Target::Movie(id) => core.store.movie(id)?.map(|movie| movie.library_id),
            Target::Show(id, _) => core.store.show(id)?.map(|show| show.library_id),
            Target::Album(id) => core.store.album(id)?.map(|album| album.library_id),
            Target::Artist(id) => core.store.artist(id)?.map(|artist| artist.library_id),
            Target::Set(_) => None,
        };
        libraries.extend(library.filter(|library| !libraries.contains(library)));
    }
    Ok(libraries)
}
