//! The tracks of an album in the order the page shows them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::music::{Album, TagProblem, Track, VARIOUS_ARTISTS};

use crate::app::i18n::{number, t, tr};
use crate::ui::library::play_time;

/// A line below the head of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// Place in [`Tracks::discs`].
    Disc(usize),
    /// Place in [`Tracks::list`].
    Track(usize),
}

pub struct Disc {
    /// `None` if nobody knows.
    pub number: Option<u32>,
    pub count: usize,
    pub seconds: u32,
}

/// What stands beside the title of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Nothing,
    Artist,
    /// Tells tracks with the same number apart.
    File,
}

pub struct Tracks {
    pub list: Vec<Track>,
    pub discs: Vec<Disc>,
    pub lines: Vec<Line>,
    pub beside: Beside,
}

impl Tracks {
    pub fn new(album: &Album, artist: &str, mut list: Vec<Track>) -> Self {
        let is_missing = |track: &Track| audio_file(track).is_none_or(|file| file.missing);
        // The library does not count deleted tracks either, unless there are no others.
        if !list.iter().all(is_missing) {
            list.retain(|track| !is_missing(track));
        }
        let has = |problem| album.tag_problems.contains(&problem);
        let mut discs: Vec<Disc> = Vec::new();
        let mut lines = Vec::with_capacity(list.len() + 1);
        for (index, track) in list.iter().enumerate() {
            if discs.last().is_none_or(|disc| disc.number != track.disc) {
                lines.push(Line::Disc(discs.len()));
                discs.push(Disc { number: track.disc, count: 0, seconds: 0 });
            }
            if let Some(disc) = discs.last_mut() {
                disc.count += 1;
                disc.seconds += seconds(track);
            }
            lines.push(Line::Track(index));
        }
        // One disc needs no name.
        if discs.len() == 1 && !has(TagProblem::DiscUnknown) {
            lines.remove(0);
        }
        let beside = if has(TagProblem::DiscUnknown) || has(TagProblem::SameNumber) {
            Beside::File
        } else if artist == VARIOUS_ARTISTS {
            Beside::Artist
        } else {
            Beside::Nothing
        };
        Self { list, discs, lines, beside }
    }

    /// The line of the disc that the line at `index` belongs to.
    pub fn disc_line(&self, index: usize) -> Option<usize> {
        self.lines[..=index].iter().rposition(|line| matches!(line, Line::Disc(_)))
    }

    pub fn line_of(&self, track: usize) -> Option<usize> {
        self.lines.iter().position(|line| *line == Line::Track(track))
    }

    pub fn seconds(&self) -> u32 {
        self.list.iter().map(seconds).sum()
    }

    pub fn size(&self) -> u64 {
        self.list.iter().filter_map(audio_file).map(|file| file.size).sum()
    }

    /// "FLAC, MP3", or "MP3 · 320 kbit/s" where all tracks agree.
    pub fn format(&self) -> String {
        let known: Vec<_> = self.list.iter().filter_map(|track| track.audio.as_ref()).collect();
        let mut names: Vec<&str> = Vec::new();
        for audio in &known {
            if !names.contains(&audio.name.as_str()) {
                names.push(&audio.name);
            }
        }
        let Some(first) = known.first().filter(|_| names.len() == 1) else { return names.join(", ") };
        let quality = match (first.lossless, first.bit_depth, first.sample_rate, first.bitrate) {
            (true, Some(bits), Some(rate), _)
                if known.iter().all(|audio| (audio.bit_depth, audio.sample_rate) == (Some(bits), Some(rate))) =>
            {
                Some(format!("{bits} bit, {} kHz", f64::from(rate) / 1000.))
            }
            (false, _, _, Some(bitrate)) if known.iter().all(|audio| audio.bitrate == Some(bitrate)) => {
                Some(format!("{bitrate} kbit/s"))
            }
            _ => None,
        };
        names.into_iter().map(str::to_owned).chain(quality).collect::<Vec<_>>().join(" · ")
    }

    /// Discs and numbers that several tracks share, and how many do.
    pub fn twins(&self) -> Vec<(Option<u32>, u32, usize)> {
        let mut counts = BTreeMap::new();
        for track in self.list.iter().filter(|track| track.audio.is_some()) {
            if let Some(number) = track.number {
                *counts.entry((track.disc, number)).or_insert(0) += 1;
            }
        }
        let shared = counts.into_iter().filter(|(_, count)| *count > 1);
        shared.map(|((disc, number), count)| (disc, number, count)).collect()
    }
}

impl Disc {
    /// "Disc 2 · 21 tracks · 1:13:44"
    pub fn text(&self) -> String {
        let name = self.number.map_or_else(|| t("music.disc_unknown").to_owned(), disc_text);
        format!("{name} · {} · {}", tracks_text(self.count), play_time(self.seconds))
    }
}

pub fn disc_text(disc: u32) -> String {
    tr("music.disc", &[("n", &disc)])
}

pub fn tracks_text(count: usize) -> String {
    tr(if count == 1 { "music.one_track" } else { "music.count_tracks" }, &[("n", &number(count))])
}

