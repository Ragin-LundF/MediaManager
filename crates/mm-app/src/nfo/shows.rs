use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::EpisodeId;
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::ExternalId;
use mm_domain::tv::{Episode, EpisodeMetadata, EpisodeNumber};
use mm_files::FileError;
use mm_naming::names::{episode_nfo, kodi_episode_nfo, number_of_kodi_nfo, season_nfo, show_nfo, video_bases};
use mm_nfo::tv::episodes::{Block, EpisodeNfo, blocks_of};
use mm_nfo::tv::seasons::SeasonNfo;
use mm_nfo::tv::shows::{SeasonText, ShowNfo};
use mm_nfo::tv::{episodes, seasons, shows};
use mm_scan::modified_of;

use super::Writer;
use super::movies::media_info;
use crate::edit::Fields as _;
use crate::items::videos;
use crate::scan::offset_at;
use crate::scrape::is_other_title;
use crate::series::Series;

impl Writer<'_> {
    pub fn show(&self, series: &mut Series) -> Result<(), ErrorCode> {
        let show = &series.show;
        let texts = series.seasons.iter().filter(|season| {
            // An empty entry would only be noise.
            !season.metadata.title.is_empty() || season.metadata.plot.is_some()
        });
        let text = |title: &str| Some(title.to_owned()).filter(|title| !title.is_empty());
        let nfo = ShowNfo {
            metadata: show.metadata.clone(),
            seasons: texts
                .map(|season| {
                    let metadata = &season.metadata;
                    (season.number, SeasonText { title: text(&metadata.title), plot: metadata.plot.clone() })
                })
                .collect(),
            watched: series.is_watched(),
            user_rating: show.user_rating,
            note: show.note.clone(),
            locked: show.locked.all,
            added: Some(show.added),
            artwork: Vec::new(),
        };
        let folder = show.folder.clone();
        let is_damaged = |bytes: &[u8]| shows::read(bytes, offset_at).map(|read| read.damaged);
        self.write(&folder, show_nfo(), &mut series.show.files, is_damaged, |old, options| {
            shows::write(&nfo, old, options)
        })
    }

    pub fn season(&self, series: &mut Series, index: usize) -> Result<(), ErrorCode> {
        let season = &series.seasons[index];
        let Some(name) = season_nfo(self.scope.profile(), series.season_folder(season.number).as_deref()) else {
            return Ok(());
        };
        let nfo = SeasonNfo {
            number: Some(season.number),
            show_title: Some(series.show.metadata.title.clone()),
            metadata: season.metadata.clone(),
            locked: season.locked.all,
            artwork: Vec::new(),
        };
        let is_damaged = |bytes: &[u8]| seasons::read(bytes).map(|read| read.damaged);
        let files = &mut series.seasons[index].files;
        self.write(&series.show.folder, &name, files, is_damaged, |old, options| seasons::write(&nfo, old, options))
    }

    /// Writes an NFO for each episode of a file with several, beside the common one.
    fn kodi_episodes(
        &self,
        series: &Series,
        group: &[usize],
        folder: &Path,
        base: &str,
        nfos: &[EpisodeNfo],
        files: &mut Vec<MediaFile>,
    ) -> Result<(), ErrorCode> {
        let mut result = Ok(());
        // As they are before the first one is written: two episodes can have swapped their numbers.
        let olds = self.single_nfos(series, group, folder, base, nfos);
        let blocks: Vec<Block> = olds.iter().map(|(_, _, block)| block).cloned().collect();
        for (nfo, same) in nfos.iter().zip(blocks_of(nfos, &blocks)) {
            let name = nfo.number.and_then(|number| kodi_episode_nfo(self.scope.profile(), base, number));
            let Some(name) = name else { continue };
            let path = folder.join(&name);
            if is_of_other(series, group, &path) {
                continue;
            }
            // Without the common file, whose blocks of the other episodes would come along.
            let (mut own, rest): (Vec<_>, Vec<_>) = files.drain(..).partition(|file| file.path == path);
            *files = rest;
            let is_damaged = |bytes: &[u8]| episodes::read(bytes, offset_at).map(|read| read.damaged);
            let is_of_another = olds.iter().any(|(old, ..)| *old == path);
            result = result.and(self.write(folder, &name, &mut own, is_damaged, |old, options| {
                let old = match same {
                    Some(index) => Some(&olds[index].1[..]),
                    None => old.filter(|_| !is_of_another),
                };
                episodes::write(std::slice::from_ref(nfo), &[], old, options)
            }));
            files.append(&mut own);
        }
        result
    }

    /// The files with the old and new numbers of the episodes that hold one episode only.
    fn single_nfos(
        &self,
        series: &Series,
        group: &[usize],
        folder: &Path,
        base: &str,
        nfos: &[EpisodeNfo],
    ) -> Vec<(PathBuf, Vec<u8>, Block)> {
        let numbers: BTreeSet<EpisodeNumber> =
            nfos.iter().flat_map(|nfo| [nfo.former_number, nfo.number]).flatten().collect();
        let paths = numbers
            .into_iter()
            .filter_map(|number| Some((folder.join(kodi_episode_nfo(self.scope.profile(), base, number)?), number)));
        let olds = paths.filter(|(path, _)| !is_of_other(series, group, path)).filter_map(|(path, number)| {
            let bytes = self.core.read_file(self.root, &path).ok().flatten()?;
            let read = episodes::read(&bytes, offset_at).ok().filter(|read| !read.damaged)?;
            let [old] = &read.nfo[..] else { return None };
            let block = Block { number: Some(number), ids: old.metadata.ids.clone() };
            Some((path, bytes, block))
        });
        olds.collect()
    }

    /// Fills gaps with what only the NFO files of the single episodes know, before they are written again: they can be newer
    /// than the last scan, and older versions of the app did not read them all.
    fn take_unread(
        &self,
        series: &mut Series,
        before: Option<&Series>,
        group: &[usize],
        folder: &Path,
        base: &str,
        files: &[MediaFile],
    ) {
        for index in group {
            let episode = &series.episodes[*index];
            let old = |id: EpisodeId| before.and_then(|before| before.episodes.iter().find(|stored| stored.id == id));
            let number_of = |old: &Episode| before.and_then(|before| before.number_of(old));
            let stored = old(episode.id);
            let (former, now) = (stored.and_then(number_of), series.number_of(episode));
            let is_other = stored.is_some_and(|stored| is_other_title(&stored.metadata.ids, &episode.metadata.ids));
            // The names have the numbers of before the change. A file of this name can be about another episode of it.
            let was_of_other = |number| {
                let mut others = group.iter().map(|index| series.episodes[*index].id).filter(|id| *id != episode.id);
                others.any(|id| old(id).and_then(number_of) == Some(number))
            };
            let unread = [former.filter(|_| !is_other), now.filter(|now| former != Some(*now) && !was_of_other(*now))];
            let stored = stored.map_or_else(|| episode.metadata.clone(), |stored| stored.metadata.clone());
            for number in unread.into_iter().flatten() {
                let Some(name) = kodi_episode_nfo(self.scope.profile(), base, number) else { continue };
                let path = folder.join(name);
                if is_of_other(series, group, &path) {
                    continue;
                }
                let old = self.core.read_file(self.root, &path).ok().flatten();
                let old = old.and_then(|bytes| block_of(episodes::read(&bytes, offset_at).ok()?.nfo, number));
                let Some(old) = old else { continue };
                let is_known = files.iter().any(|file| file.path == path && self.is_as_known(file));
                let episode = &mut series.episodes[*index];
                if !is_known || is_unread(&stored, &old.metadata) {
                    // As with the common file, the library is right: this only fills gaps that nobody made just now.
                    let mut settled = episode.locked.clone();
                    settled.fields.extend(episode.metadata.changed_since(&stored));
                    fill_gaps(&mut episode.metadata, old.metadata, &settled);
                }
            }
        }
    }

    fn is_as_known(&self, file: &MediaFile) -> bool {
        let metadata = self.root.resolve(&file.path).and_then(|path| Ok(path.metadata()?));
        metadata.is_ok_and(|now| (now.len(), modified_of(&now)) == (file.size, file.modified))
    }

    /// Kodi reads an NFO with the old number of an episode before the common one, so it goes to the Trash. Gives the
    /// paths. Only files that hold nothing but this episode, and that the library knows as they are.
    fn remove_old_numbers(
        &self,
        series: &Series,
        group: &[usize],
        former: &[EpisodeNumber],
        nfos: &[EpisodeNfo],
        base: &str,
        files: &[MediaFile],
    ) -> Result<Vec<PathBuf>, ErrorCode> {
        let episodes: Vec<&Episode> = group.iter().map(|index| &series.episodes[*index]).collect();
        // A video with one episode has none of these files.
        let now: Vec<EpisodeNumber> =
            episodes.iter().filter(|_| group.len() > 1).filter_map(|episode| series.number_of(episode)).collect();
        // Without all numbers, a file can be the only one that knows the number of its episode.
        let is_numbered = episodes.iter().all(|episode| series.number_of(episode).is_some());
        let kept: Vec<EpisodeNumber> =
            nfos.iter().filter(|nfo| nfo.number.is_none()).filter_map(|nfo| nfo.former_number).collect();
        let mut gone = Vec::new();
        for file in files.iter().filter(|file| file.role == FileRole::Nfo && !file.missing) {
            let name = file.path.file_name().and_then(OsStr::to_str);
            let number = name
                .and_then(|name| number_of_kodi_nfo(base, name))
                .filter(|number| !now.contains(number) && !kept.contains(number));
            let is_wanted = |number: &EpisodeNumber| kodi_episode_nfo(self.scope.profile(), base, *number).is_some();
            let number = number.filter(is_wanted);
            let Some(number) = number.filter(|_| self.is_as_known(file) && !is_of_other(series, group, &file.path))
            else {
                continue;
            };
            let Some(bytes) = self.core.read_file(self.root, &file.path)? else { continue };
            let Ok(read) = episodes::read(&bytes, offset_at) else { continue };
            let [old] = &read.nfo[..] else { continue };
            let is_same = |episode: &&Episode| {
                let (metadata, old) = (&episode.metadata, &old.metadata);
                old.ids.iter().any(|id| metadata.ids.contains(id))
                    || !old.title.is_empty() && old.title == metadata.title
            };
            if read.damaged || !(former.contains(&number) || is_numbered && episodes.iter().any(is_same)) {
                continue;
            }
            match self.core.move_to_trash(self.root, &file.path) {
                Ok(()) | Err(FileError::NotFound) => gone.push(file.path.clone()),
                Err(error) => return Err(error.code()),
            }
        }
        Ok(gone)
    }

    /// Writes the NFO of all episodes in a file. `former`: the numbers that it or its episodes had until now.
    pub fn episodes(
        &self,
        series: &mut Series,
        before: Option<&Series>,
        group: &[usize],
        former: &[EpisodeNumber],
    ) -> Result<(), ErrorCode> {
        let mut files: Vec<MediaFile> = series.episodes[group[0]].files.clone();
        let Some(folder) = videos(&files).next().and_then(|video| video.path.parent()).map(Path::to_owned) else {
            return Ok(());
        };
        let mut result = Ok(());
        let mut gone = Vec::new();
        let is_several =
            group.len() > 1 || !former.is_empty() && before.is_some_and(|before| had_several(before, &files));
        for base in video_bases(&files) {
            if is_several {
                self.take_unread(series, before, group, &folder, &base, &files);
            }
            let nfos: Vec<EpisodeNfo> = group.iter().map(|index| episode_of(series, before, *index, &base)).collect();
            let is_damaged = |bytes: &[u8]| episodes::read(bytes, offset_at).map(|read| read.damaged);
            let written = self.write(&folder, &episode_nfo(&base), &mut files, is_damaged, |old, options| {
                episodes::write(&nfos, former, old, options)
            });
            result = result.and(written);
            if is_several {
                let singles = if group.len() > 1 { &nfos[..] } else { &[] };
                let removed = self
                    .kodi_episodes(series, group, &folder, &base, singles, &mut files)
                    .and_then(|()| self.remove_old_numbers(series, group, former, &nfos, &base, &files));
                result = result.and(removed.map(|removed| gone.extend(removed)));
            }
        }
        files.retain(|file| !gone.contains(&file.path));
        for index in group {
            series.episodes[*index].files.retain(|file| !gone.contains(&file.path));
            take_nfos(&mut series.episodes[*index].files, &files);
        }
        result
    }
}

