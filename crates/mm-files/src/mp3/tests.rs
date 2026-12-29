#![allow(clippy::unwrap_used, reason = "the helpers build files for the tests")]

use std::fmt::Write as _;

use lofty::tag::Accessor;

use super::backup::{Backup, hash};
use super::patch::Patch;
use super::{Mp3Tags, Refusal, TagField, check};

/// Frames of silence in MPEG 1 layer III with 128 kbit/s and 44.1 kHz.
pub fn sound() -> Vec<u8> {
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
    frame[40..60].fill(0x55);
    frame.repeat(6)
}

pub fn frame(version: u8, id: &str, content: &[u8]) -> Vec<u8> {
    let size = u32::try_from(content.len()).unwrap();
    let size = if version == 4 { syncsafe(size) } else { size.to_be_bytes() };
    [id.as_bytes(), &size, &[0, 0], content].concat()
}

pub fn tag(version: u8, frames: &[Vec<u8>], padding: usize) -> Vec<u8> {
    let frames = [frames.concat(), vec![0; padding]].concat();
    let size = syncsafe(u32::try_from(frames.len()).unwrap());
    [b"ID3", [version, 0, 0].as_slice(), &size, &frames].concat()
}

fn syncsafe(size: u32) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| u8::try_from(size >> shift & 0x7f).unwrap())
}

fn text(version: u8, id: &str, text: &str) -> Vec<u8> {
    frame(version, id, &[&[0], text.as_bytes()].concat())
}

/// A tag with much that the app does not know or must not lose.
fn rich_tag(version: u8, padding: usize) -> Vec<u8> {
    let cover = [b"\0image/png\0\x03\0".as_slice(), &[0xff, 0xd8, 0xff, 0xe0].repeat(300)].concat();
    let frames = [
        text(version, "TIT2", "Old title"),
        frame(version, "APIC", &cover),
        text(version, "TXXX", "first\0one"),
        text(version, "TPE1", "Old artist"),
        text(version, "TXXX", "first\0two"),
        frame(version, "PRIV", b"owner\0\x00\x01\xff\xfb\x90\x00"),
        frame(version, "XYZ9", &[7; 300]),
        text(version, "TRCK", "03/12"),
        frame(version, "POPM", b"me@example.org\0\xc4\0\0\0\x07"),
    ];
    tag(version, &frames, padding)
}

fn id3v1(title: &str) -> Vec<u8> {
    let mut tag = vec![0; 128];
    tag[..3].copy_from_slice(b"TAG");
    tag[3..3 + title.len()].copy_from_slice(title.as_bytes());
    tag[33..43].copy_from_slice(b"Old artist");
    tag[97..104].copy_from_slice(b"comment");
    tag[126] = 3;
    tag[127] = 17;
    tag
}

fn ape(key: &str, value: &str) -> Vec<u8> {
    let length = |length: usize| u32::try_from(length).unwrap().to_le_bytes();
    let item = [&length(value.len()), &[0; 4], key.as_bytes(), &[0], value.as_bytes()].concat();
    let mark = |flags: u32| {
        [b"APETAGEX".as_slice(), &2000_u32.to_le_bytes(), &length(item.len() + 32), &length(1), &flags.to_le_bytes()]
            .into_iter()
            .chain([[0; 8].as_slice()])
            .collect::<Vec<_>>()
            .concat()
    };
    [mark(0xa000_0000), item.clone(), mark(0x8000_0000)].concat()
}

fn lyrics() -> Vec<u8> {
    b"LYRICSBEGININD0000210LYR00005hello000033LYRICS200".to_vec()
}

fn wanted() -> Mp3Tags {
    Mp3Tags {
        title: Some("Blood Eagle".into()),
        artist: Some("Motörhead".into()),
        album_artist: Some("Мастер".into()),
        album: Some("An album with a name of more than thirty letters".into()),
        track: Some(5),
        disc: Some(2),
        year: Some(1995),
        genre: Some("Death Metal".into()),
    }
}

fn title(title: &str) -> Mp3Tags {
    Mp3Tags { title: Some(title.into()), ..Mp3Tags::default() }
}

fn patch(file: &[u8], tags: &Mp3Tags) -> Result<Option<Patch>, Refusal> {
    super::patch::patch(file, tags).map(|(patch, _)| patch)
}

