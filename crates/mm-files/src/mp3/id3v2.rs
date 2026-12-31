//! The tag at the start of the file, as a list of frames whose bytes are never touched.

use super::{Refusal, TagField};

const HEADER: usize = 10;
/// 28 bits.
const MAX_SIZE: usize = 0x0fff_ffff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V3,
    V4,
}

pub struct Tag<'a> {
    pub version: Version,
    pub frames: Vec<Frame<'a>>,
    /// Of the whole tag with header and padding.
    pub size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a>(&'a [u8]);

impl<'a> Frame<'a> {
    pub fn id(self) -> &'a [u8] {
        &self.0[..4]
    }

    pub fn has_flags(self) -> bool {
        self.0[8..HEADER] != [0, 0]
    }

    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    pub fn is_compressed(self, version: Version) -> bool {
        self.0[9] & if version == Version::V3 { 0x80 } else { 0x08 } != 0
    }

    /// Several values are separated by zeros. `None` when it is not a proper text.
    pub fn text(self) -> Option<String> {
        let Some((encoding, text)) = self.0[HEADER..].split_first() else { return Some(String::new()) };
        let text = match encoding {
            0 => text.iter().copied().map(char::from).collect(),
            1 => utf16(text)?,
            2 => String::from_utf16(&units(text, u16::from_be_bytes)?).ok()?,
            3 => std::str::from_utf8(text).ok()?.to_owned(),
            _ => return None,
        };
        Some(text.trim_end_matches('\0').to_owned())
    }
}

/// With a mark for the order of the bytes, which each value may repeat.
fn utf16(text: &[u8]) -> Option<String> {
    let units = match text {
        [0xff, 0xfe, text @ ..] => units(text, u16::from_le_bytes)?,
        [0xfe, 0xff, text @ ..] => units(text, u16::from_be_bytes)?,
        _ => return text.iter().all(|byte| *byte == 0).then(String::new),
    };
    Some(String::from_utf16(&units).ok()?.replace('\u{feff}', ""))
}

fn units(text: &[u8], unit: fn([u8; 2]) -> u16) -> Option<Vec<u16>> {
    let (units, rest) = text.as_chunks();
    // Some programs end the text with a single zero.
    matches!(rest, [] | [0]).then(|| units.iter().copied().map(unit).collect())
}

/// Of the whole tag at the start of `file`, as far as its header says one.
pub fn length(file: &[u8]) -> usize {
    let Some(&[b'I', b'D', b'3', _, _, _, size @ ..]) = file.first_chunk::<HEADER>() else { return 0 };
    from_syncsafe(size).map_or(0, |size| HEADER + size)
}

/// `None` when the file does not begin with such a tag.
pub fn read(file: &[u8]) -> Result<Option<Tag<'_>>, Refusal> {
    let Some((header, rest)) = file.split_first_chunk::<HEADER>() else { return Ok(None) };
    let &[b'I', b'D', b'3', major, minor, flags, size @ ..] = header else { return Ok(None) };
    let version = match (major, minor) {
        (3, 0) => Version::V3,
        (4, 0) => Version::V4,
        _ => return Err(Refusal::Version),
    };
    match flags {
        0 => {}
        _ if flags & 0x80 != 0 => return Err(Refusal::Unsynchronised),
        _ if flags & 0x40 != 0 => return Err(Refusal::ExtendedHeader),
        _ if flags & 0x10 != 0 => return Err(Refusal::Footer),
        _ => return Err(Refusal::UnknownFlags),
    }
    let size = from_syncsafe(size).ok_or(Refusal::BrokenFrames)?;
    let mut rest = rest.get(..size).ok_or(Refusal::BrokenFrames)?;

    let mut frames = Vec::new();
    while rest.first().is_some_and(|byte| *byte != 0) {
        let (frame, after) = split_frame(rest, version).ok_or(Refusal::BrokenFrames)?;
        frames.push(frame);
        rest = after;
    }
    if rest.iter().any(|byte| *byte != 0) {
        return Err(Refusal::BrokenFrames);
    }
    Ok(Some(Tag { version, frames, size: HEADER + size }))
}

