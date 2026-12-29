//! The short tag in the last 128 bytes, with places of a fixed length.

use std::ops::Range;

use lofty::id3::v1::GENRES;

use super::{Refusal, TagChange, TagField};

const SIZE: usize = 128;
const YEAR: Range<usize> = 93..97;
/// Zero when the byte after it is the number of the track and no part of the comment.
const TRACK_MARK: usize = 125;
const TRACK: usize = 126;
const GENRE: usize = 127;

/// The length of the tag at the end of `file`, zero without one.
pub fn size(file: &[u8]) -> Result<usize, Refusal> {
    let Some((before, tag)) = file.split_last_chunk::<SIZE>() else { return Ok(0) };
    // "APETAGEX" of a small APE tag can begin right here.
    let has_tag = tag.starts_with(b"TAG") && !(before.ends_with(b"APE") && tag.starts_with(b"TAGEX"));
    let size = if has_tag { SIZE } else { 0 };
    let before = &file[..file.len() - size];
    let has = |mark: &[u8], length: usize| before.len() >= length && before[before.len() - length..].starts_with(mark);
    // The rare longer ID3v1, and the end of an ID3v2 at the end of the file: both hold the same texts once more.
    if has_tag && has(b"TAG+", 227) || has(b"3DI", 10) { Err(Refusal::SeveralTags) } else { Ok(size) }
}

/// Puts the changes into `tag` and returns the fields it cannot hold in full.
pub fn update(tag: &mut [u8], changes: &[TagChange]) -> Vec<TagField> {
    let mut cut = Vec::new();
    for change in changes {
        let fits = match change.field {
            TagField::Title => put(&mut tag[3..33], &change.new),
            TagField::Artist => put(&mut tag[33..63], &change.new),
            TagField::Album => put(&mut tag[63..93], &change.new),
            TagField::Year => put(&mut tag[YEAR], &change.new),
            TagField::Track => put_track(tag, &change.new),
            TagField::Genre => put_genre(tag, &change.new),
            TagField::AlbumArtist | TagField::Disc => true,
        };
        if !fits {
            cut.push(change.field);
        }
    }
    cut
}

fn put(place: &mut [u8], text: &str) -> bool {
    let mut bytes: Vec<u8> = text.chars().map(|letter| u8::try_from(letter).unwrap_or(b'?')).collect();
    let fits = bytes.len() <= place.len() && text.chars().all(|letter| u8::try_from(letter).is_ok());
    bytes.truncate(place.len());
    let old = place.split(|byte| *byte == 0).next().unwrap_or_default();
    // Otherwise only the filling would change.
    if old.trim_ascii_end() != bytes.trim_ascii_end() {
        place.fill(0);
        place[..bytes.len()].copy_from_slice(&bytes);
    }
    fits
}

fn put_track(tag: &mut [u8], text: &str) -> bool {
    let number = text.split('/').next().and_then(|number| number.parse().ok());
    // A long comment has letters there.
    let Some(number) = number.filter(|_| tag[TRACK_MARK] == 0) else { return false };
    tag[TRACK] = number;
    true
}

fn put_genre(tag: &mut [u8], text: &str) -> bool {
    let number = GENRES.iter().position(|genre| genre.eq_ignore_ascii_case(text));
    let Some(number) = number.and_then(|number| u8::try_from(number).ok()) else { return false };
    tag[GENRE] = number;
    true
}