fn refusal(file: &[u8], tags: &Mp3Tags) -> Refusal {
    patch(file, tags).err().expect("it must be refused")
}

/// The frames with their bytes, read without the code under test.
fn frames_of(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let number = |bytes: &[u8], bits: u32| bytes.iter().fold(0_usize, |size, byte| size << bits | usize::from(*byte));
    let end = 10 + number(&file[6..10], 7);
    let bits = if file[3] == 4 { 7 } else { 8 };
    let (mut place, mut frames) = (10, Vec::new());
    while place + 10 <= end && file[place] != 0 {
        let next = place + 10 + number(&file[place + 4..place + 8], bits);
        frames.push((String::from_utf8(file[place..place + 4].to_vec()).unwrap(), file[place..next].to_vec()));
        place = next;
    }
    assert!(file[place..end].iter().all(|byte| *byte == 0));
    frames
}

fn assert_restores(file: &[u8], patch: &Patch) {
    let backup = Backup::new(file, hash(file), patch);
    assert_eq!(backup.restore(&patch.bytes).unwrap(), file);
}

#[test]
fn only_the_wanted_frames_change() {
    for version in [3, 4] {
        for padding in [0, 7, 2000] {
            let end = [ape("Mood", "dark"), lyrics(), id3v1("Old title")].concat();
            let file = [rich_tag(version, padding), sound(), end.clone()].concat();

            let patch = patch(&file, &wanted()).unwrap().unwrap();

            let changed = ["TIT2", "TPE1", "TPE2", "TALB", "TRCK", "TPOS", "TYER", "TDRC", "TCON"];
            let others = |file: &[u8]| {
                let frames = frames_of(file);
                frames.into_iter().filter(|(id, _)| !changed.contains(&id.as_str())).collect::<Vec<_>>()
            };
            assert_eq!(others(&patch.bytes), others(&file), "v2.{version}, padding {padding}");
            assert_eq!(others(&file).len(), 6);
            assert_eq!(patch.bytes[3], version);
            let year = if version == 3 { "TYER" } else { "TDRC" };
            let ids: Vec<_> = frames_of(&patch.bytes).into_iter().map(|(id, _)| id).collect();
            assert_eq!(
                ids,
                [
                    "TIT2", "APIC", "TXXX", "TPE1", "TXXX", "PRIV", "XYZ9", "TRCK", "POPM", "TPE2", "TALB", "TPOS",
                    year, "TCON"
                ]
            );
            let sound_and_more = file.len() - patch.old_head - 128;
            assert_eq!(patch.bytes[patch.new_head..][..sound_and_more], file[patch.old_head..][..sound_and_more]);
            assert_eq!(patch.new_head == patch.old_head, padding == 2000);
            assert_restores(&file, &patch);
        }
    }
}

#[test]
fn another_program_reads_the_new_values() {
    for file in [
        [rich_tag(3, 0), sound()].concat(),
        [rich_tag(4, 50), sound()].concat(),
        sound(),
        [sound(), id3v1("Old title")].concat(),
    ] {
        let patch = patch(&file, &wanted()).unwrap().unwrap();

        let file = check::read(&patch.bytes).unwrap();
        let tag = file.id3v2().unwrap();
        assert_eq!(tag.title().as_deref(), Some("Blood Eagle"));
        assert_eq!(tag.artist().as_deref(), Some("Motörhead"));
        assert_eq!(tag.album().as_deref(), Some("An album with a name of more than thirty letters"));
        assert_eq!((tag.track(), tag.disk()), (Some(5), Some(2)));
        assert_eq!(tag.date().map(|date| date.year), Some(1995));
        assert_eq!(tag.genre().as_deref(), Some("Death Metal"));
        let album_artist = tag.get_text(&lofty::id3::v2::FrameId::Valid("TPE2".into()));
        assert_eq!(album_artist, Some("Мастер"));
    }
}

#[test]
fn texts_are_stored_in_the_way_of_the_version() {
    let content = |version, title_: &str| {
        let file = [tag(version, &[text(version, "TIT2", "x")], 0), sound()].concat();
        let patch = patch(&file, &title(title_)).unwrap().unwrap();
        frames_of(&patch.bytes)[0].1[10..].to_vec()
    };

    assert_eq!(content(3, "ö"), [0, 0xf6]);
    assert_eq!(content(3, "М"), [1, 0xff, 0xfe, 0x1c, 0x04]);
    assert_eq!(content(4, "ö"), [3, 0xc3, 0xb6]);
}

