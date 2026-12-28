use std::mem;

use mm_domain::files::FileRole;
use mm_domain::profile::Profile;
use mm_naming::names::{ImageOwner, recognize_show_image};
use mm_scan::{ScannedFile, SeasonGroup, ShowGroup};

use super::super::index;

/// Finds images with names only the profile of the user knows and hands them to the item they belong to.
pub fn recognize(profile: &Profile, group: &mut ShowGroup) {
    let folder = group.folder.clone();
    let path_of = |file: &ScannedFile| Some(file.path.strip_prefix(&folder).ok()?.to_str()?.to_owned());
    let videos: Vec<(usize, String)> = group
        .episodes
        .iter()
        .enumerate()
        .flat_map(|(index, episode)| {
            index::videos(&episode.files).filter_map(move |video| Some((index, path_of(video)?)))
        })
        .collect();
    let video_paths: Vec<&str> = videos.iter().map(|(_, path)| path.as_str()).collect();
    let recognize = |file: &ScannedFile| recognize_show_image(profile, &path_of(file)?, &video_paths);

    for file in mem::take(&mut group.files) {
        let image = if file.role == FileRole::Other { recognize(&file) } else { None };
        let Some(image) = image else {
            group.files.push(file);
            continue;
        };
        let file = ScannedFile { role: FileRole::Artwork(image.kind), ..file };
        match image.owner {
            ImageOwner::Show => group.files.push(file),
            ImageOwner::Episode(video) => group.episodes[videos[video].0].files.push(file),
            ImageOwner::Season(season) => match group.seasons.iter_mut().find(|known| known.season == season) {
                Some(known) => known.files.push(file),
                None => group.seasons.push(SeasonGroup { season, files: vec![file] }),
            },
        }
    }
    let of_seasons = group.seasons.iter_mut().flat_map(|season| &mut season.files);
    let of_episodes = group.episodes.iter_mut().flat_map(|episode| &mut episode.files);
    for file in of_seasons.chain(of_episodes).filter(|file| file.role == FileRole::Other) {
        if let Some(image) = recognize(file) {
            file.role = FileRole::Artwork(image.kind);
        }
    }
}
