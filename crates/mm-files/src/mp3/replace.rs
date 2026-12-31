//! Brings changed tags into an MP3 file, in one of two ways.
//!
//! If the new tag has the length of the old one, which its padding nearly always allows, only the tags are overwritten:
//! a network drive then gets some kilobytes instead of the whole song. The sound is never written. A write that is cut
//! off leaves a mix of both tags; [`Backup::restore`] proves that it is one, and the old tags go back.
//!
//! Otherwise a copy takes the place of the file. Until the very last step, a rename, the old one is untouched. The new
//! file is another file for the system: it keeps the permissions, but not the owner, access control lists, extended
//! attributes (such as Finder tags) and the times.
//!
//! On a network drive the rename is two steps: macOS removes the old file, then renames the copy. If that is cut off, the
//! `.mm-write-*.tmp` beside the missing file is the only copy. **Nothing may ever delete such files in a music library**;
//! [`LibraryRoot::recover_tags`] finds the right one by its hash.

use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use tempfile::TempPath;

use super::backup::{Backup, hash};
use super::patch::patch;
use super::{Hash, Mp3Tags, Refusal, TagPreview, TagWriteError, ends};
use crate::error::FileError;
use crate::os;
use crate::root::{LibraryRoot, parent};
use crate::write::{TEMP_PREFIX, TEMP_SUFFIX, write_temp};

/// Up to three copies of the file are in memory while it is changed.
const MAX_BYTES: u64 = 512 * 1024 * 1024;

/// What comes next. Tests let each of them fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Backup,
    Copy,
    ReadBack,
    Compare,
    Swap,
    /// From here on the file is changed, when only its tags are written.
    Overwrite,
    Check,
}

type Before<'a> = &'a dyn Fn(Step) -> Result<(), TagWriteError>;

impl LibraryRoot {
    /// What [`Self::write_tags`] would do, found out by the same code. Reads only the start and the end of
    /// the file, if nothing about them is unclear.
    ///
    /// # Errors
    /// The file is refused or cannot be read.
    pub fn preview_tags(&self, path: &Path, tags: &Mp3Tags) -> Result<TagPreview, TagWriteError> {
        let (place, metadata) = Original::find(self, path)?;
        let short = ends::read(&place, metadata.len())?;
        // The end of an APE tag says little without its start.
        let quick = short.filter(|short| !short.windows(8).any(|text| text == b"APETAGEX"));
        let quick = quick.and_then(|short| Some((patch(&short, tags).ok()?, ends::hash_short(&short, metadata.len()))));
        let ((new, left_out), hash) = if let Some(quick) = quick {
            quick
        } else {
            let bytes = Original::read(self, path)?.bytes;
            (patch(&bytes, tags)?, ends::hash(&bytes))
        };
        let (changes, cut_in_id3v1, other_in_ape) =
            new.map_or_default(|new| (new.changes, new.cut_in_id3v1, new.other_in_ape));
        Ok(TagPreview { changes, cut_in_id3v1, other_in_ape, left_out, tags: tags.clone(), hash })
    }

    /// Writes what the preview shows, if the file is still the same. The old tags go to `backup` first, a new file
    /// outside of the library whose folder exists. It must be kept for [`Self::restore_tags`], also after
    /// [`TagWriteError::LeftBeside`]; other errors may leave it, and then it does no harm.
    ///
    /// # Errors
    /// See [`TagWriteError`]; except for one case the file is as it was.
    pub fn write_tags(
        &self,
        path: &Path,
        preview: &TagPreview,
        backup: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), TagWriteError> {
        self.write_tags_with(path, preview, backup, &|_| check(cancel))
    }

    /// Puts the old tags back, if the file is still as [`Self::write_tags`] left it. Does nothing when it is the old one
    /// already. A missing file is recovered first.
    ///
    /// # Errors
    /// See [`TagWriteError`]; except for one case the file is as it was.
    pub fn restore_tags(&self, path: &Path, backup: &Path, cancel: &AtomicBool) -> Result<(), TagWriteError> {
        self.restore_tags_with(path, backup, &|_| check(cancel))
    }

