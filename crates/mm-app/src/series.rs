//! A show with everything below it, loaded, changed and stored as one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, ShowId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::tv::{Episode, EpisodeNumber, Season, Show};
use mm_store::Store;

use crate::app::Core;
use crate::items::{Picked, Scope, problem, videos};
use crate::nfo::{NfoMode, Writer};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Series {
    pub show: Show,
    pub seasons: Vec<Season>,
    pub episodes: Vec<Episode>,
}

impl Series {
    pub fn load(store: &Store, id: ShowId) -> mm_store::Result<Option<Self>> {
        let Some(show) = store.show(id)? else { return Ok(None) };
        Ok(Some(Self { show, seasons: store.seasons(id)?, episodes: store.episodes(id)? }))
    }

    pub fn number_of(&self, episode: &Episode) -> Option<EpisodeNumber> {
        episode.numbers.in_order(self.show.order)
    }

    /// Whether all episodes with a video were watched.
    pub fn is_watched(&self) -> bool {
        let mut with_video = self.episodes.iter().filter(|episode| videos(&episode.files).next().is_some()).peekable();
        with_video.peek().is_some() && with_video.all(|episode| episode.user.watched)
    }

    /// The picked parts with everything below them.
    pub fn resolve(&self, picked: &Picked) -> Picked {
        let mut all = picked.clone();
        if picked.show {
            all.seasons.extend(self.seasons.iter().map(|season| season.id));
            all.episodes.extend(self.episodes.iter().map(|episode| episode.id));
        }
        let seasons = self.seasons.iter().filter(|season| picked.seasons.contains(&season.id));
        let numbers: HashSet<u32> = seasons.map(|season| season.number).collect();
        let is_picked =
            |episode: &&Episode| self.number_of(episode).is_some_and(|number| numbers.contains(&number.season));
        all.episodes.extend(self.episodes.iter().filter(is_picked).map(|episode| episode.id));
        all
    }

