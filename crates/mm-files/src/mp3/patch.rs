//! The bytes of the new file, made in memory and checked there. Nothing here touches a disk.

use super::id3v2::{self, Frame, Tag, Version};
use super::{Mp3Tags, Refusal, TagChange, TagField, check, id3v1, sound};

pub struct Patch {
    pub changes: Vec<TagChange>,
    pub cut_in_id3v1: Vec<TagField>,
    pub other_in_ape: Vec<TagField>,
    /// The new file.
    pub bytes: Vec<u8>,
    /// Lengths of the tag at the start.
    pub old_head: usize,
    pub new_head: usize,
    /// Of the tag at the end, which never changes its length.
    pub tail: usize,
}

/// The new file, or `None` when it has the values already, and the wanted fields that are left out.
pub fn patch(file: &[u8], tags: &Mp3Tags) -> Result<(Option<Patch>, Vec<TagField>), Refusal> {
    let wanted = tags.wanted()?;
    let tag = id3v2::read(file)?;
    let old_head = tag.as_ref().map_or(0, |tag| tag.size);
    let tail = id3v1::size(&file[old_head..])?;
    let sound = &file[old_head..file.len() - tail];
    if sound.starts_with(b"ID3") || sound.starts_with(b"APETAGEX") {
        return Err(Refusal::SeveralTags);
    }
    if !sound::is_mp3(sound) {
        return Err(Refusal::NoSound);
    }
    let tag = tag.unwrap_or(Tag { version: Version::V3, frames: Vec::new(), size: 0 });
    // Our bytes would stay the same, but the independent reader gives up at such a frame.
    if tag.frames.iter().any(|frame| frame.is_compressed(tag.version)) {
        return Err(Refusal::Compressed);
    }
    // Both count bytes of the file, and these move.
    if tag.frames.iter().any(|frame| frame.id() == b"SEEK" || frame.id() == b"ASPI") {
        return Err(Refusal::Positions);
    }

    let old = check::read(file);
    let genre = old.as_ref().ok().and_then(check::genre);
    let (mut changes, mut left_out) = (Vec::new(), Vec::new());
    for (field, new) in &wanted {
        match change(&tag, *field, new, genre.as_deref()) {
            // Nobody knows which one counts: `TYER` belongs to v2.3 and `TDRC` to v2.4, but some programs mix them.
            Err(Refusal::Repeated(TagField::Year)) => left_out.push(TagField::Year),
            change => changes.extend(change?),
        }
    }
    if changes.is_empty() {
        return Ok((None, left_out));
    }
    let old = old?;
    let head = new_head(&tag, &changes)?;
    let mut end = file[file.len() - tail..].to_vec();
    let cut_in_id3v1 = if tail == 0 { Vec::new() } else { id3v1::update(&mut end, &changes) };
    let patch = Patch {
        other_in_ape: check::other_in_ape(&old, &wanted),
        cut_in_id3v1,
        bytes: [head.as_slice(), sound, &end].concat(),
        old_head,
        new_head: head.len(),
        tail,
        changes,
    };
    confirm_untouched(&tag, sound, &patch)?;
    check::confirm(&old, &check::read(&patch.bytes)?, &patch.changes)?;
    Ok((Some(patch), left_out))
}

impl Mp3Tags {
    fn wanted(&self) -> Result<Vec<(TagField, String)>, Refusal> {
        let number = |number: Option<u32>| number.map(|number| number.to_string());
        let fields = [
            (TagField::Title, self.title.clone()),
            (TagField::Artist, self.artist.clone()),
            (TagField::AlbumArtist, self.album_artist.clone()),
            (TagField::Album, self.album.clone()),
            (TagField::Track, number(self.track)),
            (TagField::Disc, number(self.disc)),
            (TagField::Year, self.year.map(|year| year.to_string())),
            (TagField::Genre, self.genre.clone()),
        ];
        let mut wanted = Vec::new();
        for (field, text) in fields {
            let Some(text) = text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty()) else { continue };
            let is_valid = match field {
                TagField::Track | TagField::Disc => text != "0",
                TagField::Year => text.len() == 4,
                _ => !text.contains(char::is_control),
            };
            if !is_valid {
                return Err(Refusal::InvalidValue(field));
            }
            wanted.push((field, text));
        }
        Ok(wanted)
    }
}