    /// Finishes a write or a restore that was cut off. After the file lost its name: puts the copy that was left beside it
    /// in place, if its content is one of the two that `backup` knows. While the tags were overwritten: puts the old ones
    /// back. Returns whether it did. Any other file that is there stays as it is. For each write that did not report its
    /// end, at the next start.
    ///
    /// # Errors
    /// The folder cannot be reached, the backup is damaged, or no such copy is there ([`FileError::NotFound`]). Nothing
    /// is changed then.
    pub fn recover_tags(&self, path: &Path, backup: &Path) -> Result<bool, TagWriteError> {
        self.recover(path, &Backup::load(backup)?)
    }

    /// The copies that a write or restore left beside the file, whose content `backup` knows. They stay where they are.
    ///
    /// # Errors
    /// The folder or the backup cannot be read.
    pub fn tag_copies(&self, path: &Path, backup: &Path) -> Result<Vec<PathBuf>, TagWriteError> {
        let backup = Backup::load(backup)?;
        let copies = hidden_copies(&self.resolve(path)?)?.into_iter();
        Ok(copies.filter(|copy| is_copy(copy, &backup).unwrap_or(false)).map(|copy| copy.path()).collect())
    }

    fn recover(&self, path: &Path, backup: &Backup) -> Result<bool, TagWriteError> {
        let place = self.resolve(path)?;
        match place.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => {
                result?;
                return self.mend(path, backup);
            }
        }
        let mut failure = FileError::NotFound;
        for entry in hidden_copies(&place)? {
            match is_copy(&entry, backup) {
                Ok(true) => {
                    os::rename_no_replace(&entry.path(), &place)?;
                    return Ok(true);
                }
                Ok(false) => {}
                // Another one may still be the right one.
                Err(error) => failure = error.into(),
            }
        }
        Err(failure.into())
    }

    /// Puts the old tags back when the file has parts of both.
    fn mend(&self, path: &Path, backup: &Backup) -> Result<bool, TagWriteError> {
        let file = match Original::read(self, path) {
            Err(TagWriteError::Refused(_)) => return Ok(false),
            file => file?,
        };
        if !backup.is_same_length() || file.hash == backup.old_hash || file.hash == backup.new_hash {
            return Ok(false);
        }
        let Ok(old) = backup.restore(&file.bytes) else { return Ok(false) };
        let (head, tail) = backup.tags_of(&old);
        put_tags(&file.place, head, tail).map_err(|error| {
            tracing::warn!(%error, "the old tags could not be put back yet");
            TagWriteError::HalfWritten
        })?;
        Ok(true)
    }

    fn write_tags_with(
        &self,
        path: &Path,
        preview: &TagPreview,
        backup: &Path,
        before: Before<'_>,
    ) -> Result<(), TagWriteError> {
        let file = Original::read(self, path)?;
        if ends::hash(&file.bytes) != preview.hash {
            return Err(FileError::Changed.into());
        }
        let new = patch(&file.bytes, &preview.tags)?.0.ok_or(Refusal::NothingToChange)?;
        // Nothing is written that nobody has seen.
        if new.changes != preview.changes {
            return Err(FileError::Changed.into());
        }
        // Else it could not be restored.
        if new.bytes.len() as u64 > MAX_BYTES {
            return Err(Refusal::TooLarge.into());
        }
        before(Step::Backup)?;
        let place = backup;
        let backup = Backup::new(&file.bytes, file.hash, &new);
        backup.save(place)?;
        // Nothing was changed, so there is nothing to bring back.
        let forget = || _ = fs::remove_file(place);
        if backup.is_same_length() {
            return self.overwrite(path, &file, &new.bytes, &backup, before).inspect_err(|error| {
                if !matches!(error, TagWriteError::HalfWritten) {
                    forget();
                }
            });
        }
        let copy = self.prepare(path, &file, &new.bytes, before).inspect_err(|_| forget())?;
        swap(copy, &file.place, &file.hash, &new.bytes)
    }

    fn restore_tags_with(&self, path: &Path, backup: &Path, before: Before<'_>) -> Result<(), TagWriteError> {
        let backup = Backup::load(backup)?;
        self.recover(path, &backup)?;
        let file = Original::read(self, path)?;
        if file.hash == backup.old_hash {
            return Ok(());
        }
        if file.hash != backup.new_hash {
            return Err(FileError::Changed.into());
        }
        let old = backup.restore(&file.bytes)?;
        if backup.is_same_length() {
            return self.overwrite(path, &file, &old, &backup, before);
        }
        swap(self.prepare(path, &file, &old, before)?, &file.place, &file.hash, &old)
    }

    /// A copy with the new content beside the file. It is removed again when the result is dropped.
    fn prepare(
        &self,
        path: &Path,
        file: &Original,
        content: &[u8],
        before: Before<'_>,
    ) -> Result<TempPath, TagWriteError> {
        before(Step::Copy)?;
        let copy = write_temp(parent(&file.place), &mut &*content, Some(&file.metadata), os::sync_fully)?;
        before(Step::ReadBack)?;
        if os::read_uncached(&copy)? != content {
            return Err(TagWriteError::CopyDiffers);
        }
        before(Step::Compare)?;
        self.check_same(path, file)?;
        before(Step::Swap)?;
        Ok(copy)
    }

    /// Fails when somebody else has changed the file. Reads it only when the drive says something new about it.
    fn check_same(&self, path: &Path, file: &Original) -> Result<(), TagWriteError> {
        // Opened anew, so that a network drive does not answer from memory.
        let now = fs::File::open(&file.place)?.metadata()?;
        if os::is_untouched(&file.metadata, &now) || Original::read(self, path)?.is_same(file) {
            Ok(())
        } else {
            Err(FileError::Changed.into())
        }
    }

    /// Writes the tags of `new`, which is as long as the file and has the same sound. After a failure the file has its
    /// tags from before again, except for [`TagWriteError::HalfWritten`].
    fn overwrite(
        &self,
        path: &Path,
        file: &Original,
        new: &[u8],
        backup: &Backup,
        before: Before<'_>,
    ) -> Result<(), TagWriteError> {
        before(Step::Compare)?;
        self.check_same(path, file)?;
        before(Step::Overwrite)?;
        let (head, tail) = backup.tags_of(new);
        let result = put_tags(&file.place, head, tail).and_then(|()| before(Step::Check));
        let Err(error) = result else { return Ok(()) };
        let (head, tail) = backup.tags_of(&file.bytes);
        match put_tags(&file.place, head, tail) {
            Ok(()) => Err(error),
            Err(second) => {
                tracing::error!(%error, %second, "a song has parts of its old and its new tags");
                Err(TagWriteError::HalfWritten)
            }
        }
    }
}