#[test]
fn values_that_are_there_are_no_change() {
    let frames = [
        frame(3, "TIT2", b"\x01\xff\xfeA\0\0\0"),
        text(3, "TRCK", "05/12"),
        text(3, "TYER", "1995"),
        text(3, "TCON", "(9)"),
        text(3, "TPE1", "Same "),
    ];
    let file = [tag(3, &frames, 0), sound()].concat();
    let same = Mp3Tags {
        title: Some("A".into()),
        artist: Some("Same".into()),
        track: Some(5),
        year: Some(1995),
        genre: Some("Metal".into()),
        album: Some(" ".into()),
        ..Mp3Tags::default()
    };

    assert!(patch(&file, &same).unwrap().is_none());

    let patch = patch(&file, &Mp3Tags { track: Some(6), ..same }).unwrap().unwrap();
    assert_eq!(patch.changes.len(), 1);
    assert_eq!(patch.changes[0].old.as_deref(), Some("05/12"));
    assert_eq!(patch.changes[0].new, "6/12");
}

#[test]
fn the_short_tag_gets_what_fits() {
    let file = [sound(), id3v1("Old title")].concat();

    let tags = Mp3Tags { genre: Some("Viking Metal".into()), ..wanted() };
    let first = patch(&file, &tags).unwrap().unwrap();

    let short = &first.bytes[first.bytes.len() - 128..];
    assert_eq!(&short[3..14], b"Blood Eagle");
    assert_eq!(&short[33..43], b"Mot\xf6rhead\0");
    assert_eq!(&short[63..93], b"An album with a name of more t");
    assert_eq!(&short[93..97], b"1995");
    assert_eq!(&short[97..104], b"comment");
    assert_eq!(short[126], 5);
    // There is no "Viking Metal" in the list. The old one stays.
    assert_eq!(short[127], 17);
    assert_eq!(first.cut_in_id3v1, [TagField::Album, TagField::Genre]);

    let mut long_comment = id3v1("Мир");
    long_comment[97..127].fill(b'c');
    let tags = Mp3Tags { track: Some(5), title: Some("Мир".into()), ..Mp3Tags::default() };
    let second = patch(&[sound(), long_comment].concat(), &tags).unwrap().unwrap();
    let short = &second.bytes[second.bytes.len() - 128..];
    assert_eq!(&short[3..7], b"???\0");
    assert_eq!(short[97..127], [b'c'; 30]);
    assert_eq!(second.cut_in_id3v1, [TagField::Title, TagField::Track]);
}

#[test]
fn other_values_in_an_ape_tag_are_reported() {
    let file = |ape| [rich_tag(3, 0), sound(), ape].concat();

    let other = patch(&file(ape("Title", "Another")), &title("New")).unwrap().unwrap();
    let same = patch(&file(ape("Title", "New")), &title("New")).unwrap().unwrap();

    assert_eq!(other.other_in_ape, [TagField::Title]);
    assert_eq!(same.other_in_ape, []);
}

#[test]
fn a_small_ape_tag_is_not_taken_for_the_short_tag() {
    // "APETAGEX" begins 131 bytes before the end, so "TAG" does 128 bytes before it.
    let ape = ape("Mood", &"x".repeat(131 - 64 - 13));
    assert_eq!(ape.len(), 131);
    let file = [rich_tag(3, 0), sound(), ape.clone()].concat();

    let patch = patch(&file, &title("New")).unwrap().unwrap();

    assert_eq!(patch.tail, 0);
    assert!(patch.bytes.ends_with(&ape));
}

