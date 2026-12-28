use std::collections::{BTreeMap, BTreeSet};

use mm_domain::ids::SeasonId;
use mm_domain::locks::LockedFields;
use mm_domain::tv::{Episode, Season, SeasonMetadata, Show};
use mm_nfo::tv::shows::SeasonText;
use mm_scan::ShowGroup;

use super::super::{Import, files, nfo};
use super::Change;

/// What `tvshow.nfo` says about the seasons, by number.
pub type Texts = BTreeMap<u32, SeasonText>;

/// All seasons with files, episodes or a text.
pub fn build(
    import: &Import,
    group: &ShowGroup,
    show: &Show,
    mut stored: Vec<Season>,
    texts: &Texts,
    episodes: &[Change<Episode>],
) -> Vec<Change<Season>> {
    let numbers = episodes.iter().filter_map(|episode| episode.item.numbers.in_order(show.order));
    let mut seasons: BTreeSet<u32> = numbers.map(|number| number.season).collect();
    seasons.extend(group.seasons.iter().map(|season| season.season));
    seasons.extend(texts.keys());
    seasons
        .into_iter()
        .map(|number| {
            let known = stored.iter().position(|season| season.number == number).map(|index| stored.swap_remove(index));
            let found = group.seasons.iter().find(|season| season.season == number);
            build_season(import, show, number, known, found.map_or(&[], |season| &season.files), texts.get(&number))
        })
        .collect()
}

fn build_season(
    import: &Import,
    show: &Show,
    number: u32,
    mut stored: Option<Season>,
    found: &[mm_scan::ScannedFile],
    text: Option<&SeasonText>,
) -> Change<Season> {
    if let Some(season) = &mut stored {
        files::sort(&mut season.files);
    }
    let old_files = stored.as_ref().map_or(&[][..], |season| &season.files);
    let mut files = files::merge(found, old_files, import.root.id, &import.index, false);
    let candidates = nfo::candidates(&files, |_| Some(0));
    let (nfo, notes) =
        nfo::read_changed(&import.root.path, &mut files, &candidates, old_files, mm_nfo::tv::seasons::read);

    let mut season = stored.clone().unwrap_or_else(|| Season {
        id: SeasonId::NEW,
        show_id: show.id,
        number,
        metadata: SeasonMetadata::default(),
        locked: LockedFields::default(),
        files: Vec::new(),
    });
    season.files = files;
    if let Some(text) = text {
        let title = text.title.clone().unwrap_or_default();
        let metadata = SeasonMetadata { title, plot: text.plot.clone(), ..SeasonMetadata::default() };
        season.metadata.merge(metadata, &season.locked);
    }
    // The file of the season itself knows more.
    if let Some(nfo) = nfo {
        season.metadata.merge(nfo.metadata, &season.locked);
        nfo::lock(&mut season.locked, nfo.locked);
    }
    Change { changed: stored.as_ref() != Some(&season), item: season, notes }
}
