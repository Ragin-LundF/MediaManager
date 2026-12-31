//! Reads tags and technical data of generated audio files.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

#[path = "common/audio.rs"]
mod audio;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::AudioFormat;
use mm_domain::music::TrackTags;
use mm_probe::{PictureKind, TagError, find_program};
use tempfile::TempDir;

fn file(folder: &TempDir, name: &str, content: &[u8]) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn read_tags(path: &Path) -> Result<(TrackTags, AudioFormat), TagError> {
    mm_probe::read_tags(path, &AtomicBool::new(false))
}

const TAGS: &audio::Tags<'_> = &[
    ("TITLE", "Grünes Licht"),
    ("ARTIST", "The Foxes"),
    ("ALBUM", "Long Night (Disc 2)"),
    ("ALBUMARTIST", "Foxes"),
    ("DISCNUMBER", "2/3"),
    ("TRACKNUMBER", "02/21"),
    ("DATE", "2003-05-01"),
    ("GENRE", "Rock; Metal"),
];

fn expected() -> TrackTags {
    let some = |text: &str| Some(text.to_owned());
    TrackTags {
        title: some("Grünes Licht"),
        artist: some("The Foxes"),
        album: some("Long Night (Disc 2)"),
        album_artist: some("Foxes"),
        disc: Some(2),
        number: Some(2),
        year: Some(2003),
        genres: vec!["Rock".to_owned(), "Metal".to_owned()],
        label: None,
        ids: Vec::new(),
    }
}

#[test]
fn tags_and_format_are_read() {
    let folder = tempfile::tempdir().unwrap();
    let (tags, format) = read_tags(&file(&folder, "a.MP3", &audio::mp3(TAGS, 380))).unwrap();
    assert_eq!(tags, expected());
    assert_eq!((format.name.as_str(), format.lossless, format.duration_seconds), ("MP3", false, 10));
    assert_eq!((format.bitrate, format.sample_rate, format.channels), (Some(128), Some(44_100), Some(2)));

    let id = "11111111-2222-3333-4444-555555555555";
    let more = [TAGS, &[("LABEL", "Den"), ("MUSICBRAINZ_ALBUMID", id), ("MUSICBRAINZ_ALBUMARTISTID", "x; y")]].concat();
    let (tags, format) = read_tags(&file(&folder, "a.flac", &audio::flac(&more, 200))).unwrap();
    let ids = vec![ExternalId { provider: Provider::MusicBrainzAlbum, value: id.to_owned() }];
    assert_eq!(tags, TrackTags { label: Some("Den".to_owned()), ids, ..expected() });
    assert_eq!((format.name.as_str(), format.lossless, format.duration_seconds), ("FLAC", true, 200));
    assert_eq!(format.bit_depth, Some(16));
}

#[test]
fn an_odd_text_in_an_old_tag_at_the_end_hides_nothing_else() {
    let mut ape = b"APETAGEX".to_vec();
    let item = [&4_u32.to_le_bytes()[..], &[0; 4], b"Comment\0", b"a\xfc b"].concat();
    let size = u32::try_from(item.len() + 32).unwrap();
    for number in [2000, size, 1, 0, 0, 0] {
        ape.extend(number.to_le_bytes());
    }
    let content = [audio::mp3(TAGS, 380), item, ape].concat();
    let folder = tempfile::tempdir().unwrap();
    let (tags, format) = read_tags(&file(&folder, "a.mp3", &content)).unwrap();
    assert_eq!((tags, format.duration_seconds, format.bitrate), (expected(), 10, Some(128)));
}

#[test]
fn damaged_files_are_reported_and_never_crash() {
    let folder = tempfile::tempdir().unwrap();
    let whole = [("cut.flac", audio::flac(TAGS, 9)), ("cut.mp3", audio::mp3(TAGS, 3))];
    for (name, content) in &whole {
        for length in 0..content.len().min(400) {
            let _ = read_tags(&file(&folder, name, &content[..length]));
        }
    }
    for (name, content) in [("empty.mp3", &b""[..]), ("noise.flac", &[7; 5000]), ("cut.flac", &whole[0].1[..60])] {
        let result = read_tags(&file(&folder, name, content));
        assert!(matches!(result, Err(TagError::Damaged(_))), "{name}: {result:?}");
    }
    assert!(matches!(read_tags(&file(&folder, "a.wma", &[7; 5000])), Err(TagError::Unsupported)));
    assert!(matches!(read_tags(&folder.path().join("none.mp3")), Err(TagError::Io(_))));
}

#[test]
fn a_compressed_frame_is_reported_and_never_unpacked() {
    let folder = tempfile::tempdir().unwrap();
    // `TPE1` as a stream of zlib with the text "Hidden", flags for compression and data length.
    let packed = b"\x00\x00\x00\x07\x78\x01\x01\x07\x00\xf8\xff\x03Hidden\x07\xcd\x02\x50";
    let mut frame = b"TPE1\x00\x00\x00".to_vec();
    frame.extend([u8::try_from(packed.len()).unwrap(), 0, 0x09]);
    frame.extend(packed);
    let mut content = audio::mp3(&[("TITLE", "Dawn")], 5);
    let end = 10 + usize::from(content[8]) * 128 + usize::from(content[9]);
    content.splice(end..end, frame.iter().copied());
    let length = end - 10 + frame.len();
    (content[8], content[9]) = (u8::try_from(length / 128).unwrap(), u8::try_from(length % 128).unwrap());
    let result = read_tags(&file(&folder, "a.mp3", &content));
    assert!(matches!(result, Err(TagError::Damaged(_))), "{result:?}");
}

