//! What brings the old file back: its tags, and hashes of the whole file before and after.

use std::fs::{self, OpenOptions};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::patch::Patch;
use super::{Hash, TagWriteError};
use crate::error::FileError;
use crate::os;
use crate::root::{LibraryRoot, parent};
use crate::write::Existing;

const MAGIC: &[u8; 8] = b"MMTAGS1\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub old_hash: Hash,
    pub new_hash: Hash,
    /// Of the tag at the start that the app has written.
    new_head: usize,
    old_head: Vec<u8>,
    /// Both tags at the end have this length.
    old_tail: Vec<u8>,
}

pub fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

impl Backup {
    pub fn new(old: &[u8], old_hash: Hash, patch: &Patch) -> Self {
        Self {
            old_hash,
            new_hash: hash(&patch.bytes),
            new_head: patch.new_head,
            old_head: old[..patch.old_head].to_vec(),
            old_tail: old[old.len() - patch.tail..].to_vec(),
        }
    }

    /// The old file, when `new` is the one the app has written.
    pub fn restore(&self, new: &[u8]) -> Result<Vec<u8>, TagWriteError> {
        let sound = new.len().checked_sub(self.old_tail.len()).and_then(|end| new.get(self.new_head..end));
        let old = [&self.old_head, sound.ok_or(TagWriteError::InvalidBackup)?, &self.old_tail].concat();
        if hash(&old) == self.old_hash { Ok(old) } else { Err(TagWriteError::InvalidBackup) }
    }

    /// Whether the new tags lie exactly where the old ones did.
    pub fn is_same_length(&self) -> bool {
        self.new_head == self.old_head.len()
    }

    /// The tags at the start and at the end of `file`, for [`Self::is_same_length`].
    pub fn tags_of<'a>(&self, file: &'a [u8]) -> (&'a [u8], &'a [u8]) {
        (&file[..self.new_head], &file[file.len() - self.old_tail.len()..])
    }

    /// Creates the file and reads it again. A crash leaves the whole of it or none.
    pub fn save(&self, path: &Path) -> Result<(), TagWriteError> {
        let name = path.file_name().ok_or(FileError::InvalidPath)?;
        LibraryRoot::open(parent(path))?.write(name.as_ref(), &self.to_bytes(), Existing::Keep)?;
        os::sync_fully(&OpenOptions::new().write(true).open(path)?)?;
        if Self::load(path)? == *self { Ok(()) } else { Err(TagWriteError::InvalidBackup) }
    }

    pub fn load(path: &Path) -> Result<Self, TagWriteError> {
        Self::from_bytes(&fs::read(path)?).ok_or(TagWriteError::InvalidBackup)
    }

    fn to_bytes(&self) -> Vec<u8> {
        let length = |length: usize| (length as u64).to_be_bytes();
        let content = [
            MAGIC.as_slice(),
            &self.old_hash,
            &self.new_hash,
            &length(self.new_head),
            &length(self.old_head.len()),
            &self.old_head,
            &self.old_tail,
        ]
        .concat();
        let hash = hash(&content);
        [content.as_slice(), &hash].concat()
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (content, sum) = bytes.split_last_chunk()?;
        if hash(content) != *sum {
            return None;
        }
        let (old_hash, rest) = content.strip_prefix(MAGIC)?.split_first_chunk()?;
        let (new_hash, rest) = rest.split_first_chunk()?;
        let (new_head, rest) = rest.split_first_chunk()?;
        let (old_head, rest) = rest.split_first_chunk()?;
        let length = |bytes: &[u8; 8]| usize::try_from(u64::from_be_bytes(*bytes)).ok();
        let (old_head, old_tail) = rest.split_at_checked(length(old_head)?)?;
        Some(Self {
            old_hash: *old_hash,
            new_hash: *new_hash,
            new_head: length(new_head)?,
            old_head: old_head.to_vec(),
            old_tail: old_tail.to_vec(),
        })
    }
}
