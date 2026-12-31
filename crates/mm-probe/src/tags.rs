//! Tags and technical data of audio files. Never writes.

use std::cell::Cell;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, ErrorKind, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use lofty::config::{GlobalOptions, ParseOptions, apply_global_options};
use lofty::error::FileParseError;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::mp4::{Mp4Codec, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{AudioFormat, TrackTags};

/// What is read of one file at most. Its size does not matter: the parser jumps over the sound.
const BUDGET: usize = 64 * 1024 * 1024;
/// Of the tag at the start of an MP3 that is kept in memory.
const MAX_ID3: u64 = 16 * 1024 * 1024;
/// A round trip to a network drive brings this much.
const BUFFER: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum TagError {
    /// Such as WMA. The file itself may be fine.
    #[error("tags of this type of file cannot be read")]
    Unsupported,
    #[error("the file is damaged: {0}")]
    Damaged(String),
    /// Worth another try: the drive may be away.
    #[error("the file cannot be read: {0}")]
    Io(#[from] io::Error),
}

/// Blocks. Reads the parts with tags and headers, and in most formats the covers among them, but does not keep these.
/// `cancel` makes it end like the read of a damaged file.
///
/// # Errors
/// See [`TagError`].
pub fn read_tags(path: &Path, cancel: &AtomicBool) -> Result<(TrackTags, AudioFormat), TagError> {
    let (file, name, lossless) = read_guarded(path, cancel, ParseOptions::new().read_cover_art(false))?;
    Ok((tags_of(&file), format_of(&file, name, lossless)))
}

/// What a picture inside an audio file shows, the best for a cover first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PictureKind {
    Front,
    /// Many programs do not say it.
    Unknown,
    /// Such as the back or the artist.
    Another,
}

/// Its content is not checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub kind: PictureKind,
    pub bytes: Vec<u8>,
}

/// The pictures inside an audio file. Blocks; see [`read_tags`].
///
/// # Errors
/// See [`TagError`].
pub fn read_pictures(path: &Path, cancel: &AtomicBool) -> Result<Vec<Picture>, TagError> {
    let (file, ..) = read_guarded(path, cancel, ParseOptions::new().read_properties(false))?;
    let pictures = file.tags().iter().flat_map(Tag::pictures).map(|picture| Picture {
        kind: match picture.pic_type() {
            PictureType::CoverFront => PictureKind::Front,
            PictureType::Other => PictureKind::Unknown,
            _ => PictureKind::Another,
        },
        bytes: picture.data().to_vec(),
    });
    Ok(pictures.collect())
}