#[test]
fn no_file_is_read_without_end_and_large_ones_are_not_refused() {
    let folder = tempfile::tempdir().unwrap();
    let sparse = |name: &str, start: &[u8], size: u64| {
        let path = file(&folder, name, start);
        std::fs::File::options().write(true).open(&path).unwrap().set_len(size).unwrap();
        path
    };
    // Nothing but zeros, as a download that has only its place yet.
    let empty = sparse("empty.mp3", b"", 1 << 40);
    assert!(matches!(read_tags(&empty), Err(TagError::Damaged(_))));
    let long = sparse("long.flac", &audio::flac(TAGS, 9), 4 << 30);
    assert_eq!(read_tags(&long).unwrap().0, expected());

    let cover = vec![1; 20 << 20];
    let mut flac = audio::flac(TAGS, 9);
    // The last block is the one with the texts; a picture comes before it.
    let size = u32::try_from(cover.len()).unwrap().to_be_bytes();
    let picture = [&[6][..], &size[1..], &cover].concat();
    flac.splice(42..42, picture);
    // 16 MB is the most such a block can hold.
    flac.splice(43..46, [0xff, 0xff, 0xff]);
    flac.drain(46 + 0xff_ffff..46 + cover.len());
    assert_eq!(read_tags(&file(&folder, "a.flac", &flac)).unwrap().0, expected());

    let mut mp3 = audio::mp3(TAGS, 380);
    let synchsafe = |size: usize| [21, 14, 7, 0].map(|shift| u8::try_from(size >> shift & 0x7f).unwrap());
    let old = mp3[6..10].iter().fold(0, |size, byte| size << 7 | usize::from(*byte));
    let frame = [&b"APIC"[..], &synchsafe(cover.len()), &[0, 0], &cover].concat();
    mp3[6..10].copy_from_slice(&synchsafe(old + frame.len()));
    mp3.splice(10..10, frame);
    let path = file(&folder, "a.mp3", &mp3);
    assert_eq!(read_tags(&path).unwrap().0, expected());
    assert!(matches!(mm_probe::read_tags(&path, &AtomicBool::new(true)), Err(TagError::Damaged(_))));
}

/// Needs ffmpeg to make the files; without it only the formats above are tested.
#[test]
fn other_formats_are_told_apart() {
    let Some(ffmpeg) = find_program("ffmpeg", None) else { return };
    let folder = tempfile::tempdir().unwrap();
    for (name, codec, format, lossless) in [
        ("a.m4a", "aac", "AAC", false),
        ("b.m4a", "alac", "ALAC", true),
        ("c.opus", "libopus", "Opus", false),
        ("c.ogg", "libopus", "Opus", false),
        ("d.wav", "pcm_s16le", "WAV", true),
        ("e.aiff", "pcm_s16be", "AIFF", true),
        ("f.wv", "wavpack", "WavPack", true),
        ("g.aac", "aac", "AAC", false),
    ] {
        let path = folder.path().join(name);
        let run = Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=2", "-metadata", "title=Song", "-c:a", codec])
            .arg(&path)
            .status();
        // Not every ffmpeg has every encoder.
        if !run.unwrap().success() {
            continue;
        }
        let (tags, audio) = read_tags(&path).unwrap();
        // The duration of a file without a header is not known.
        let seconds = if name == "g.aac" { 0 } else { 2 };
        assert_eq!((audio.name.as_str(), audio.lossless), (format, lossless), "{name}");
        assert_eq!(audio.duration_seconds, seconds, "{name}");
        if !["e.aiff", "g.aac"].contains(&name) {
            assert_eq!(tags.title.as_deref(), Some("Song"), "{name}");
        }
    }
}

#[test]
fn pictures_are_read_from_the_tags() {
    let folder = tempfile::tempdir().unwrap();
    let content = audio::with_picture(audio::with_picture(audio::mp3(TAGS, 5), 4, b"back"), 3, b"front");
    let path = file(&folder, "a.mp3", &content);
    let read = |path: &Path| {
        let pictures = mm_probe::read_pictures(path, &AtomicBool::new(false)).unwrap();
        pictures.into_iter().map(|picture| (picture.kind, picture.bytes)).collect::<Vec<_>>()
    };
    assert_eq!(read(&path), [(PictureKind::Front, b"front".to_vec()), (PictureKind::Another, b"back".to_vec())]);

    let mut flac = audio::flac(TAGS, 9);
    let mut block = [0, 0, 0, 3, 0, 0, 0, 9].to_vec();
    block.extend(b"image/png");
    block.extend([0; 20]);
    block.extend([0, 0, 0, 5]);
    block.extend(b"front");
    let mut header = vec![6, 0, 0, u8::try_from(block.len()).unwrap()];
    header.extend(block);
    // After the magic word and the first block.
    flac.splice(42..42, header);
    assert_eq!(read(&file(&folder, "a.flac", &flac)), [(PictureKind::Front, b"front".to_vec())]);
    assert_eq!(read(&file(&folder, "b.mp3", &audio::mp3(TAGS, 5))), []);
}
