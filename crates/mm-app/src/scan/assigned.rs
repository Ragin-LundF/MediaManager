//! Keeps movies together whose videos the user put together or took apart, whatever the names of the files say.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, MovieId};
use mm_domain::movies::{Movie, MovieLayout};
use mm_scan::{Bases, FileChange, MovieGroup, ScannedFile, before_marker, stem};

use super::files::is_same_but_case;
use super::index::{self, FileIndex};
use crate::versions::label_versions;

/// The files of one movie.
pub struct Found {
    pub group: MovieGroup,
    /// Known already, because the user decided it.
    pub movie: Option<MovieId>,
    /// The scan alone would have grouped the files in another way, so its versions do not count.
    pub is_sorted: bool,
}

pub type ByHand = HashMap<MovieId, PathBuf>;

/// `by_hand`: the movies the user sorted, with their folders.
pub fn regroup(groups: Vec<MovieGroup>, by_hand: &ByHand, index: &FileIndex) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::with_capacity(groups.len());
    let mut places: HashMap<MovieId, usize> = HashMap::new();
    for group in groups {
        for next in divide(group, by_hand, index) {
            let place = next.movie.and_then(|movie| places.get(&movie).copied());
            if let Some(place) = place {
                combine(&mut found[place], next, by_hand);
            } else {
                places.extend(next.movie.map(|movie| (movie, found.len())));
                found.push(next);
            }
        }
    }
    found
}

/// Versions in several folders are one movie, which lies where it did.
fn combine(found: &mut Found, mut next: Found, by_hand: &ByHand) {
    let home = next.movie.and_then(|movie| by_hand.get(&movie));
    // Some volumes tell `Heat` from `heat`, so the exact name comes first.
    let nearness = |folder: &Path| home.map(|home| (home == folder, is_same_but_case(home, folder)));
    if nearness(&next.group.folder) > nearness(&found.group.folder) {
        std::mem::swap(found, &mut next);
    }
    found.group.files.append(&mut next.group.files);
}

/// Gives the movies of the user their videos, and the files named after them. The rest stays one group.
fn divide(group: MovieGroup, by_hand: &ByHand, index: &FileIndex) -> Vec<Found> {
    let same = |group| vec![Found { group, movie: None, is_sorted: false }];
    if by_hand.is_empty() {
        return same(group);
    }
    let of_user = |item: &ItemRef| match item {
        ItemRef::Movie(id) if by_hand.contains_key(id) => Some(*id),
        _ => None,
    };
    let videos: Vec<&ScannedFile> = index::videos(&group.files).collect();
    let mut movies: Vec<Option<MovieId>> =
        videos.iter().map(|video| owners(video, index).iter().find_map(of_user)).collect();

    let is_new = |video: &ScannedFile| owners(video, index).is_empty();
    let new: Vec<usize> =
        (0..videos.len()).filter(|video| movies[*video].is_none() && is_new(videos[*video])).collect();
    if let [replaced] = new[..] {
        movies[replaced] = index.gone_video_owners(&group.folder).find_map(|item| of_user(&item));
    }
    let known: HashSet<MovieId> = movies.iter().copied().flatten().collect();
    if known.is_empty() {
        return same(group);
    }
    // A new version of the only movie here. Next to anything else it may be the one that was taken away.
    let has_others = (0..videos.len()).any(|video| movies[video].is_none() && !new.contains(&video));
    if known.len() == 1 && !has_others {
        let movie = known.iter().next().copied();
        if index.gone_owners(&group.folder).all(|item| of_user(&item) == movie) {
            movies.fill(movie);
        }
    }

    let mut slots: Vec<Option<MovieId>> = Vec::new();
    let mut bases = Bases::default();
    let mut slot_of: HashMap<&Path, usize> = HashMap::new();
    for (video, movie) in videos.iter().zip(&movies) {
        let slot = slots.iter().position(|known| known == movie).unwrap_or_else(|| {
            slots.push(*movie);
            slots.len() - 1
        });
        slot_of.insert(&video.path, slot);
        add_bases(&mut bases, &video.path, video.part.is_some(), slot);
    }
    let slot_at_home = |is_same: fn(&Path, &Path) -> bool| {
        let home = |movie: &Option<MovieId>| movie.and_then(|movie| by_hand.get(&movie));
        slots.iter().position(|movie| home(movie).is_some_and(|folder| is_same(folder, &group.folder)))
    };
    // Files that belong to the folder rather than to one of the videos.
    let without_movie = slots.iter().position(Option::is_none);
    let shared = without_movie.or(slot_at_home(|a, b| a == b)).or(slot_at_home(is_same_but_case)).unwrap_or(0);
    let slot_of_file = |file: &ScannedFile| {
        let named = || bases.find(file.path.file_name()?.to_str()?);
        let owned = || {
            let owners = index.owners(file);
            slots.iter().position(|movie| movie.is_some_and(|movie| owners.contains(&ItemRef::Movie(movie))))
        };
        slot_of.get(&*file.path).copied().or_else(named).or_else(owned).unwrap_or(shared)
    };
    let file_slots: Vec<usize> = group.files.iter().map(slot_of_file).collect();

    let is_plain = matches!(group.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder);
    let layout = if slots.len() > 1 && is_plain { MovieLayout::SharedFolder } else { group.layout };
    let mut found: Vec<Found> = slots
        .into_iter()
        .map(|movie| {
            let group =
                MovieGroup { folder: group.folder.clone(), layout, parsed: group.parsed.clone(), files: Vec::new() };
            Found { group, movie, is_sorted: true }
        })
        .collect();
    for (file, slot) in group.files.into_iter().zip(file_slots) {
        found[slot].group.files.push(file);
    }
    found
}