/// Overwrites the start and the end of the file, and reads both again from the drive.
fn put_tags(place: &Path, head: &[u8], tail: &[u8]) -> Result<(), TagWriteError> {
    let end = SeekFrom::End(-i64::try_from(tail.len()).unwrap_or_default());
    let mut file = fs::OpenOptions::new().write(true).open(place)?;
    file.write_all(head)?;
    file.seek(end)?;
    file.write_all(tail)?;
    os::sync_fully(&file)?;
    drop(file);

    let mut file = os::open_uncached(place)?;
    let (mut head_now, mut tail_now) = (vec![0; head.len()], vec![0; tail.len()]);
    file.read_exact(&mut head_now)?;
    file.seek(end)?;
    file.read_exact(&mut tail_now)?;
    if head_now == head && tail_now == tail { Ok(()) } else { Err(TagWriteError::CopyDiffers) }
}

fn check(cancel: &AtomicBool) -> Result<(), TagWriteError> {
    if cancel.load(Ordering::Relaxed) { Err(TagWriteError::Cancelled) } else { Ok(()) }
}

fn swap(copy: TempPath, place: &Path, old: &Hash, content: &[u8]) -> Result<(), TagWriteError> {
    let Err(failed) = copy.persist(place) else { return Ok(()) };
    match os::read_uncached(place) {
        // Only the answer of a network drive got lost.
        Ok(now) if now == content => return Ok(()),
        Ok(now) if hash(&now) == *old => return Err(failed.error.into()),
        _ => {}
    }
    // The old file is not there any more, so the copy may be all there is.
    let kept = failed.path.to_path_buf();
    let _ = failed.path.keep();
    Err(TagWriteError::LeftBeside(kept))
}

/// Of any file in the folder of `place`.
fn hidden_copies(place: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let is_hidden = |entry: &fs::DirEntry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX)
    };
    let entries = fs::read_dir(parent(place))?.collect::<io::Result<Vec<_>>>()?;
    Ok(entries.into_iter().filter(is_hidden).collect())
}