fn had_several(before: &Series, files: &[MediaFile]) -> bool {
    let has_video =
        |episode: &&Episode| videos(&episode.files).any(|video| videos(files).any(|now| now.path == video.path));
    before.episodes.iter().filter(has_video).nth(1).is_some()
}

/// The same name can be that of another video.
fn is_of_other(series: &Series, group: &[usize], nfo: &Path) -> bool {
    let mut others = (0..series.episodes.len()).filter(|index| !group.contains(index));
    others.any(|index| videos(&series.episodes[index].files).any(|video| video.path.with_extension("nfo") == nfo))
}

/// What a file with the number of an episode in its name says about it; Kodi goes by the name too.
pub(crate) fn block_of(mut nfos: Vec<EpisodeNfo>, number: EpisodeNumber) -> Option<EpisodeNfo> {
    if nfos.len() == 1 { nfos.pop() } else { nfos.into_iter().find(|nfo| nfo.number == Some(number)) }
}

/// `settled`: fields that stay as they are, also when they are empty.
fn fill_gaps(metadata: &mut EpisodeMetadata, mut found: EpisodeMetadata, settled: &LockedFields) {
    let is_other = |id: &ExternalId| metadata.ids.iter().any(|known| known.provider == id.provider && known != id);
    if !found.ids.iter().any(is_other) {
        found.keep_filled(metadata.clone());
        metadata.merge(found, settled);
    }
}

