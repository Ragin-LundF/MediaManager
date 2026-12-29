//! Cut and whole files, made by hand and by ffmpeg.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

use mm_probe::{Ending, ending};

const MIB: u64 = 1024 * 1024;

/// A file that starts with these bytes and has this length. The rest takes no room on the disk.
fn judge(start: &[u8], length: u64) -> Ending {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(start).unwrap();
    file.as_file().set_len(length).unwrap();
    ending(file.path()).unwrap()
}

/// A header with an unknown element of 3 bytes, then a segment whose size has 8 bytes.
fn mkv(size: u64) -> Vec<u8> {
    let header = [0x1A, 0x45, 0xDF, 0xA3, 0x83, 0xEC, 0x81, 0x00, 0x18, 0x53, 0x80, 0x67];
    [&header[..], &(size | 1 << 56).to_be_bytes()].concat()
}

fn part(name: [u8; 4], size: u32) -> Vec<u8> {
    [&size.to_be_bytes()[..], &name].concat()
}

#[test]
fn a_matroska_file_must_be_as_long_as_its_segment_says() {
    let start = mkv(50 * MIB);
    let whole = 50 * MIB + start.len() as u64;
    assert_eq!(judge(&start, whole), Ending::Whole);
    assert_eq!(judge(&start, whole + 5), Ending::Whole, "bytes behind the film");
    assert_eq!(judge(&start, whole - 100), Ending::Whole, "a program that is some bytes off");
    assert_eq!(judge(&start, 48 * MIB), Ending::Cut);
    // What a recorder leaves behind that never finished.
    assert_eq!(judge(&mkv((1 << 56) - 1), 48 * MIB), Ending::Unknown);
    assert_eq!(judge(&start[..14], 14), Ending::Unknown);
}

#[test]
fn an_mp4_file_must_be_as_long_as_its_parts_say() {
    let start = [part(*b"ftyp", 16), vec![0; 8], part(*b"free", 8), part(*b"mdat", 50 << 20)].concat();
    let whole = 50 * MIB + 24;
    assert_eq!(judge(&start, whole), Ending::Whole);
    assert_eq!(judge(&start, 48 * MIB), Ending::Cut);

    // More than 4 GB
    let large = [part(*b"ftyp", 8), part(*b"mdat", 1), (6_u64 << 30).to_be_bytes().to_vec()].concat();
    assert_eq!(judge(&large, (6 << 30) + 8), Ending::Whole);
    assert_eq!(judge(&large, 5 << 30), Ending::Cut);

    let to_the_end = [part(*b"ftyp", 8), part(*b"mdat", 0)].concat();
    assert_eq!(judge(&to_the_end, 48 * MIB), Ending::Unknown);
    // The size of a large film did not fit: what follows is in the middle of it and says nothing.
    let odd = [part(*b"ftyp", 8), part(*b"mdat", 16), vec![0xFF; 40]].concat();
    assert_eq!(judge(&odd, 48 * MIB), Ending::Unknown);
}

#[test]
fn other_files_are_unknown() {
    for start in [&b""[..], b"RIFF\xFF\xFF\xFF\x7FAVI LIST", b"G@\x00\x10 a transport stream", b"some text"] {
        assert_eq!(judge(start, start.len() as u64), Ending::Unknown);
    }
    assert!(ending(Path::new("/nonexistent/film.mkv")).is_err());
}

#[test]
#[ignore = "needs ffmpeg"]
fn cut_files_of_ffmpeg_are_told_from_whole_ones() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    let run = |args: &str, output: &str| {
        let status = Command::new("ffmpeg").args(["-v", "error"]).args(args.split(' ')).arg(at(output)).status();
        assert!(status.unwrap().success(), "{output}");
    };
    let picture = "-f lavfi -i testsrc2=s=1280x720:r=24:d=40";
    let codecs = "-c:v mpeg4 -b:v 6M -c:a aac";
    run(&format!("{picture} -f lavfi -i sine=d=40 {codecs}"), "film.mkv");
    // The sound goes on after the picture.
    run(&format!("{picture} -f lavfi -i sine=d=80 {codecs}"), "long-sound.mkv");
    run(&format!("{picture} -f lavfi -i sine=d=80 {codecs}"), "long-sound.mp4");
    let film = at("film.mkv").display().to_string();
    for (args, name) in [
        ("-movflags +faststart", "index-first.mp4"),
        ("-f mp4", "index-last.mp4"),
        ("-f mov", "film.mov"),
        ("-f mpegts", "film.ts"),
        ("-f avi", "film.avi"),
    ] {
        run(&format!("-i {film} -c copy {args}"), name);
    }
    for (name, can_tell) in [
        ("film.mkv", true),
        ("long-sound.mkv", true),
        ("long-sound.mp4", true),
        ("index-first.mp4", true),
        ("index-last.mp4", true),
        ("film.mov", true),
        ("film.ts", false),
        ("film.avi", false),
    ] {
        let tell = |ending| if can_tell { ending } else { Ending::Unknown };
        assert_eq!(ending(&at(name)).unwrap(), tell(Ending::Whole), "{name}");
        let content = fs::read(at(name)).unwrap();
        for percent in [10, 50, 90] {
            fs::write(at("cut"), &content[..content.len() * percent / 100]).unwrap();
            assert_eq!(ending(&at("cut")).unwrap(), tell(Ending::Cut), "{name} cut at {percent} percent");
        }
    }
}