/// Names that files of the video start with.
pub fn add_bases(bases: &mut Bases, video: &Path, is_part: bool, slot: usize) {
    let Some(name) = video.file_name().and_then(|name| name.to_str()).map(stem) else { return };
    bases.add(name, slot);
    if let Some(whole) = before_marker(name).filter(|_| is_part) {
        bases.add(whole, slot);
    }
}

fn owners<'a>(video: &ScannedFile, index: &FileIndex<'a>) -> &'a [ItemRef] {
    match video.change {
        FileChange::New => index.former_owners(video),
        FileChange::Changed(_) | FileChange::Unchanged(_) => index.owners(video),
    }
}

/// Whether the movie still has a video in its folder, although the scan found another one elsewhere.
pub fn is_at_home(movie: &Movie, group: &MovieGroup, index: &FileIndex) -> bool {
    let is_there = |file: &&MediaFile| {
        file.role == FileRole::Video && movie.is_home(&file.path) && !file.missing && !index.is_gone(file.id)
    };
    let mut home = movie.files.iter().filter(is_there).peekable();
    if movie.folder == group.folder || home.peek().is_none() {
        return false;
    }
    // With the same video in it, this is the folder under a name in another case.
    let is_in_group = |file: &MediaFile| {
        group
            .files
            .iter()
            .any(|found| matches!(found.change, FileChange::Changed(id) | FileChange::Unchanged(id) if id == file.id))
    };
    !(is_same_but_case(&movie.folder, &group.folder) && home.any(is_in_group))
}

/// The user named the versions; a scan only names new ones.
pub fn keep_versions(files: &mut [MediaFile], old: &[MediaFile]) {
    for file in files.iter_mut().filter(|file| file.role == FileRole::Video) {
        if let Some(old) = old.iter().find(|old| old.id == file.id) {
            file.version.clone_from(&old.version);
        }
    }
    label_versions(files);
}

#[cfg(test)]
mod tests {
    use mm_domain::files::KnownFile;
    use mm_domain::ids::{MediaFileId, RootId, Timestamp};
    use mm_domain::parsed::ParsedName;

    use super::*;

    const MOVIE: MovieId = MovieId(1);

    fn group(folder: &str, id: i64) -> MovieGroup {
        let video = ScannedFile {
            path: Path::new(folder).join(format!("{id}.mkv")),
            role: FileRole::Video,
            size: 1,
            modified: Timestamp(1),
            part: None,
            version: None,
            change: FileChange::Unchanged(MediaFileId(id)),
        };
        let (layout, parsed) = (MovieLayout::OwnFolder, ParsedName::default());
        MovieGroup { folder: folder.into(), layout, parsed, files: vec![video] }
    }

    /// A volume that tells upper from lower case can have both folders.
    #[test]
    fn a_merged_movie_stays_in_its_folder_beside_one_in_another_case() {
        let known = [("Heat/1.mkv", 1), ("heat/2.mkv", 2)].map(|(path, id)| KnownFile {
            id: MediaFileId(id),
            root_id: RootId(1),
            path: path.into(),
            role: FileRole::Video,
            size: 1,
            modified: Timestamp(1),
            missing: false,
            owners: vec![ItemRef::Movie(MOVIE)],
        });
        let by_hand = ByHand::from([(MOVIE, "Heat".into())]);
        for (first, second) in [(("Heat", 1), ("heat", 2)), (("heat", 2), ("Heat", 1))] {
            let groups = vec![group(first.0, first.1), group(second.0, second.1)];
            let index = FileIndex::new(&known, &[], groups.iter().flat_map(|group| &group.files));
            let found = regroup(groups, &by_hand, &index);
            assert_eq!(found.len(), 1);
            assert_eq!((found[0].group.folder.as_path(), found[0].group.files.len()), (Path::new("Heat"), 2));
        }
    }
}
