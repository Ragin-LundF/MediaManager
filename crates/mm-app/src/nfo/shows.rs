use std::path::Path;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::jobs::ErrorCode;
use mm_naming::names::{episode_nfo, season_nfo, show_nfo, video_bases};
use mm_nfo::tv::episodes::EpisodeNfo;
use mm_nfo::tv::seasons::SeasonNfo;
use mm_nfo::tv::shows::{SeasonText, ShowNfo};
use mm_nfo::tv::{episodes, seasons, shows};

use super::Writer;
use super::movies::media_info;
use crate::items::videos;
use crate::scan::offset_at;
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

    /// Writes the one NFO of all episodes in a file.
    pub fn episodes(&self, series: &mut Series, group: &[usize]) -> Result<(), ErrorCode> {
        let mut files: Vec<MediaFile> = series.episodes[group[0]].files.clone();
        let Some(folder) = videos(&files).next().and_then(|video| video.path.parent()).map(Path::to_owned) else {
            return Ok(());
        };
        let mut result = Ok(());
        for base in video_bases(&files) {
            let nfos: Vec<EpisodeNfo> = group.iter().map(|index| episode_of(series, *index, &base)).collect();
            let is_damaged = |bytes: &[u8]| episodes::read(bytes, offset_at).map(|read| read.damaged);
            let written = self.write(&folder, &episode_nfo(&base), &mut files, is_damaged, |old, options| {
                episodes::write(&nfos, old, options)
            });
            result = result.and(written);
        }
        for index in group {
            take_nfos(&mut series.episodes[*index].files, &files);
        }
        result
    }
}

fn take_nfos(target: &mut Vec<MediaFile>, files: &[MediaFile]) {
    for file in files.iter().filter(|file| file.role == FileRole::Nfo) {
        match target.iter_mut().find(|known| known.path == file.path) {
            Some(known) => known.clone_from(file),
            None => target.push(file.clone()),
        }
    }
}

fn episode_of(series: &Series, index: usize, base: &str) -> EpisodeNfo {
    let (show, episode) = (&series.show, &series.episodes[index]);
    EpisodeNfo {
        number: episode.numbers.in_order(show.order),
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
