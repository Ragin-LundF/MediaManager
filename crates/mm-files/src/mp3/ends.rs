//! The start and the end of a file, which hold its tags. What lies between is sound.

use std::fs::File;
use std::io::{self, Read, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::{Hash, id3v2};
use crate::os;

/// So much of the sound is taken along on both sides: enough to know that it is some, and for the tags at the end.
const MARGIN: usize = 64 * 1024;
/// How the file begins, to know the length of its tag.
const HEADER: usize = 10;

/// The part that is left out; empty in a small file.
fn middle(start: &[u8], length: usize) -> Range<usize> {
    let from = id3v2::length(start) + MARGIN;
    let to = length.saturating_sub(MARGIN);
    if from < to { from..to } else { length..length }
}

/// Start and end in one, or `None` for a small file.
pub fn read(path: &Path, length: u64) -> io::Result<Option<Vec<u8>>> {
    let Ok(length) = usize::try_from(length) else { return Ok(None) };
    let mut file = os::open_uncached(path)?;
    let mut start = Vec::with_capacity(2 * MARGIN);
    take(&mut file, HEADER, &mut start)?;
    let middle = middle(&start, length);
    if middle.is_empty() || start.len() < HEADER {
        return Ok(None);
    }
    take(&mut file, middle.start - HEADER, &mut start)?;
    file.seek(SeekFrom::Start(middle.end as u64))?;
    take(&mut file, length - middle.end, &mut start)?;
    // A network drive can end a file early.
    Ok((start.len() == length - middle.len()).then_some(start))
}

fn take(file: &mut File, length: usize, to: &mut Vec<u8>) -> io::Result<()> {
    file.take(length as u64).read_to_end(to).map(|_| ())
}

/// The same for the whole file as [`hash_short`] for what [`read`] gave of it.
pub fn hash(file: &[u8]) -> Hash {
    let middle = middle(file, file.len());
    sum(&[&file[..middle.start], &file[middle.end..]], file.len() as u64)
}

pub fn hash_short(short: &[u8], length: u64) -> Hash {
    sum(&[short], length)
}

fn sum(parts: &[&[u8]], length: u64) -> Hash {
    let hasher = Sha256::new().chain_update(length.to_be_bytes());
    parts.iter().fold(hasher, Digest::chain_update).finalize().into()
}