type Parsed = (TaggedFile, &'static str, bool);

/// With the name of its format, and whether that is lossless.
fn read_guarded(path: &Path, cancel: &AtomicBool, options: ParseOptions) -> Result<Parsed, TagError> {
    // Of this thread. Large covers are more than the parser takes by itself.
    apply_global_options(GlobalOptions::new().allocation_limit(BUDGET));
    let left = Cell::new(BUDGET);
    // A bug in the parser that one odd file brings out must not end a scan of thousands.
    catch_unwind(AssertUnwindSafe(|| read(path, &Limits { left: &left, cancel }, options)))
        .unwrap_or_else(|_| Err(TagError::Damaged("the parser gave up".to_owned())))
}

fn read(path: &Path, limits: &Limits<'_>, mut options: ParseOptions) -> Result<Parsed, TagError> {
    let probe = Probe::new(limits.open(path)?).options(options);
    // The content decides: many an `.ogg` holds Opus.
    let probe = probe.guess_file_type().map_err(|cause| error(&cause.into()))?;
    let Some(file_type) = probe.file_type().or_else(|| FileType::from_path(path)) else {
        return Err(TagError::Unsupported);
    };
    if file_type != FileType::Mp4 {
        // The parser would read each frame of a file without a header, for its duration alone.
        let probe = if file_type == FileType::Aac { probe.options(options.read_properties(false)) } else { probe };
        let file = match probe.set_file_type(file_type).read().map_err(|cause| error(&cause)) {
            Err(TagError::Damaged(cause)) if file_type == FileType::Mpeg => {
                without_end(path, limits, options).map_err(|_| TagError::Damaged(cause))?
            }
            file => file?,
        };
        let (name, lossless) = name_of(file_type);
        return Ok((file, name, lossless));
    }
    let mut reader = probe.into_inner();
    reader.rewind()?;
    let file = Mp4File::read_from(&mut reader, options).map_err(|cause| error(&cause))?;
    let (name, lossless) = match file.properties().codec() {
        Some(Mp4Codec::ALAC) => ("ALAC", true),
        Some(Mp4Codec::FLAC) => ("FLAC", true),
        Some(Mp4Codec::MP3) => ("MP3", false),
        Some(Mp4Codec::AAC) => ("AAC", false),
        _ => ("M4A", false),
    };
    Ok((TaggedFile::from(file), name, lossless))
}

/// One odd text in an old APE tag at the end makes lofty refuse the whole MP3. Its main tag at the start is fine then.
fn without_end(path: &Path, limits: &Limits<'_>, mut options: ParseOptions) -> Result<TaggedFile, FileParseError> {
    let mut file = limits.open(path)?;
    let sound = MpegFile::read_from(&mut file, ParseOptions::new().read_tags(false))?;

    let mut header = [0; 10];
    file.rewind()?;
    file.read_exact(&mut header)?;
    let length = header[6..].iter().fold(0, |length, byte| length << 7 | u64::from(byte & 0x7f));
    let mut start = Vec::new();
    file.rewind()?;
    // Some sound as well, so that the parser finds where the tag ends.
    file.take(if header.starts_with(b"ID3") { length.min(MAX_ID3) } else { 0 } + 65_536).read_to_end(&mut start)?;
    let tags = MpegFile::read_from(&mut Cursor::new(start), options.read_properties(false))?;
    Ok(TaggedFile::new(FileType::Mpeg, (*sound.properties()).into(), TaggedFile::from(tags).tags().to_vec()))
}

struct Limits<'a> {
    left: &'a Cell<usize>,
    cancel: &'a AtomicBool,
}

impl<'a> Limits<'a> {
    fn open(&self, path: &Path) -> io::Result<Input<'a>> {
        let file = File::open(path)?;
        Ok(Input(BufReader::with_capacity(BUFFER, Limited { file, left: self.left, cancel: self.cancel })))
    }
}

struct Limited<'a> {
    file: File,
    left: &'a Cell<usize>,
    cancel: &'a AtomicBool,
}

impl Read for Limited<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.left.get() == 0 || self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(ErrorKind::InvalidData, "too much to read"));
        }
        let read = self.file.read(buffer)?;
        self.left.set(self.left.get().saturating_sub(read));
        Ok(read)
    }
}

impl Seek for Limited<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// Keeps what it has read when the parser jumps by a few bytes, which it does all the time.
struct Input<'a>(BufReader<Limited<'a>>);

impl Read for Input<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl BufRead for Input<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.0.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.0.consume(amount);
    }
}

impl Seek for Input<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let here = self.0.stream_position()?;
        let by = match to {
            SeekFrom::Current(by) => Some(by),
            SeekFrom::Start(to) => i64::try_from(to).ok().zip(i64::try_from(here).ok()).map(|(to, here)| to - here),
            SeekFrom::End(_) => None,
        };
        let Some(by) = by else { return self.0.seek(to) };
        self.0.seek_relative(by)?;
        self.0.stream_position()
    }
}