fn change(tag: &Tag<'_>, field: TagField, new: &str, genre: Option<&str>) -> Result<Option<TagChange>, Refusal> {
    let is_field = |frame: &Frame<'_>| {
        frame.id() == id3v2::frame_id(tag.version, field) || field == TagField::Year && is_year(*frame)
    };
    let frames: Vec<_> = tag.frames.iter().copied().filter(is_field).collect();
    if frames.iter().any(|frame| frame.has_flags()) {
        return Err(Refusal::Packed(field));
    }
    let texts = frames.iter().map(|frame| frame.text().map(|text| text.trim().replace('\0', "; ")));
    let texts: Vec<_> = texts.collect::<Option<_>>().ok_or(Refusal::UnreadableText(field))?;
    if !texts.is_empty() && texts.iter().all(|text| has_value(text, field, new, genre)) {
        return Ok(None);
    }
    match frames[..] {
        // `TDAT` would belong to the new year at once.
        [] if field == TagField::Year && tag.version == Version::V3 && has_day(tag) => Err(Refusal::DayWithoutYear),
        [] => Ok(Some(TagChange { field, old: None, new: new.to_owned() })),
        [frame] if frame.id() == id3v2::frame_id(tag.version, field) => {
            let old = texts.into_iter().next().filter(|text| !text.is_empty());
            let total = old.as_ref().and_then(|text| text.split_once('/')).map(|(_, total)| total.trim());
            let total = total.filter(|total| matches!(field, TagField::Track | TagField::Disc) && is_number(total));
            let new = total.map_or_else(|| new.to_owned(), |total| format!("{new}/{total}"));
            Ok(Some(TagChange { field, old, new }))
        }
        _ => Err(Refusal::Repeated(field)),
    }
}

fn has_day(tag: &Tag<'_>) -> bool {
    tag.frames.iter().any(|frame| frame.id() == b"TDAT")
}

/// Of either version.
fn is_year(frame: Frame<'_>) -> bool {
    frame.id() == b"TYER" || frame.id() == b"TDRC"
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn has_value(text: &str, field: TagField, new: &str, genre: Option<&str>) -> bool {
    match field {
        // "05/12" is track 5.
        TagField::Track | TagField::Disc => {
            let number = text.split('/').next().unwrap_or_default().trim();
            is_number(number) && number.trim_start_matches('0') == new
        }
        // A date may follow.
        TagField::Year => text == new || text.strip_prefix(new).is_some_and(|rest| rest.starts_with('-')),
        // "(9)" is "Metal".
        TagField::Genre => text == new || genre == Some(new),
        _ => text == new,
    }
}

/// Changed frames keep their place, new ones follow the last.
fn new_head(tag: &Tag<'_>, changes: &[TagChange]) -> Result<Vec<u8>, Refusal> {
    let mut frames: Vec<Vec<u8>> = tag.frames.iter().map(|frame| frame.bytes().to_vec()).collect();
    for change in changes {
        let new = id3v2::text_frame(tag.version, change.field, &change.new)?;
        match tag.frames.iter().position(|frame| frame.id() == id3v2::frame_id(tag.version, change.field)) {
            Some(place) => frames[place] = new,
            None => frames.push(new),
        }
    }
    id3v2::write(tag.version, frames.iter().map(Vec::as_slice), tag.size)
}

/// Reads the result again from its bytes: the sound, and each frame that was not meant to change.
fn confirm_untouched(old: &Tag<'_>, sound: &[u8], patch: &Patch) -> Result<(), Refusal> {
    let new = id3v2::read(&patch.bytes)?.ok_or(Refusal::NotConfirmed)?;
    let is_changed = |frame: &&Frame<'_>| {
        patch.changes.iter().any(|change| frame.id() == id3v2::frame_id(old.version, change.field))
    };
    let is_same = new.version == old.version
        && new.size == patch.new_head
        && new
            .frames
            .iter()
            .filter(|frame| !is_changed(frame))
            .eq(old.frames.iter().filter(|frame| !is_changed(frame)))
        && patch.bytes.get(new.size..patch.bytes.len() - patch.tail) == Some(sound);
    if is_same { Ok(()) } else { Err(Refusal::NotConfirmed) }
}