fn is_copy(entry: &fs::DirEntry, backup: &Backup) -> io::Result<bool> {
    let metadata = entry.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Ok(false);
    }
    let hash = hash(&os::read_uncached(&entry.path())?);
    Ok(hash == backup.new_hash || hash == backup.old_hash)
}

struct Original {
    place: PathBuf,
    metadata: fs::Metadata,
    bytes: Vec<u8>,
    hash: Hash,
}

impl Original {
    /// A file that may be changed.
    fn find(root: &LibraryRoot, path: &Path) -> Result<(PathBuf, fs::Metadata), TagWriteError> {
        let place = root.resolve(path)?;
        let metadata = place.symlink_metadata()?;
        let refusal = if metadata.is_symlink() {
            Some(Refusal::Link)
        } else if !metadata.is_file() {
            return Err(FileError::InvalidPath.into());
        } else if os::has_other_names(&metadata) {
            Some(Refusal::SeveralNames)
        } else if metadata.permissions().readonly() {
            Some(Refusal::ReadOnly)
        } else {
            (metadata.len() > MAX_BYTES).then_some(Refusal::TooLarge)
        };
        refusal.map_or(Ok((place, metadata)), |refusal| Err(refusal.into()))
    }

    fn read(root: &LibraryRoot, path: &Path) -> Result<Self, TagWriteError> {
        let (place, metadata) = Self::find(root, path)?;
        let bytes = os::read_uncached(&place)?;
        // A network drive can end a file early.
        if bytes.len() as u64 != metadata.len() {
            return Err(FileError::Changed.into());
        }
        let hash = hash(&bytes);
        Ok(Self { place, metadata, bytes, hash })
    }

    fn is_same(&self, other: &Self) -> bool {
        let times = (self.metadata.modified().ok(), other.metadata.modified().ok());
        self.place == other.place && self.hash == other.hash && times.0 == times.1
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, reason = "the fixture is for tests")]
mod tests {
    use std::cell::Cell;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use tempfile::TempDir;

    use super::super::tests::{frame, sound, tag};
    use super::*;

    const SONG: &str = "Album/01 Song.mp3";
    const STEPS: [Step; 5] = [Step::Backup, Step::Copy, Step::ReadBack, Step::Compare, Step::Swap];

    struct Fixture {
        temp: TempDir,
        root: LibraryRoot,
        old: Vec<u8>,
    }

    impl Fixture {
        fn new() -> Self {
            Self::with_padding(0)
        }

        /// With room in the tag, so that only the tag is written.
        fn roomy() -> Self {
            Self::with_padding(200)
        }

        fn with_padding(padding: usize) -> Self {
            let temp = tempfile::tempdir().unwrap();
            fs::create_dir_all(temp.path().join("music/Album")).unwrap();
            fs::create_dir(temp.path().join("backups")).unwrap();
            let old =
                [tag(3, &[frame(3, "TIT2", b"\0Old"), frame(3, "PRIV", b"me\0x")], padding), sound(), short_tag()]
                    .concat();
            let root = LibraryRoot::open(&temp.path().join("music")).unwrap();
            let fixture = Self { temp, root, old };
            fs::write(fixture.song(), &fixture.old).unwrap();
            fixture
        }

        fn song(&self) -> PathBuf {
            self.temp.path().join("music").join(SONG)
        }

        fn backup(&self) -> PathBuf {
            self.temp.path().join("backups/1")
        }

        fn preview(&self) -> TagPreview {
            let tags = Mp3Tags { title: Some("A much longer title".into()), ..Mp3Tags::default() };
            self.root.preview_tags(Path::new(SONG), &tags).unwrap()
        }

        fn write(&self, before: Before<'_>) -> Result<(), TagWriteError> {
            self.root.write_tags_with(Path::new(SONG), &self.preview(), &self.backup(), before)
        }

        fn restore(&self) -> Result<(), TagWriteError> {
            self.root.restore_tags(Path::new(SONG), &self.backup(), &AtomicBool::new(false))
        }