#[test]
fn unclear_files_are_refused() {
    let with = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut file = [tag(4, &[text(4, "TIT2", "Old"), text(4, "TPE1", "Me")], 20), sound()].concat();
        change(&mut file);
        refusal(&file, &title("New"))
    };
    assert_eq!(with(&|file| file[3] = 2), Refusal::Version);
    assert_eq!(with(&|file| file[4] = 1), Refusal::Version);
    assert_eq!(with(&|file| file[5] = 0x80), Refusal::Unsynchronised);
    assert_eq!(with(&|file| file[5] = 0x40), Refusal::ExtendedHeader);
    assert_eq!(with(&|file| file[5] = 0x10), Refusal::Footer);
    assert_eq!(with(&|file| file[5] = 0x20), Refusal::UnknownFlags);
    // The size of the tag, of a frame, an id and the padding.
    assert_eq!(with(&|file| file[7] = 0x7f), Refusal::BrokenFrames);
    assert_eq!(with(&|file| file[9] |= 0x80), Refusal::BrokenFrames);
    assert_eq!(with(&|file| file[17] += 1), Refusal::BrokenFrames);
    assert_eq!(with(&|file| file[13] = 0), Refusal::BrokenFrames);
    assert_eq!(with(&|file| file[50] = 1), Refusal::BrokenFrames);
    // Read-only, and an unknown encoding.
    assert_eq!(with(&|file| file[18] = 0x10), Refusal::Packed(TagField::Title));
    assert_eq!(with(&|file| file[20] = 9), Refusal::UnreadableText(TagField::Title));

    let file = |frames: &[Vec<u8>], rest: &[Vec<u8>]| [tag(3, frames, 0), rest.concat()].concat();
    let old = || text(3, "TIT2", "Old");
    let new = title("New");
    assert_eq!(refusal(&file(&[old(), old()], &[sound()]), &new), Refusal::Repeated(TagField::Title));
    assert_eq!(refusal(&file(&[old()], &[tag(3, &[old()], 0), sound()]), &new), Refusal::SeveralTags);
    assert_eq!(refusal(&file(&[old()], &[ape("Title", "x"), sound()]), &new), Refusal::SeveralTags);
    assert_eq!(refusal(&file(&[old()], &[sound(), b"3DI\x04\0\x10\0\0\0\0".to_vec()]), &new), Refusal::SeveralTags);
    let mut long = vec![0; 227];
    long[..4].copy_from_slice(b"TAG+");
    assert_eq!(refusal(&file(&[old()], &[sound(), long, id3v1("x")]), &new), Refusal::SeveralTags);
    assert_eq!(refusal(&file(&[old(), frame(3, "SEEK", &[0; 4])], &[sound()]), &new), Refusal::Positions);
    let year = Mp3Tags { year: Some(1995), ..Mp3Tags::default() };
    assert_eq!(refusal(&file(&[text(3, "TDAT", "0102")], &[sound()]), &year), Refusal::DayWithoutYear);

    for no_sound in [vec![], vec![0; 500], b"RIFF1234WAVE".to_vec(), sound()[..300].to_vec(), sound()[1..].to_vec()] {
        assert_eq!(refusal(&file(&[old()], std::slice::from_ref(&no_sound)), &new), Refusal::NoSound);
        assert_eq!(refusal(&no_sound, &new), Refusal::NoSound);
    }
}

#[test]
fn an_unclear_year_is_left_out_and_reported() {
    for (version, years) in [
        (4, vec![text(4, "TYER", "1994"), text(4, "TDRC", "1994-05-01")]),
        (4, vec![text(4, "TYER", "1994")]),
        (3, vec![text(3, "TDRC", "1994")]),
    ] {
        let file = [tag(version, &[vec![text(version, "TIT2", "Old")], years.clone()].concat(), 0), sound()].concat();

        let (patch, left_out) = super::patch::patch(&file, &wanted()).unwrap();

        assert_eq!(left_out, [TagField::Year]);
        let patch = patch.unwrap();
        assert!(patch.changes.iter().all(|change| change.field != TagField::Year));
        assert_eq!(patch.changes.len(), 7);
        let frames: Vec<_> = frames_of(&patch.bytes).into_iter().map(|(_, bytes)| bytes).collect();
        assert_eq!(frames[1..=years.len()], years);
        assert_restores(&file, &patch);

        // Reported as well when nothing else is left to do, but not when it is right already.
        let only = |year| Mp3Tags { year: Some(year), ..Mp3Tags::default() };
        assert!(
            matches!(super::patch::patch(&file, &only(1995)), Ok((None, left_out)) if left_out == [TagField::Year])
        );
        assert!(matches!(super::patch::patch(&file, &only(1994)), Ok((None, left_out)) if left_out.is_empty()));
    }
}

