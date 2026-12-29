//! Which folder is the one of an artist. All others above an album are categories.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mm_domain::music::{VARIOUS_ARTISTS, artist_key};

use crate::names;

/// Folders between an artist and its albums, for media servers as well.
const GROUPING: &[&str] = &[
    "albums",
    "alben",
    "singles",
    "eps",
    "ep",
    "live",
    "compilations",
    "remixes",
    "bootlegs",
    "demos",
    "broadcasts",
    "mixtapes",
    "soundtracks",
    "others",
    "other",
    "anthologies",
    "splits",
];

/// An album in one root folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumPlace {
    /// Relative to the root.
    pub folder: PathBuf,
    /// The [`artist_key`] of its artist.
    pub artist: String,
}

/// The folders of artists with their [`artist_key`]. An artist can have several; the best one comes first.
///
/// `albums`: all of one root. The folder of an artist is the nearest one above the album that has the name, else the
/// parent if at least two albums and nothing by others lie in it.
#[must_use]
pub fn artist_folders(albums: &[AlbumPlace]) -> Vec<(PathBuf, String)> {
    // Number of albums at or below a folder; `None` for the artist when there are several.
    let mut below: HashMap<&Path, (Option<&str>, usize)> = HashMap::new();
    for album in albums {
        for folder in album.folder.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
            let (artist, count) = below.entry(folder).or_insert((Some(&album.artist), 0));
            *artist = artist.filter(|artist| *artist == album.artist);
            *count += 1;
        }
    }
    let various = artist_key(VARIOUS_ARTISTS);
    let mut found: HashMap<&Path, (&str, bool, usize)> = HashMap::new();
    for album in albums {
        let above = || album.folder.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty());
        let named = above().find(|folder| artist_key(&name_of(folder)) == album.artist);
        let Some(parent) = named.or_else(|| above().find(|folder| !is_grouping(folder))) else { continue };
        let has_name = named.is_some();
        let (only, count) = below.get(parent).copied().unwrap_or_default();
        if has_name || only.is_some() && count > 1 && album.artist != various {
            found.insert(parent, (&album.artist, has_name, count));
        }
    }
    let mut found: Vec<_> = found.into_iter().collect();
    found.sort_by(|(a, (_, a_named, a_count)), (b, (_, b_named, b_count))| {
        (b_named, b_count).cmp(&(a_named, a_count)).then_with(|| a.cmp(b))
    });
    found.into_iter().map(|(folder, (artist, ..))| (folder.to_owned(), artist.to_owned())).collect()
}

/// Whether media servers know a folder with this name as the one of an album or artist.
#[must_use]
pub fn is_clear_name(name: &str) -> bool {
    super::disc_of(name).is_none() && !is_grouping(Path::new(name)) && !names::is_ignored_folder(name)
}

fn is_grouping(folder: &Path) -> bool {
    GROUPING.contains(&names::folded(&name_of(folder)).as_str())
}

fn name_of(folder: &Path) -> String {
    folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(albums: &[(&str, &str)]) -> Vec<(String, String)> {
        let place = |(folder, artist): &(&str, &str)| AlbumPlace { folder: folder.into(), artist: artist_key(artist) };
        let found = artist_folders(&albums.iter().map(place).collect::<Vec<_>>());
        found.into_iter().map(|(folder, artist)| (folder.display().to_string(), artist)).collect()
    }

    #[test]
    fn a_folder_with_the_name_or_only_albums_of_one_artist_is_his() {
        let is = |folder: &str, artist: &str| (folder.to_owned(), artist.to_owned());
        assert_eq!(folders(&[("[Rock]/The Foxes/[2001] One", "Foxes")]), [is("[Rock]/The Foxes", "foxes")]);
        assert_eq!(folders(&[("[Rock]/Foxes/Live/[2001] One", "Foxes")]), [is("[Rock]/Foxes", "foxes")]);
        let in_group = [("Foxes/[Albums]/One", "Foxes"), ("Foxes/[Albums]/Two", "Foxes")];
        assert_eq!(folders(&in_group), [is("Foxes", "foxes")]);
        assert_eq!(folders(&[("Rock/One", "Foxes"), ("Rock/Two", "Foxes")]), [is("Rock", "foxes")]);
        // A category: one album only, two artists, or others further below.
        assert_eq!(folders(&[("Rock/One", "Foxes")]), []);
        assert_eq!(folders(&[("Rock/One", "Foxes"), ("Rock/Two", "Wolves")]), []);
        let nested = [("Rock/One", "Foxes"), ("Rock/Two", "Foxes"), ("Rock/Wolves/Three", "Wolves")];
        assert_eq!(folders(&nested), [is("Rock/Wolves", "wolves")]);
        assert_eq!(folders(&[("Mix/One", "Various Artists"), ("Mix/Two", "Various Artists")]), []);
        assert_eq!(folders(&[("One", "Foxes")]), []);
        // The folder with the name comes first.
        let two = [("A/One", "Foxes"), ("A/Two", "Foxes"), ("Foxes/Three", "Foxes")];
        assert_eq!(folders(&two), [is("Foxes", "foxes"), is("A", "foxes")]);
    }
}
