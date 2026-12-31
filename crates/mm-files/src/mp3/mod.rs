//! Changes single texts in the tags of an MP3 file. Everything else is copied as it is, also what the app does not
//! know. Whatever is unclear about a file is a [`Refusal`]: this is music that nobody can make again.
//!
//! Known limits: a preview can show an old text wrongly when its values have different byte orders, and of two `ID3v1` tags
//! only the last one is updated.

mod backup;
mod check;
mod ends;
mod id3v1;
mod id3v2;
mod patch;
mod replace;
mod sound;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use crate::error::FileError;

type Hash = [u8; 32];

/// The wanted values. A field without one is left alone, and so is one with an empty text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mp3Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<u16>,
    pub genre: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagField {
    Title,
    Artist,
    AlbumArtist,
    Album,
    Track,
    Disc,
    Year,
    Genre,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagChange {
    pub field: TagField,
    /// Several values are joined with "; ". `None` when the main tag has none.
    pub old: Option<String>,
    pub new: String,
}

/// What [`LibraryRoot::write_tags`](crate::LibraryRoot::write_tags) would do to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagPreview {
    /// Empty when the file has the values already.
    pub changes: Vec<TagChange>,
    /// Changes that the old, short tag at the end (`ID3v1`) cannot hold in full. It gets what fits, or keeps its value.
    pub cut_in_id3v1: Vec<TagField>,
    /// Fields for which the APE tag has another value. It stays, and some players prefer it.
    pub other_in_ape: Vec<TagField>,
    /// Wanted, but not written, because the tag stores them in an unclear way. The other fields are written.
    pub left_out: Vec<TagField>,
    tags: Mp3Tags,
    /// Of the start and the end of the file as it was read, see `ends`.
    hash: Hash,
}

impl TagPreview {
    /// An invented one, for the demo mode. It fits no file.
    #[must_use]
    pub fn sample(changes: Vec<TagChange>) -> Self {
        Self {
            changes,
            cut_in_id3v1: Vec::new(),
            other_in_ape: Vec::new(),
            left_out: Vec::new(),
            tags: Mp3Tags::default(),
            hash: Hash::default(),
        }
    }
}

/// Why the app does not touch a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("it is a link")]
    Link,
    #[error("it has several names (hard links)")]
    SeveralNames,
    #[error("it is read-only")]
    ReadOnly,
    #[error("it is too large")]
    TooLarge,
    #[error("there is no MP3 sound right after the tag")]
    NoSound,
    #[error("its tag has an unknown or old version")]
    Version,
    #[error("its tag is unsynchronised")]
    Unsynchronised,
    #[error("its tag has an extended header")]
    ExtendedHeader,
    #[error("its tag has a footer")]
    Footer,
    #[error("its tag has unknown flags")]
    UnknownFlags,
    #[error("it has more than one tag of a kind, or one at an unusual place")]
    SeveralTags,
    #[error("the sizes in its tag do not add up")]
    BrokenFrames,
    #[error("its tag points to places in the file")]
    Positions,
    #[error("{0:?} is there more than once")]
    Repeated(TagField),
    #[error("{0:?} is compressed, encrypted or protected")]
    Packed(TagField),
    #[error("the old text of {0:?} cannot be read")]
    UnreadableText(TagField),
    #[error("a frame in its tag is compressed")]
    Compressed,
    #[error("its tag has a day without a year")]
    DayWithoutYear,
    #[error("the new value of {0:?} cannot be stored")]
    InvalidValue(TagField),
    #[error("the file has these values already")]
    NothingToChange,
    /// By the independent reader.
    #[error("the file cannot be read")]
    Unreadable,
    /// By the independent reader: it does not find what was meant to be written.
    #[error("the result could not be confirmed")]
    NotConfirmed,
}

#[derive(Debug, thiserror::Error)]
pub enum TagWriteError {
    /// The file is as it was.
    #[error("refused: {0}")]
    Refused(#[from] Refusal),
    /// The file is as it was.
    #[error(transparent)]
    File(FileError),
    /// The file is as it was.
    #[error("cancelled")]
    Cancelled,
    /// What came back from the drive is not what was written there. The file is as it was.
    #[error("the drive did not keep the copy as it was written")]
    CopyDiffers,
    /// The file is as it was.
    #[error("the saved tags are damaged")]
    InvalidBackup,
    /// The drive failed in the last step, and what is at the name of the file now is not the old file, or nothing. This is
    /// the whole new file. [`LibraryRoot::recover_tags`](crate::LibraryRoot::recover_tags) puts it in place if the name is
    /// free.
    #[error("the file could not be put in place, it is at {0}")]
    LeftBeside(PathBuf),
    /// The drive failed while the tags were overwritten. The sound is as it was, the tags are a mix of old and new.
    /// [`LibraryRoot::recover_tags`](crate::LibraryRoot::recover_tags) puts the old ones back.
    #[error("the tags were written only in part")]
    HalfWritten,
}

impl<E: Into<FileError>> From<E> for TagWriteError {
    fn from(error: E) -> Self {
        Self::File(error.into())
    }
}
