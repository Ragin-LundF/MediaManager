//! Groups the files of a music library: a folder with audio files is an album, and disc folders belong to it.

mod artists;
mod facts;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::music::{ALBUM_NFO, ARTIST_NFO};
use mm_parser::classify;
use regex::Regex;

pub use artists::{AlbumPlace, artist_folders, is_clear_name};
pub use facts::{AlbumFacts, album_facts, fill_in_disc, name_tracks, share_an_album, title_of};
pub use mm_domain::music::artist_key;

use crate::folders::{Disc, File, Folder};
use crate::result::{AlbumGroup, FolderGroup, RootScan, ScannedFile, TrackGroup};
use crate::snapshot::Vanished;
use crate::{ScanRequest, names};

/// The prefixes of Jellyfin. A number has to follow: "Disco" is no disc.
static DISC_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
    names::pattern(
        r"(?i)^(?:(cd|disc|disk|digital media)|vol|volume|part|act)[ ._-]*([0-9]{1,3})(?:[^\p{Alphabetic}0-9].*)?$",
    )
});

/// Albums with changes, and those the library has not as they are now: another album beside it can make a disc an album.
/// Whether loose tracks are one depends on their tags, so these are always given.
pub(crate) fn group(root: &Folder, vanished: &Vanished, request: &ScanRequest<'_>) -> RootScan {
    let known = request.folders.iter().filter(|album| album.root_id == request.root.id);
    let known = known.map(|album| album.folder.as_path()).collect();
    let mut grouping = Grouping { vanished, known, scan: RootScan::default() };
    grouping.folder(root);
    grouping.scan
}

struct Grouping<'a> {
    vanished: &'a Vanished,
    /// Folders of the albums the library has.
    known: HashSet<&'a Path>,
    scan: RootScan,
}

impl Grouping<'_> {
    fn folder(&mut self, folder: &Folder) {
        let has_tracks = folder.files.iter().any(is_audio);
        let (with_audio, without): (Vec<_>, Vec<_>) = folder.folders.iter().partition(|child| holds_audio(child));
        // "Vol. 1" can also be an album of its own, so such names only count when nothing speaks against it.
        let all_are_discs = with_audio.iter().all(|child| disc_of(&child.name).is_some());
        let is_disc = |child: &Folder| {
            !folder.is_root()
                && disc_of(&child.name).is_some_and(|(_, is_certain)| is_certain || has_tracks || all_are_discs)
        };
        let (discs, nested): (Vec<_>, Vec<_>) = with_audio.into_iter().partition(|child| is_disc(child));

        let is_loose = has_tracks && (folder.is_root() || !nested.is_empty());
        let is_album = has_tracks || !discs.is_empty();
        let has_news = is_loose || self.vanished.is_touched(folder) || !self.known.contains(folder.path.as_path());
        if is_album && has_news {
            self.scan.albums.push(album(folder, &discs, &without, is_loose));
        }
        if !is_album || is_loose {
            self.add_folder(folder, &[discs, without].concat(), is_loose);
        }
        for child in nested {
            self.folder(child);
        }
    }

    /// An image in the folder of an album is its cover, one beside album folders shows the artist. The other files are
    /// only there to be known.
    fn add_folder(&mut self, folder: &Folder, others: &[&Folder], is_loose: bool) {
        let album = self.scan.albums.last().filter(|_| is_loose);
        let of_album: HashSet<_> = album.into_iter().flat_map(AlbumGroup::all_files).map(|file| &file.path).collect();
        let is_useful = |file: &&File| {
            (file.disc != Disc::No || names::is_useful(&file.name, LibraryKind::Music))
                && !of_album.contains(&file.path)
        };
        let own = folder.files.iter().filter(is_useful).map(|file| {
            let role = role_of(file);
            let is_of_artist = names::folded(&file.name) == ARTIST_NFO || matches!(role, FileRole::Artwork(_));
            file.scanned(if is_of_artist { role } else { FileRole::Other }, None, None)
        });
        let others = others.iter().flat_map(|other| other.all_files(&|_| false)).map(|(_, file)| file);
        let others = others.filter(is_useful).map(|file| file.scanned(FileRole::Other, None, None));
        let files: Vec<_> = own.chain(others).collect();
        if !files.is_empty() {
            self.scan.folders.push(FolderGroup { folder: folder.path.clone(), files });
        }
    }
}