    /// The folder of a season, relative to the show; `None` when its episodes are in no folder of their own.
    pub fn season_folder(&self, season: u32) -> Option<String> {
        let episodes = self.episodes.iter().filter(|episode| self.number_of(episode).map(|n| n.season) == Some(season));
        episodes.flat_map(|episode| videos(&episode.files)).find_map(|video| {
            let relative = video.path.strip_prefix(&self.show.folder).ok()?;
            let is_season = |folder: &&Path| {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                mm_parser::season_folder(&name).is_some()
            };
            let folder = relative.ancestors().skip(1).find(is_season)?;
            Some(folder.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/"))
        })
    }

    /// Positions of the episodes with a video, those of one file together and by number.
    pub fn groups(&self) -> Vec<Vec<usize>> {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut by_video: HashMap<&Path, usize> = HashMap::new();
        for (index, episode) in self.episodes.iter().enumerate() {
            let paths: Vec<&Path> = videos(&episode.files).map(|video| video.path.as_path()).collect();
            if paths.is_empty() {
                continue;
            }
            let group = paths.iter().find_map(|path| by_video.get(path)).copied().unwrap_or(groups.len());
            if group == groups.len() {
                groups.push(Vec::new());
            }
            groups[group].push(index);
            by_video.extend(paths.into_iter().map(|path| (path, group)));
        }
        for group in &mut groups {
            group.sort_by_key(|index| self.number_of(&self.episodes[*index]));
        }
        groups
    }

    /// Stores what differs from `before`. When `mode` says so, the NFO files of these and of the picked parts are written
    /// first. Gives what went wrong with the files; the items are stored nevertheless.
    pub fn save(
        mut self,
        core: &Core,
        scope: &Scope,
        before: Option<&Self>,
        mode: NfoMode,
        picked: &Picked,
    ) -> mm_store::Result<Vec<ItemError>> {
        core.note_title(&self.show.metadata.title);
        let problems =
            if mode.writes(core, scope) { self.write_nfos(core, scope, before, mode, picked) } else { Vec::new() };
        let store = &core.store;
        if before.is_none_or(|before| before.show != self.show) {
            store.save_shows(std::slice::from_ref(&self.show))?;
        }
        let differs = Differences::new(before);
        self.seasons.retain(|season| differs.season(season));
        store.save_seasons(&self.seasons)?;
        self.episodes.retain(|episode| differs.episode(episode));
        store.save_episodes(&self.episodes)?;
        Ok(problems)
    }

    fn write_nfos(
        &mut self,
        core: &Core,
        scope: &Scope,
        before: Option<&Self>,
        mode: NfoMode,
        picked: &Picked,
    ) -> Vec<ItemError> {
        let show_item = ItemRef::Show(self.show.id);
        let title = self.show.metadata.title.clone();
        let differs = Differences::new(before);
        let show = picked.show || before.is_none_or(|before| self.changes_show_nfo(before));
        let seasons: Vec<usize> = (0..self.seasons.len())
            .filter(|index| {
                let season = &self.seasons[*index];
                picked.seasons.contains(&season.id) || differs.season(season)
            })
            .collect();
        let mut groups = self.groups();
        let numbers = before.map_or_default(Self::numbers_by_video);
        // Those of the episodes or of the file of a group until now.
        let former = |series: &Self, group: &[usize]| -> Vec<EpisodeNumber> {
            let episodes = || group.iter().map(|index| &series.episodes[*index]);
            let in_file =
                videos(&series.episodes[group[0]].files).filter_map(|video| numbers.get(&video.path)).flatten();
            let own = episodes().filter_map(|episode| before?.number_of(differs.episodes.get(&episode.id.0)?));
            let old = in_file.copied().chain(own);
            old.filter(|old| episodes().all(|episode| series.number_of(episode) != Some(*old))).collect()
        };
        groups.retain(|group| {
            let mut episodes = group.iter().map(|index| &self.episodes[*index]);
            episodes.any(|episode| picked.episodes.contains(&episode.id) || differs.episode(episode))
                || !former(self, group).is_empty()
        });
        if !show && seasons.is_empty() && groups.is_empty() {
            return Vec::new();
        }

        let root = match scope.open_root(self.show.root_id) {
            Ok(root) => root,
            Err(error) => return vec![problem(show_item, &title, error.code())],
        };
        let writer = Writer { core, scope, root: &root, root_id: self.show.root_id, mode };
        let mut problems = Vec::new();
        let mut note = |item: ItemRef, label: String, result: Result<(), ErrorCode>| {
            if let Err(code) = result {
                problems.push(problem(item, &label, code));
            }
        };
        if show {
            note(show_item, title.clone(), writer.show(self));
        }
        for index in seasons {
            let season = &self.seasons[index];
            note(ItemRef::Season(season.id), format!("{title} S{:02}", season.number), writer.season(self, index));
        }
        for group in groups {
            let episode = &self.episodes[group[0]];
            let (item, label) = (ItemRef::Episode(episode.id), episode_label(self, episode));
            let former = former(self, &group);
            note(item, label, writer.episodes(self, before, &group, &former));
        }
        problems
    }

    /// The numbers of the episodes in each video.
    fn numbers_by_video(&self) -> HashMap<PathBuf, Vec<EpisodeNumber>> {
        let mut numbers: HashMap<PathBuf, Vec<EpisodeNumber>> = HashMap::new();
        for episode in &self.episodes {
            for video in videos(&episode.files) {
                numbers.entry(video.path.clone()).or_default().extend(self.number_of(episode));
            }
        }
        numbers
    }

    /// The file of the show also holds the names of the seasons and whether all was watched.
    fn changes_show_nfo(&self, before: &Self) -> bool {
        let texts = |series: &Self| -> Vec<_> {
            let texts = series
                .seasons
                .iter()
                .map(|season| (season.number, season.metadata.title.clone(), season.metadata.plot.clone()));
            texts.collect()
        };
        before.show != self.show || before.is_watched() != self.is_watched() || texts(before) != texts(self)
    }
}

pub(crate) fn episode_label(series: &Series, episode: &Episode) -> String {
    let title = &series.show.metadata.title;
    match series.number_of(episode) {
        Some(number) => format!("{title} S{:02}E{:02}", number.season, number.episode),
        None => format!("{title} - {}", episode.metadata.title),
    }
}

struct Differences<'a> {
    seasons: HashMap<i64, &'a Season>,
    episodes: HashMap<i64, &'a Episode>,
}

impl<'a> Differences<'a> {
    fn new(before: Option<&'a Series>) -> Self {
        let seasons = before.into_iter().flat_map(|series| &series.seasons);
        let episodes = before.into_iter().flat_map(|series| &series.episodes);
        Self {
            seasons: seasons.map(|season| (season.id.0, season)).collect(),
            episodes: episodes.map(|episode| (episode.id.0, episode)).collect(),
        }
    }

    fn season(&self, season: &Season) -> bool {
        self.seasons.get(&season.id.0) != Some(&season)
    }

    fn episode(&self, episode: &Episode) -> bool {
        self.episodes.get(&episode.id.0) != Some(&episode)
    }
}