fn split_frame(bytes: &[u8], version: Version) -> Option<(Frame<'_>, &[u8])> {
    let header = bytes.first_chunk::<HEADER>()?;
    let (id, size) = (&header[..4], [header[4], header[5], header[6], header[7]]);
    if !id.iter().all(|letter| letter.is_ascii_uppercase() || letter.is_ascii_digit()) {
        return None;
    }
    let size = match version {
        Version::V3 => usize::try_from(u32::from_be_bytes(size)).ok()?,
        // shortcut: old versions of iTunes wrote plain sizes. A last frame with one that looks like seven-bit bytes and
        // ends in zeros is taken for a shorter one; it cannot be told from padding, and the backup still restores it.
        Version::V4 => from_syncsafe(size)?,
    };
    let (frame, rest) = bytes.split_at_checked(size.checked_add(HEADER)?)?;
    Some((Frame(frame), rest))
}

/// A whole tag. It is as large as the old one when the frames fit into that, and the rest is zeros.
pub fn write<'a>(
    version: Version,
    frames: impl Iterator<Item = &'a [u8]>,
    old_size: usize,
) -> Result<Vec<u8>, Refusal> {
    let mut tag = vec![b'I', b'D', b'3', if version == Version::V3 { 3 } else { 4 }, 0, 0, 0, 0, 0, 0];
    frames.for_each(|frame| tag.extend_from_slice(frame));
    if tag.len() < old_size {
        tag.resize(old_size, 0);
    }
    let size = to_syncsafe(tag.len() - HEADER).ok_or(Refusal::TooLarge)?;
    tag[6..HEADER].copy_from_slice(&size);
    Ok(tag)
}

pub fn text_frame(version: Version, field: TagField, text: &str) -> Result<Vec<u8>, Refusal> {
    let content = match version {
        Version::V4 => [&[3], text.as_bytes()].concat(),
        Version::V3 => latin1(text).unwrap_or_else(|| {
            [1, 0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()
        }),
    };
    let size = match version {
        Version::V4 => to_syncsafe(content.len()),
        Version::V3 => u32::try_from(content.len()).ok().map(u32::to_be_bytes),
    };
    let size = size.ok_or(Refusal::TooLarge)?;
    Ok([frame_id(version, field).as_slice(), &size, &[0, 0], &content].concat())
}

fn latin1(text: &str) -> Option<Vec<u8>> {
    std::iter::once(Some(0)).chain(text.chars().map(|letter| u8::try_from(letter).ok())).collect()
}

pub fn frame_id(version: Version, field: TagField) -> &'static [u8; 4] {
    match field {
        TagField::Title => b"TIT2",
        TagField::Artist => b"TPE1",
        TagField::AlbumArtist => b"TPE2",
        TagField::Album => b"TALB",
        TagField::Track => b"TRCK",
        TagField::Disc => b"TPOS",
        TagField::Year if version == Version::V3 => b"TYER",
        TagField::Year => b"TDRC",
        TagField::Genre => b"TCON",
    }
}

/// Seven bits in each byte, so that a size never looks like sound.
fn from_syncsafe(size: [u8; 4]) -> Option<usize> {
    size.iter().all(|byte| *byte < 0x80).then(|| size.iter().fold(0, |size, byte| size << 7 | usize::from(*byte)))
}

fn to_syncsafe(size: usize) -> Option<[u8; 4]> {
    (size <= MAX_SIZE).then(|| [21, 14, 7, 0].map(|shift| u8::try_from(size >> shift & 0x7f).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_end_at_28_bits() {
        assert_eq!(to_syncsafe(257), Some([0, 0, 2, 1]));
        assert_eq!(to_syncsafe(MAX_SIZE), Some([0x7f; 4]));
        assert_eq!(from_syncsafe([0x7f; 4]), Some(MAX_SIZE));
        assert_eq!(to_syncsafe(MAX_SIZE + 1), None);
        assert_eq!(from_syncsafe([0, 0, 0x80, 0]), None);
    }
}
