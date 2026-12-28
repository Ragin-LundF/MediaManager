//! What OpenSubtitles knows a video file by.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

const BLOCK: usize = 64 * 1024;

/// The size plus the first and the last 64 KB, added up as numbers of 8 bytes. `None` for a file smaller than both. It
/// only reads.
pub fn hash_of(path: &Path) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let Some(end) = size.checked_sub(BLOCK as u64).filter(|end| *end >= BLOCK as u64) else { return Ok(None) };
    let mut blocks = vec![0; 2 * BLOCK];
    let (first, last) = blocks.split_at_mut(BLOCK);
    file.read_exact(first)?;
    file.seek(SeekFrom::Start(end))?;
    file.read_exact(last)?;
    let (numbers, _) = blocks.as_chunks::<8>();
    let sum = numbers.iter().fold(size, |sum, number| sum.wrapping_add(u64::from_le_bytes(*number)));
    Ok(Some(format!("{sum:016x}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_size_and_the_sum_of_both_ends() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.mkv");
        let mut content = vec![0; 200_000];
        content[0] = 1;
        // In the middle, so it does not count.
        content[100_000] = 9;
        content[199_992..].copy_from_slice(&u64::MAX.to_le_bytes());
        std::fs::write(&path, &content).unwrap();
        assert_eq!(hash_of(&path).unwrap(), Some(format!("{:016x}", 200_000)));

        std::fs::write(&path, &content[..100_000]).unwrap();
        assert_eq!(hash_of(&path).unwrap(), None);
        assert!(hash_of(&folder.path().join("none")).is_err());
    }
}