fn album(folder: &Folder, discs: &[&Folder], others: &[&Folder], is_loose: bool) -> AlbumGroup {
    let mut album = AlbumGroup { folder: folder.path.clone(), tracks: Vec::new(), files: Vec::new(), is_loose };
    album.add_files(folder.files.iter().map(|file| (file, role_of(file))), None);
    for disc in discs {
        let number = disc_of(&disc.name).map(|(number, _)| number);
        let files = disc.all_files(&|_| false);
        album.add_files(files.into_iter().map(|(_, file)| (file, role_in_disc(file))), number);
    }
    if is_loose {
        // The others in a folder with several albums may belong to any of them.
        album.files.retain(|file| {
            file.path.file_name().is_some_and(|name| names::folded(&name.to_string_lossy()) == ALBUM_NFO)
        });
    } else {
        for (_, file) in others.iter().flat_map(|other| other.all_files(&|_| false)) {
            album.add_files([(file, role_below(file))].into_iter(), None);
        }
    }
    album
}

impl AlbumGroup {
    /// Lyrics go to the track with the same name beside them.
    fn add_files<'a>(&mut self, files: impl Iterator<Item = (&'a File, FileRole)>, disc: Option<u8>) {
        let (audio, others): (Vec<_>, Vec<_>) = files.partition(|(_, role)| *role == FileRole::Audio);
        let first = self.tracks.len();
        self.tracks.extend(
            audio
                .into_iter()
                .map(|(file, role)| TrackGroup { audio: file.scanned(role, disc, None), lyrics: Vec::new() }),
        );
        for (file, role) in others {
            let is_text = names::folded(&file.name).strip_suffix(".txt").is_some();
            let path = file.path.with_file_name(names::stem(&file.name));
            let track = (is_text || role == FileRole::Lyrics)
                .then(|| self.tracks[first..].iter_mut().find(|track| stem_path(&track.audio) == path))
                .flatten();
            match track {
                Some(track) => track.lyrics.push(file.scanned(FileRole::Lyrics, None, None)),
                None => self.files.push(file.scanned(role, None, None)),
            }
        }
    }
}

fn stem_path(file: &ScannedFile) -> PathBuf {
    let name = file.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    file.path.with_file_name(names::stem(name))
}

/// Number in the name of a disc folder, and whether the word means nothing but a disc.
fn disc_of(name: &str) -> Option<(u8, bool)> {
    let captures = DISC_FOLDER.captures(name)?;
    Some((captures.get(2)?.as_str().parse().ok()?, captures.get(1).is_some()))
}

fn role_of(file: &File) -> FileRole {
    classify(&file.name, LibraryKind::Music)
}

/// Media servers take the images and the NFO of an album only from its own folder.
fn role_in_disc(file: &File) -> FileRole {
    match role_of(file) {
        role @ (FileRole::Audio | FileRole::Lyrics) => role,
        _ => FileRole::Other,
    }
}

fn role_below(file: &File) -> FileRole {
    let is_fanart = file.path.parent().is_some_and(is_extrafanart) && names::is_image(&file.name);
    if is_fanart { FileRole::Artwork(ArtworkKind::Extrafanart) } else { FileRole::Other }
}

fn is_extrafanart(folder: &Path) -> bool {
    folder.file_name().and_then(|name| name.to_str()).is_some_and(|name| names::folded(name) == "extrafanart")
}

fn is_audio(file: &File) -> bool {
    role_of(file) == FileRole::Audio
}

fn holds_audio(folder: &Folder) -> bool {
    folder.files.iter().any(is_audio) || folder.folders.iter().any(holds_audio)
}
