//! What lofty, which shares no code with the writer, sees in a file.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use lofty::config::ParseOptions;
use lofty::file::AudioFile;
use lofty::id3::v2::{Frame, FrameId};
use lofty::mpeg::MpegFile;
use lofty::tag::Accessor;

use super::id3v2::{Version, frame_id};
use super::{Refusal, TagChange, TagField};

pub fn read(file: &[u8]) -> Result<MpegFile, Refusal> {
    let read = || MpegFile::read_from(&mut Cursor::new(file), ParseOptions::new());
    // A bug in the parser that one odd file brings out must not end the job.
    let read = catch_unwind(AssertUnwindSafe(read));
    read.ok().and_then(Result::ok).ok_or(Refusal::Unreadable)
}

pub fn genre(file: &MpegFile) -> Option<String> {
    file.id3v2()?.genre().map(Into::into)
}

/// The new values are there, and everything else is as before.
pub fn confirm(old: &MpegFile, new: &MpegFile, changes: &[TagChange]) -> Result<(), Refusal> {
    let has_new = changes.iter().all(|change| {
        new.id3v2().is_some_and(|tag| {
            let album_artist = tag.get_text(&FrameId::Valid("TPE2".into())).map(Into::into);
            value(tag, change.field, album_artist).is_some_and(|value| value == plain(change))
        })
    });
    // lofty gives frames their names in v2.4.
    let ids: Vec<_> = changes.iter().map(|change| frame_id(Version::V4, change.field).as_slice()).collect();
    let others = |file: &MpegFile| -> Vec<Frame<'static>> {
        let frames = file.id3v2().into_iter().flatten();
        frames.filter(|frame| !ids.contains(&frame.id().as_str().as_bytes())).cloned().collect()
    };
    let is_same = others(old) == others(new)
        && old.ape() == new.ape()
        && old.id3v1().is_some() == new.id3v1().is_some()
        && old.properties().duration() == new.properties().duration();
    if has_new && is_same { Ok(()) } else { Err(Refusal::NotConfirmed) }
}

/// The wanted fields for which the APE tag has another value.
pub fn other_in_ape(file: &MpegFile, wanted: &[(TagField, String)]) -> Vec<TagField> {
    let Some(tag) = file.ape() else { return Vec::new() };
    let album_artist = || tag.get("Album Artist").and_then(|item| item.value().text()).map(Into::into);
    let other = wanted.iter().filter(|(field, wanted)| {
        value(tag, *field, album_artist()).is_some_and(|value| !value.trim().eq_ignore_ascii_case(wanted))
    });
    other.map(|(field, _)| *field).collect()
}

/// `05/12` is track 5.
fn plain(change: &TagChange) -> &str {
    let is_number = matches!(change.field, TagField::Track | TagField::Disc);
    if is_number { change.new.split('/').next().unwrap_or_default() } else { &change.new }
}

fn value(tag: &impl Accessor, field: TagField, album_artist: Option<String>) -> Option<String> {
    match field {
        TagField::Title => tag.title().map(Into::into),
        TagField::Artist => tag.artist().map(Into::into),
        TagField::AlbumArtist => album_artist,
        TagField::Album => tag.album().map(Into::into),
        TagField::Track => tag.track().map(|number| number.to_string()),
        TagField::Disc => tag.disk().map(|number| number.to_string()),
        TagField::Year => tag.date().map(|date| date.year.to_string()),
        TagField::Genre => tag.genre().map(Into::into),
    }
}