/// A zlib stream of zeros: one letter, then copies of 258 of it in 13 bits each.
fn zlib_zeros(copies: u32) -> Vec<u8> {
    let bits = "110".to_owned() + "00110000" + &"1100010100000".repeat(copies as usize) + "0000000";
    let bits = bits.into_bytes();
    let bytes = bits.chunks(8).map(|bits| bits.iter().rev().fold(0, |byte, bit| byte << 1 | (bit - b'0')));
    let sum = ((copies * 258 + 1) % 65_521) << 16 | 1;
    [0x78, 0x9c].into_iter().chain(bytes).chain(sum.to_be_bytes()).collect()
}

#[test]
fn compressed_frames_are_refused_and_never_inflated() {
    // 200 KB that would become 32 MB.
    let copies = 125_000;
    let packed = zlib_zeros(copies);
    for (version, flag) in [(3, 0x80), (4, 0x08)] {
        let length = copies * 258 + 1;
        let length = if version == 4 { syncsafe(length) } else { length.to_be_bytes() };
        let mut bomb = frame(version, "PRIV", &[&length, packed.as_slice()].concat());
        bomb[9] = flag;
        let file = [tag(version, &[text(version, "TIT2", "Old"), bomb], 0), sound()].concat();

        assert_eq!(refusal(&file, &title("New")), Refusal::Compressed);
        // Fails when a feature of lofty is on that inflates it.
        assert!(matches!(check::read(&file), Err(Refusal::Unreadable)), "v2.{version}");
    }
}

#[test]
fn values_that_cannot_be_stored_are_refused() {
    let file = [rich_tag(3, 0), sound()].concat();
    let year = |year| Mp3Tags { year: Some(year), ..Mp3Tags::default() };

    assert_eq!(refusal(&file, &title("a\0b")), Refusal::InvalidValue(TagField::Title));
    assert_eq!(refusal(&file, &year(95)), Refusal::InvalidValue(TagField::Year));
    let track = Mp3Tags { track: Some(0), ..Mp3Tags::default() };
    assert_eq!(refusal(&file, &track), Refusal::InvalidValue(TagField::Track));
    // Others would read "Metal".
    let genre = Mp3Tags { genre: Some("(9)".into()), ..Mp3Tags::default() };
    assert_eq!(refusal(&file, &genre), Refusal::NotConfirmed);
}

/// The generator is `SplitMix64`: a failure comes back with its number.
#[test]
fn random_files_neither_panic_nor_lose_anything() {
    let mut state = 0x4d4d_5441_4753_u64;
    let mut random = move |below: usize| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = state;
        mixed = (mixed ^ mixed >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((mixed ^ mixed >> 31) % below as u64).unwrap()
    };
    let whole: Vec<Vec<u8>> = [3, 4]
        .into_iter()
        .flat_map(|version| {
            let end = [ape("Title", "x"), lyrics(), id3v1("Old title")].concat();
            [[rich_tag(version, 100), sound(), end].concat(), [rich_tag(version, 0), sound()].concat()]
        })
        .collect();
    let mut written = 0;
    let mut report = String::new();
    for round in 0..20_000 {
        let file = if round % 10 == 0 {
            let mut file = vec![0; random(600)];
            file.fill_with(|| u8::try_from(random(256)).unwrap());
            if round % 20 == 0 { [b"ID3\x03\0\0\0\0", file.as_slice()].concat() } else { file }
        } else {
            let mut file = whole[random(whole.len())].clone();
            for _ in 0..=random(3) {
                // Most of what matters is at the start and the end.
                let place = match random(3) {
                    0 => random(60),
                    1 => random(file.len()),
                    _ => file.len() - 1 - random(300),
                };
                file[place] = u8::try_from(random(256)).unwrap();
            }
            if random(8) == 0 {
                file.truncate(random(file.len()));
            }
            file
        };
        let Ok(Some(patch)) = patch(&file, &wanted()) else { continue };
        written += 1;
        let same_sound = patch.bytes[patch.new_head..patch.bytes.len() - patch.tail]
            == file[patch.old_head..file.len() - patch.tail];
        let restored = Backup::new(&file, hash(&file), &patch).restore(&patch.bytes);
        if !same_sound || restored.ok().as_ref() != Some(&file) {
            let _ = writeln!(report, "round {round}");
        }
    }
    assert_eq!(report, "");
    assert!(written > 2000, "only {written} files were changed");
}
