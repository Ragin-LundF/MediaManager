//! Whether a video file is as long as it says itself.
//!
//! Matroska and MP4 files begin with the size of what follows, so a cut one is told by a few bytes at its start. Tried
//! with files of `ffmpeg` 9.1 that were cut at half and at 95 percent (115 MB, 5 minutes):
//!
//! | Type | `ffprobe -read_intervals` near the end | Size in the file |
//! |---|---|---|
//! | MKV, WebM | finds it, but reads all of a cut file (114 MB) | finds it, 64 bytes |
//! | MP4, MOV with the index at the start | finds it, 0.3 MB and more | finds it, 16 bytes for each part |
//! | MP4, MOV with the index at the end | cannot be opened at all, which a normal probe says | the same |
//! | TS, M2TS, MPG, AVI | a cut file is just a shorter one | does not have it, or it is often wrong in old files |
//! | WMV | a cut file has no duration, which can have other reasons | not tried |

use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// Programs can be some bytes off. This is less than a second of most films.
const TOLERANCE: u64 = 1024 * 1024;
/// A film in pieces for streaming has thousands of parts, and each costs a trip to a network drive.
const MOST_PARTS: usize = 64;
/// Enough for the first header of a Matroska file and the start of the second.
const START: usize = 128;

const EBML: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
const SEGMENT: [u8; 4] = [0x18, 0x53, 0x80, 0x67];
/// What an MP4 or MOV file consists of. Something else at the place of a part means that a size before it was wrong.
const PARTS: [&[u8; 4]; 15] = [
    b"ftyp", b"moov", b"mdat", b"moof", b"free", b"skip", b"wide", b"udta", b"uuid", b"sidx", b"styp", b"mfra",
    b"meta", b"emsg", b"pnot",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// It is as long as it says.
    Whole,
    /// Its end is missing.
    Cut,
    /// Another type of file, or one that does not say how long it is.
    Unknown,
}

/// Reads a few bytes of the file, whatever its size. A read on a network drive that sleeps can block for long.
///
/// # Errors
/// When the file cannot be read.
pub fn ending(path: &Path) -> io::Result<Ending> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut start = Vec::with_capacity(START);
    (&mut file).take(START as u64).read_to_end(&mut start)?;
    let end = if start.starts_with(&EBML) {
        end_of_matroska(&start)
    } else if start.get(4..8).is_some_and(|name| PARTS.iter().any(|part| name == *part)) {
        end_of_mp4(&mut file, length)?
    } else {
        None
    };
    Ok(match end {
        None => Ending::Unknown,
        Some(end) if end > length.saturating_add(TOLERANCE) => Ending::Cut,
        Some(_) => Ending::Whole,
    })
}

/// `None` when the size is unknown, as in a recording that nobody finished.
fn end_of_matroska(start: &[u8]) -> Option<u64> {
    let (header, at) = number(start, EBML.len())?;
    let segment = at.checked_add(usize::try_from(header).ok()?)?;
    let size_at = segment.checked_add(SEGMENT.len())?;
    if start.get(segment..size_at)? != SEGMENT {
        return None;
    }
    let (size, content) = number(start, size_at)?;
    (content as u64).checked_add(size)
}

/// The number at a place, and where it ends. The zeros in front of its first bit tell how many bytes it has; all bits
/// set stand for an unknown number.
fn number(bytes: &[u8], at: usize) -> Option<(u64, usize)> {
    let first = *bytes.get(at)?;
    let more = first.leading_zeros() as usize;
    let end = at + 1 + more;
    let rest = bytes.get(at + 1..end).filter(|_| more < 8)?;
    let value = rest.iter().fold(u64::from(first) & (0x7F >> more), |value, byte| value << 8 | u64::from(*byte));
    let unknown = (1 << (7 * (more + 1))) - 1;
    (value != unknown).then_some((value, end))
}

/// The end of the last part, or of the first one that is not there as a whole.
fn end_of_mp4(file: &mut File, length: u64) -> io::Result<Option<u64>> {
    let mut at = 0;
    for _ in 0..MOST_PARTS {
        let mut header = [[0; 4]; 4];
        file.seek(SeekFrom::Start(at))?;
        match file.read_exact(header.as_flattened_mut()) {
            Ok(()) => {}
            // Some bytes behind the last part, or a last part of 8 bytes.
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(Some(at)),
            Err(error) => return Err(error),
        }
        let [size, kind, high, low] = header;
        if !PARTS.contains(&&kind) {
            return Ok(None);
        }
        let size = match u32::from_be_bytes(size) {
            // It goes on to the end of the file.
            0 => return Ok(None),
            1 => u64::from(u32::from_be_bytes(high)) << 32 | u64::from(u32::from_be_bytes(low)),
            size => u64::from(size),
        };
        let Some(end) = at.checked_add(size).filter(|_| size >= 8) else { return Ok(None) };
        if end >= length {
            return Ok(Some(end));
        }
        at = end;
    }
    Ok(None)
}