/// Whether an episode has no more than its file name says.
fn is_bare(metadata: &EpisodeMetadata) -> bool {
    let EpisodeMetadata { title, first_aired, ids, .. } = metadata.clone();
    *metadata == EpisodeMetadata { title, first_aired, ids, ..EpisodeMetadata::default() }
}

/// Whether an NFO that the library knows cannot have been read: nothing of it is there.
fn is_unread(stored: &EpisodeMetadata, nfo: &EpisodeMetadata) -> bool {
    is_bare(stored) && (!is_bare(nfo) || stored.title.is_empty() && !nfo.title.is_empty())
}

fn take_nfos(target: &mut Vec<MediaFile>, files: &[MediaFile]) {
    for file in files.iter().filter(|file| file.role == FileRole::Nfo) {
        match target.iter_mut().find(|known| known.path == file.path) {
            Some(known) => known.clone_from(file),
            None => target.push(file.clone()),
        }
    }
}

fn episode_of(series: &Series, before: Option<&Series>, index: usize, base: &str) -> EpisodeNfo {
    let (show, episode) = (&series.show, &series.episodes[index]);
    let former =
        before.and_then(|before| before.number_of(before.episodes.iter().find(|stored| stored.id == episode.id)?));
    let number = series.number_of(episode);
    EpisodeNfo {
        number,
        former_number: former.filter(|former| Some(*former) != number),
        display_number: episode.numbers.display,
        show_title: Some(show.metadata.title.clone()),
        studios: show.metadata.studios.clone(),
        certification: show.metadata.certification.clone(),
        metadata: episode.metadata.clone(),
        user: episode.user.clone(),
        locked: episode.locked.all,
        added: Some(episode.added),
        source: episode.source,
        original_filename: episode.original_filename.clone(),
        artwork: Vec::new(),
        media_info: media_info(&episode.files, Some(base)),
    }
}