        /// Copies that were left in the folder of the song.
        fn copies(&self) -> Vec<PathBuf> {
            let entries = fs::read_dir(self.song().parent().unwrap()).unwrap();
            entries.map(|entry| entry.unwrap().path()).filter(|path| *path != self.song()).collect()
        }
    }

    const IN_PLACE: [Step; 4] = [Step::Backup, Step::Compare, Step::Overwrite, Step::Check];

    /// The one at the end of the file.
    fn short_tag() -> Vec<u8> {
        let mut tag = vec![0; 128];
        tag[..6].copy_from_slice(b"TAGOld");
        tag
    }

    fn full() -> TagWriteError {
        io::Error::from(io::ErrorKind::StorageFull).into()
    }

    #[test]
    fn tags_are_written_and_restored() {
        let fixture = Fixture::new();
        fs::set_permissions(fixture.song(), fs::Permissions::from_mode(0o640)).unwrap();
        let steps = Cell::new(0);

        fixture
            .write(&|step| {
                assert_eq!(step, STEPS[steps.replace(steps.get() + 1)]);
                assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
                Ok(())
            })
            .unwrap();

        assert_eq!(steps.get(), STEPS.len());
        let new = fs::read(fixture.song()).unwrap();
        assert_ne!(new, fixture.old);
        assert!(new.windows(sound().len()).any(|part| part == sound()));
        assert_eq!(fs::metadata(fixture.song()).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fixture.preview().changes, []);
        fixture.restore().unwrap();
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
        fixture.restore().unwrap();
        assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_tag_with_room_is_written_into_the_same_file() {
        use std::os::unix::fs::MetadataExt as _;
        let fixture = Fixture::roomy();
        let id = || fs::metadata(fixture.song()).unwrap().ino();
        let (before, steps) = (id(), Cell::new(0));

        fixture
            .write(&|step| {
                assert_eq!(step, IN_PLACE[steps.replace(steps.get() + 1)]);
                assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
                Ok(())
            })
            .unwrap();

        assert_eq!((steps.get(), id()), (IN_PLACE.len(), before));
        let new = fs::read(fixture.song()).unwrap();
        let head = fixture.old.len() - sound().len() - 128;
        assert_eq!(new.len(), fixture.old.len());
        assert_eq!(new[head..][..sound().len()], sound());
        assert!(new[new.len() - 128..].starts_with(b"TAGA much longer title"));
        assert_eq!(fixture.preview().changes, []);
        fixture.restore().unwrap();
        assert_eq!((fs::read(fixture.song()).unwrap(), id()), (fixture.old.clone(), before));
    }

    #[test]
    fn a_failure_while_the_tag_is_written_brings_the_old_one_back() {
        for failing in IN_PLACE {
            let fixture = Fixture::roomy();
            let fail = |step| if step == failing { Err(full()) } else { Ok(()) };

            assert!(matches!(fixture.write(&fail), Err(TagWriteError::File(_))), "{failing:?}");
            assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
            assert!(!fixture.backup().exists());

            fixture.write(&|_| Ok(())).unwrap();
            let new = fs::read(fixture.song()).unwrap();
            let result = fixture.root.restore_tags_with(Path::new(SONG), &fixture.backup(), &fail);
            assert_eq!(result.is_ok(), failing == Step::Backup);
            assert_eq!(fs::read(fixture.song()).unwrap(), if result.is_ok() { fixture.old.clone() } else { new });
        }
    }

    #[test]
    fn a_tag_that_was_written_in_part_becomes_the_old_one_again() {
        let fixture = Fixture::roomy();
        let recover = || fixture.root.recover_tags(Path::new(SONG), &fixture.backup());
        let lost = fixture.write(&|step| {
            if step == Step::Check {
                // Neither to be read nor to be written any more.
                fs::set_permissions(fixture.song(), fs::Permissions::from_mode(0o0)).unwrap();
                return Err(full());
            }
            Ok(())
        });
        assert!(matches!(lost, Err(TagWriteError::HalfWritten)));
        fs::set_permissions(fixture.song(), fs::Permissions::from_mode(0o644)).unwrap();
        let new = fs::read(fixture.song()).unwrap();
        assert!(!recover().unwrap(), "it was written after all");

        let size = new.len();
        for cut in [1, 15, 40, 100, size - 100] {
            for (first, second) in [(&new, &fixture.old), (&fixture.old, &new)] {
                let mixed = [&first[..cut], &second[cut..]].concat();
                let is_mixed = mixed != new && mixed != fixture.old;
                fs::write(fixture.song(), &mixed).unwrap();
                assert_eq!(recover().unwrap(), is_mixed, "{cut}");
                assert_eq!(fs::read(fixture.song()).unwrap(), if is_mixed { fixture.old.clone() } else { mixed });
            }
        }
        // Another song, or one that somebody has cut.
        let mut other = new.clone();
        other[size - 500] ^= 1;
        for other in [&other[..], &new[..size - 1]] {
            fs::write(fixture.song(), other).unwrap();
            assert!(!recover().unwrap());
            assert_eq!(fs::read(fixture.song()).unwrap(), other);
        }
    }

    #[test]
    fn a_large_file_is_previewed_from_its_ends() {
        let long = sound().repeat(100);
        let head = tag(3, &[frame(3, "TIT2", b"\0Old")], 100);
        let ape = [b"APETAGEX".as_slice(), &[0xd0, 7, 0, 0, 32, 0, 0, 0], &[0; 16]].concat();
        for end in [short_tag(), [ape, short_tag()].concat(), Vec::new()] {
            let fixture = Fixture::new();
            fs::write(fixture.song(), [head.clone(), long.clone(), end].concat()).unwrap();
            let bytes = fs::read(fixture.song()).unwrap();
            let short = ends::read(&fixture.song(), bytes.len() as u64).unwrap().unwrap();
            assert!(short.len() < bytes.len() * 3 / 4);
            assert_eq!(ends::hash_short(&short, bytes.len() as u64), ends::hash(&bytes));

            let preview = fixture.preview();

            let whole = patch(&bytes, &preview.tags).unwrap().0.unwrap();
            assert_eq!((&preview.changes, preview.hash), (&whole.changes, ends::hash(&bytes)));
            fixture.root.write_tags_with(Path::new(SONG), &preview, &fixture.backup(), &|_| Ok(())).unwrap();
            assert_eq!(fs::read(fixture.song()).unwrap(), whole.bytes);
        }
    }

    #[test]
    fn a_failure_before_any_step_leaves_the_file_alone() {
        for failing in STEPS {
            let fixture = Fixture::new();

            let result = fixture.write(&|step| if step == failing { Err(full()) } else { Ok(()) });

            assert!(matches!(result, Err(TagWriteError::File(_))), "{failing:?}");
            assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
            assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
            assert!(!fixture.backup().exists());

            fixture.write(&|_| Ok(())).unwrap();
            let new = fs::read(fixture.song()).unwrap();
            let failing_restore = |step| if step == failing { Err(full()) } else { Ok(()) };
            let result = fixture.root.restore_tags_with(Path::new(SONG), &fixture.backup(), &failing_restore);
            // Restoring needs no backup of its own.
            let expected = if failing == Step::Backup {
                result.unwrap();
                &fixture.old
            } else {
                &new
            };
            assert_eq!(&fs::read(fixture.song()).unwrap(), expected);
            assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
        }
    }

    #[test]
    fn a_cancelled_write_does_nothing() {
        let fixture = Fixture::new();
        let cancel = AtomicBool::new(true);

        let result = fixture.root.write_tags(Path::new(SONG), &fixture.preview(), &fixture.backup(), &cancel);

        assert!(matches!(result, Err(TagWriteError::Cancelled)));
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
        assert!(!fixture.backup().exists());
    }

    #[test]
    fn a_damaged_copy_is_noticed() {
        let fixture = Fixture::new();

        let result = fixture.write(&|step| {
            if step == Step::ReadBack {
                let copy = &fixture.copies()[0];
                let mut content = fs::read(copy).unwrap();
                *content.last_mut().unwrap() ^= 1;
                fs::write(copy, content).unwrap();
            }
            Ok(())
        });

        assert!(matches!(result, Err(TagWriteError::CopyDiffers)));
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
        assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_file_that_changed_meanwhile_stays() {
        let fixture = Fixture::new();
        let preview = fixture.preview();
        // Even with the old size and time.
        let time = fs::metadata(fixture.song()).unwrap().modified().unwrap();
        let mut other = fixture.old.clone();
        *other.last_mut().unwrap() ^= 1;
        let change = || {
            fs::write(fixture.song(), &other).unwrap();
            fs::File::options().write(true).open(fixture.song()).unwrap().set_modified(time).unwrap();
        };

        let during = fixture.write(&|step| {
            if step == Step::Compare {
                change();
            }
            Ok(())
        });
        let after = fixture.root.write_tags_with(Path::new(SONG), &preview, &fixture.backup(), &|_| Ok(()));

        assert!(matches!(during, Err(TagWriteError::File(FileError::Changed))));
        assert!(matches!(after, Err(TagWriteError::File(FileError::Changed))));
        assert_eq!(fs::read(fixture.song()).unwrap(), other);
        assert_eq!(fixture.copies(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_folder_that_is_gone_is_an_error() {
        for gone in STEPS {
            let fixture = Fixture::new();
            let album = fixture.song().parent().unwrap().to_owned();
            let away = fixture.temp.path().join("away");

            let result = fixture.write(&|step| {
                if step == gone {
                    fs::rename(&album, &away).unwrap();
                }
                Ok(())
            });

            assert!(result.is_err(), "{gone:?}");
            assert_eq!(fs::read(away.join("01 Song.mp3")).unwrap(), fixture.old);
        }
    }

    #[test]
    fn a_failed_swap_never_removes_the_only_copy() {
        let fixture = Fixture::new();
        let album = fixture.song().parent().unwrap().to_owned();
        let lock = |mode| fs::set_permissions(&album, fs::Permissions::from_mode(mode)).unwrap();

        let refused = fixture.write(&|step| {
            if step == Step::Swap {
                lock(0o555);
            }
            Ok(())
        });
        lock(0o755);
        assert!(matches!(refused, Err(TagWriteError::File(_))));
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
        fs::remove_file(fixture.backup()).unwrap();
        fixture.copies().iter().for_each(|copy| fs::remove_file(copy).unwrap());

        // As a drive that removes the old file first and then fails.
        let halfway = fixture.write(&|step| {
            if step == Step::Swap {
                fs::remove_file(fixture.song()).unwrap();
                lock(0o555);
            }
            Ok(())
        });
        lock(0o755);
        let Err(TagWriteError::LeftBeside(copy)) = halfway else { panic!("{halfway:?}") };
        assert_eq!(fixture.copies()[0].file_name(), copy.file_name());
        fixture.restore().unwrap();
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
    }

    /// The rename fails because the folder is locked, and `now` is at the place.
    fn failed_swap(now: &[u8]) -> (Result<(), TagWriteError>, bool) {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Album");
        fs::create_dir(&folder).unwrap();
        let place = folder.join("song.mp3");
        fs::write(&place, now).unwrap();
        let copy = write_temp(&folder, &mut &b"new"[..], None, os::sync_fully).unwrap();
        let name = copy.to_path_buf();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let result = swap(copy, &place, &hash(b"old"), b"new");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(fs::read(&place).unwrap(), now);
        if let Err(TagWriteError::LeftBeside(left)) = &result {
            assert_eq!(*left, name);
            assert_eq!(fs::read(left).unwrap(), b"new");
        }
        (result, name.exists())
    }

    #[test]
    fn after_a_failed_swap_the_place_decides() {
        // Done after all, not done, and neither: cut off, empty, or by somebody else.
        assert!(matches!(failed_swap(b"new"), (Ok(()), _)));
        assert!(matches!(failed_swap(b"old"), (Err(TagWriteError::File(_)), _)));
        for other in [b"".as_slice(), b"ol", b"other"] {
            assert!(matches!(failed_swap(other), (Err(TagWriteError::LeftBeside(_)), true)));
        }
    }

    /// As after a power cut between removing the old file and renaming the copy.
    fn cut_off() -> (Fixture, Vec<u8>) {
        let fixture = Fixture::new();
        fixture.write(&|_| Ok(())).unwrap();
        let new = fs::read(fixture.song()).unwrap();
        fs::remove_file(fixture.song()).unwrap();
        // Of another song, and nothing of ours.
        fs::write(fixture.song().with_file_name(".mm-write-aaaaaa.tmp"), "another").unwrap();
        fs::write(fixture.song().with_file_name("mine.tmp"), &new).unwrap();
        (fixture, new)
    }

    #[test]
    fn a_cut_off_swap_is_finished_from_the_copy() {
        let (fixture, new) = cut_off();
        let old = fixture.old.clone();
        for content in [&new, &old] {
            fs::write(fixture.song().with_file_name(".mm-write-b1C2d3.tmp"), content).unwrap();

            assert!(fixture.root.recover_tags(Path::new(SONG), &fixture.backup()).unwrap());

            assert_eq!(&fs::read(fixture.song()).unwrap(), content);
            assert!(!fixture.root.recover_tags(Path::new(SONG), &fixture.backup()).unwrap());
            assert_eq!(fixture.copies().len(), 2);
            fs::remove_file(fixture.song()).unwrap();
        }
        fs::write(fixture.song().with_file_name(".mm-write-b1C2d3.tmp"), &new).unwrap();
        fixture.restore().unwrap();
        assert_eq!(fs::read(fixture.song()).unwrap(), old);
    }

    #[test]
    fn only_the_right_copy_takes_the_free_name() {
        let (fixture, new) = cut_off();
        let recover = || fixture.root.recover_tags(Path::new(SONG), &fixture.backup());

        assert!(matches!(recover(), Err(TagWriteError::File(FileError::NotFound))));
        assert!(matches!(fixture.restore(), Err(TagWriteError::File(FileError::NotFound))));
        assert_eq!(fixture.copies().len(), 2);

        // A file that is there wins, whatever is in it.
        fs::write(fixture.song().with_file_name(".mm-write-b1C2d3.tmp"), &new).unwrap();
        fs::write(fixture.song(), "").unwrap();
        assert!(!recover().unwrap());
        assert!(matches!(fixture.restore(), Err(TagWriteError::File(FileError::Changed))));
        assert_eq!(fs::read(fixture.song()).unwrap(), b"");
        assert_eq!(fixture.copies().len(), 3);
    }

    #[test]
    fn a_failing_backup_stops_the_write() {
        let fixture = Fixture::new();
        fs::write(fixture.backup(), "another one").unwrap();

        let result = fixture.write(&|_| Ok(()));

        assert!(matches!(result, Err(TagWriteError::File(FileError::TargetExists))));
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
        assert_eq!(fs::read(fixture.backup()).unwrap(), b"another one");
    }

    #[test]
    fn only_the_file_the_app_wrote_is_restored() {
        let fixture = Fixture::new();
        fixture.write(&|_| Ok(())).unwrap();
        let backup = fs::read(fixture.backup()).unwrap();
        let new = fs::read(fixture.song()).unwrap();

        for place in 0..backup.len() {
            let mut damaged = backup.clone();
            damaged[place] ^= 1;
            fs::write(fixture.backup(), damaged).unwrap();
            assert!(matches!(fixture.restore(), Err(TagWriteError::InvalidBackup)), "{place}");
        }
        fs::write(fixture.backup(), backup).unwrap();
        fs::write(fixture.song(), [new.as_slice(), b"x"].concat()).unwrap();
        assert!(matches!(fixture.restore(), Err(TagWriteError::File(FileError::Changed))));
        assert_eq!(fs::read(fixture.song()).unwrap().len(), new.len() + 1);
    }

    #[test]
    fn links_and_protected_files_are_refused() {
        let fixture = Fixture::new();
        let preview = fixture.preview();
        let refusal = |name: &str| match fixture.root.write_tags_with(
            Path::new(name),
            &preview,
            &fixture.backup(),
            &|_| Ok(()),
        ) {
            Err(TagWriteError::Refused(refusal)) => refusal,
            other => panic!("{other:?}"),
        };

        symlink("01 Song.mp3", fixture.song().with_file_name("link.mp3")).unwrap();
        assert_eq!(refusal("Album/link.mp3"), Refusal::Link);
        fs::set_permissions(fixture.song(), fs::Permissions::from_mode(0o444)).unwrap();
        assert_eq!(refusal(SONG), Refusal::ReadOnly);
        fs::hard_link(fixture.song(), fixture.song().with_file_name("other.mp3")).unwrap();
        assert_eq!(refusal(SONG), Refusal::SeveralNames);
        assert_eq!(fs::read(fixture.song()).unwrap(), fixture.old);
    }
}