pub fn audio_file(track: &Track) -> Option<&MediaFile> {
    track.files.iter().find(|file| file.role == FileRole::Audio)
}

/// Relative to the root.
fn path(track: &Track) -> &Path {
    audio_file(track).map_or(Path::new(""), |file| &file.path)
}

/// Relative to the folder of the album.
pub fn file_name(track: &Track, album: &Album) -> PathBuf {
    let path = path(track);
    path.strip_prefix(&album.folder).unwrap_or(path).to_owned()
}

fn seconds(track: &Track) -> u32 {
    track.audio.as_ref().map_or(0, |audio| audio.duration_seconds)
}

/// "Disc 2, track 7, title, artist, 4:12". `file` tells it apart from others with the same number.
pub fn spoken(track: &Track, artist: &str, file: Option<String>) -> String {
    let artist = track.tags.artist.as_deref().unwrap_or(artist);
    let length = track
        .audio
        .as_ref()
        .map_or_else(|| t("music.unreadable").to_owned(), |audio| play_time(audio.duration_seconds));
    let parts = [
        track.disc.map(disc_text),
        track.number.map(|number| tr("music.track", &[("n", &number)])),
        Some(track.title.clone()),
        Some(artist.to_owned()),
        Some(length),
        file,
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{AlbumId, ArtistId, LibraryId, MediaFileId, RootId, Timestamp, TrackId};
    use mm_domain::locks::LockedFields;
    use mm_domain::music::{AlbumMetadata, AudioFormat, TrackTags};

    use super::*;

    fn tracks(problems: &[TagProblem], places: &[(Option<u32>, u32)]) -> Tracks {
        let album = Album {
            id: AlbumId(1),
            library_id: LibraryId(1),
            artist_id: ArtistId(1),
            root_id: RootId(1),
            folder: "Dawn".into(),
            metadata: AlbumMetadata::default(),
            locked: LockedFields::default(),
            tag_problems: problems.to_vec(),
            added: Timestamp(0),
            files: Vec::new(),
        };
        let track = |(index, (disc, number)): (usize, &(Option<u32>, u32))| Track {
            id: TrackId(1),
            album_id: Some(album.id),
            root_id: RootId(1),
            disc: *disc,
            number: Some(*number),
            title: "Song".to_owned(),
            tags: TrackTags::default(),
            audio: Some(AudioFormat {
                name: "FLAC".to_owned(),
                lossless: true,
                duration_seconds: 60,
                bitrate: None,
                sample_rate: None,
                bit_depth: None,
                channels: None,
            }),
            files: vec![MediaFile {
                id: MediaFileId(1),
                root_id: RootId(1),
                path: format!("Dawn/{index}.flac").into(),
                role: FileRole::Audio,
                size: 1,
                modified: Timestamp(0),
                part: None,
                version: None,
                info: None,
                missing: false,
            }],
        };
        Tracks::new(&album, "Foxes", places.iter().enumerate().map(track).collect())
    }

    fn discs(tracks: &Tracks) -> Vec<(Option<u32>, usize)> {
        tracks.discs.iter().map(|disc| (disc.number, disc.count)).collect()
    }

    #[test]
    fn a_copy_leaves_the_discs_as_they_are() {
        let places = [(Some(1), 1), (Some(1), 1), (Some(1), 2), (Some(2), 1), (Some(3), 1)];
        let tracks = tracks(&[TagProblem::SameNumber], &places);
        assert_eq!(discs(&tracks), [(Some(1), 3), (Some(2), 1), (Some(3), 1)]);
        assert_eq!(tracks.twins(), [(Some(1), 1, 2)], "the same number on another disc is none");
        assert_eq!(tracks.beside, Beside::File);
    }

    #[test]
    fn tracks_of_an_unknown_disc_have_a_group_of_their_own() {
        let some = tracks(&[TagProblem::DiscUnknown], &[(Some(1), 1), (Some(2), 1), (None, 3)]);
        assert_eq!(discs(&some), [(Some(1), 1), (Some(2), 1), (None, 1)]);
        assert_eq!(some.twins().len(), 0);

        let all = tracks(&[TagProblem::DiscUnknown], &[(None, 1), (None, 1), (None, 2)]);
        assert_eq!((discs(&all), all.lines[0]), (vec![(None, 3)], Line::Disc(0)));
        assert_eq!(all.twins(), [(None, 1, 2)]);
    }

    #[test]
    fn one_disc_has_no_name() {
        for disc in [None, Some(1)] {
            assert_eq!(tracks(&[], &[(disc, 1), (disc, 2)]).lines, [Line::Track(0), Line::Track(1)]);
        }
    }

    #[test]
    fn a_file_name_is_spoken_when_it_tells_tracks_apart() {
        let tracks = tracks(&[], &[(Some(1), 7)]);
        let spoken = spoken(&tracks.list[0], "Foxes", Some("CD/7.flac".to_owned()));
        assert!(spoken.ends_with("Song, Foxes, 1:00, CD/7.flac"), "{spoken}");
    }
}