fn error(error: &FileParseError) -> TagError {
    let mut cause: Option<&(dyn Error + 'static)> = Some(error);
    while let Some(current) = cause {
        if let Some(io) = current.downcast_ref::<io::Error>()
            && !matches!(io.kind(), ErrorKind::UnexpectedEof | ErrorKind::InvalidData | ErrorKind::InvalidInput)
        {
            return TagError::Io(io::Error::new(io.kind(), error.to_string()));
        }
        cause = current.source();
    }
    TagError::Damaged(error.to_string())
}

/// Name for display, and whether nothing is lost. Hybrid `WavPack` files without their second half count as lossless.
fn name_of(file_type: FileType) -> (&'static str, bool) {
    match file_type {
        FileType::Aac => ("AAC", false),
        FileType::Aiff => ("AIFF", true),
        FileType::Ape => ("APE", true),
        FileType::Dff | FileType::Dsf => ("DSD", true),
        FileType::Flac => ("FLAC", true),
        FileType::Mpeg => ("MP3", false),
        FileType::Mpc => ("Musepack", false),
        FileType::Opus => ("Opus", false),
        FileType::Vorbis => ("Vorbis", false),
        FileType::Speex => ("Speex", false),
        FileType::Wav => ("WAV", true),
        FileType::WavPack => ("WavPack", true),
        _ => ("", false),
    }
}

fn format_of(file: &TaggedFile, name: &str, lossless: bool) -> AudioFormat {
    let properties = file.properties();
    let seconds = (properties.duration().as_millis() + 500) / 1000;
    AudioFormat {
        name: name.to_owned(),
        lossless,
        duration_seconds: u32::try_from(seconds).unwrap_or(u32::MAX),
        bitrate: properties.audio_bitrate().filter(|bitrate| *bitrate > 0),
        sample_rate: properties.sample_rate().filter(|rate| *rate > 0),
        bit_depth: properties.bit_depth().filter(|depth| *depth > 0),
        channels: properties.channels().filter(|channels| *channels > 0),
    }
}

fn tags_of(file: &TaggedFile) -> TrackTags {
    // An old ID3v1 tag cuts its texts off, so the main tag of the format goes first.
    let main = file.primary_tag();
    let others = file.tags().iter().filter(|tag| main.is_none_or(|main| main.tag_type() != tag.tag_type()));
    let tags: Vec<&Tag> = main.into_iter().chain(others).collect();
    let text = |key: ItemKey| {
        let texts = tags.iter().filter_map(|tag| tag.get_string(key)).map(str::trim);
        texts.into_iter().find(|text| !text.is_empty()).map(str::to_owned)
    };
    let id = |provider: Provider, key: ItemKey| {
        // Several ids in one text belong to several artists.
        let value = text(key).filter(|value| value.len() == 36)?;
        Some(ExternalId { provider, value })
    };
    let genres = tags.iter().map(|tag| tag.get_strings(ItemKey::Genre).collect::<Vec<_>>());
    let genres = genres.into_iter().find(|genres| !genres.is_empty()).unwrap_or_default();
    let genres = genres.iter().flat_map(|genres| genres.split(';')).map(str::trim);
    TrackTags {
        title: text(ItemKey::TrackTitle),
        artist: text(ItemKey::TrackArtist),
        album: text(ItemKey::AlbumTitle),
        album_artist: text(ItemKey::AlbumArtist).or_else(|| text(ItemKey::AlbumArtists)),
        disc: text(ItemKey::DiscNumber).and_then(|text| number(&text)),
        number: text(ItemKey::TrackNumber).and_then(|text| number(&text)),
        year: tags.iter().find_map(|tag| tag.date()).map(|date| date.year).filter(|year| *year > 0),
        genres: genres.filter(|genre| !genre.is_empty()).map(str::to_owned).collect(),
        label: text(ItemKey::Label).or_else(|| text(ItemKey::Publisher)),
        ids: [
            id(Provider::MusicBrainzAlbum, ItemKey::MusicBrainzReleaseId),
            id(Provider::MusicBrainzReleaseGroup, ItemKey::MusicBrainzReleaseGroupId),
            id(Provider::MusicBrainzArtist, ItemKey::MusicBrainzReleaseArtistId),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

/// `02/21` is number 2.
fn number(text: &str) -> Option<u32> {
    let digits = text.split(|character: char| !character.is_ascii_digit()).next()?;
    digits.parse().ok().filter(|number| *number > 0)
}
