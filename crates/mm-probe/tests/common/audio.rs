//! Builds the smallest audio files that players accept. Shared with the tests of `mm-app`.

/// Names as in Vorbis comments: `TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `DISCNUMBER`, `TRACKNUMBER`, `DATE`, `GENRE`.
pub type Tags<'a> = [(&'a str, &'a str)];

/// 128 kbit/s and 44.1 kHz: 38 frames are about a second.
pub fn mp3(tags: &Tags<'_>, frames: usize) -> Vec<u8> {
    let mut content = Vec::new();
    for (name, value) in tags {
        let id = match *name {
            "TITLE" => "TIT2",
            "ARTIST" => "TPE1",
            "ALBUM" => "TALB",
            "ALBUMARTIST" => "TPE2",
            "DISCNUMBER" => "TPOS",
            "TRACKNUMBER" => "TRCK",
            "DATE" => "TDRC",
            "GENRE" => "TCON",
            other => panic!("no frame for {other}"),
        };
        content.extend(id.as_bytes());
        content.extend(synchsafe(value.len() + 1));
        content.extend([0, 0, 3]); // no flags, UTF-8
        content.extend(value.as_bytes());
    }
    let mut file = b"ID3\x04\x00\x00".to_vec();
    file.extend(synchsafe(content.len()));
    file.extend(content);
    for _ in 0..frames {
        let start = file.len();
        file.extend([0xff, 0xfb, 0x90, 0x00]);
        file.resize(start + 417, 0);
    }
    file
}

fn synchsafe(length: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| u8::try_from(length >> shift & 0x7f).unwrap())
}

/// 44.1 kHz, 16 bit, stereo; only the headers.
pub fn flac(tags: &Tags<'_>, seconds: u32) -> Vec<u8> {
    let mut info = vec![0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0];
    let samples = u64::from(seconds) * 44_100;
    info.extend((44_100_u64 << 44 | 1 << 41 | 15 << 36 | samples).to_be_bytes());
    info.extend([0; 16]);

    let mut comments = 0_u32.to_le_bytes().to_vec();
    comments.extend(u32::try_from(tags.len()).unwrap().to_le_bytes());
    for (name, value) in tags {
        let comment = format!("{name}={value}");
        comments.extend(u32::try_from(comment.len()).unwrap().to_le_bytes());
        comments.extend(comment.as_bytes());
    }

    let mut file = b"fLaC".to_vec();
    for (kind, block) in [(0_u8, info), (0x84, comments)] {
        file.push(kind);
        file.extend(&u32::try_from(block.len()).unwrap().to_be_bytes()[1..]);
        file.extend(block);
    }
    file
}

/// Puts a picture into the tag of an [`mp3`]. `kind`: 3 is the front, 4 the back, 0 anything.
#[allow(dead_code, reason = "not every test has pictures")]
pub fn with_picture(mut mp3: Vec<u8>, kind: u8, image: &[u8]) -> Vec<u8> {
    let size = mp3[6..10].iter().fold(0, |size, byte| size << 7 | usize::from(*byte));
    let mut content = b"\0image/png\0".to_vec();
    content.extend([kind, 0]);
    content.extend(image);
    let mut frame = b"APIC".to_vec();
    frame.extend(synchsafe(content.len()));
    frame.extend([0, 0]);
    frame.extend(content);
    mp3[6..10].copy_from_slice(&synchsafe(size + frame.len()));
    mp3.splice(10..10, frame);
    mp3
}
