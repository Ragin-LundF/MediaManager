//! The public API against a stand-in program that replays recorded answers.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mm_domain::jobs::ErrorCode;
use mm_domain::streams::{HdrFormat, MediaInfo};
use mm_probe::{Ffprobe, ProbeError};
use tempfile::TempDir;

const RECORDED_MKV: &str = include_str!("fixtures/recorded_a.json");
const RECORDED_HDR10: &str = include_str!("fixtures/recorded_b.json");
const UHD_DISC: &str = include_str!("fixtures/handwritten_uhd.json");

/// A temp folder with a program running `script` in it.
fn fake(script: &str) -> (TempDir, Ffprobe) {
    let dir = TempDir::new().unwrap();
    let program = dir.path().join("ffprobe");
    fs::write(&program, format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n{script}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let ffprobe = Ffprobe::locate(Some(&program)).unwrap();
    (dir, ffprobe)
}

/// Answers the stream query with `streams.json` and the frame query with `frames.json`; logs the arguments.
fn replaying(streams: &str, frames: &str) -> (TempDir, Ffprobe) {
    let (dir, ffprobe) =
        fake("echo \"$@\" >> args\ncase \"$*\" in *-show_frames*) cat frames.json;; *) cat streams.json;; esac");
    fs::write(dir.path().join("streams.json"), streams).unwrap();
    fs::write(dir.path().join("frames.json"), frames).unwrap();
    (dir, ffprobe)
}

fn file(dir: &Path, name: &str, bytes: usize) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, vec![0; bytes]).unwrap();
    path
}

fn probe(ffprobe: &Ffprobe, path: &Path) -> Result<MediaInfo, ProbeError> {
    ffprobe.probe(path, &AtomicBool::new(false))
}

#[test]
fn a_recorded_answer_is_mapped() {
    let (dir, ffprobe) = replaying(RECORDED_MKV, "{}");
    let info = probe(&ffprobe, &file(dir.path(), "-a.MKV", 1)).unwrap();

    assert_eq!((info.container.as_str(), info.duration_secs), ("mkv", Some(1)));
    let video = info.video.unwrap();
    assert_eq!((video.codec.as_str(), video.width, video.height, video.bit_depth), ("h264", 320, 180, Some(8)));
    assert!((video.frame_rate.unwrap() - 23.976).abs() < 0.001);
    assert_eq!(video.hdr, [] as [HdrFormat; 0]);
    let [german, commentary] = info.audio.as_slice() else { panic!("two audio streams") };
    assert_eq!((german.codec.as_str(), german.channels, german.bitrate), ("ac3", 6, Some(448_000)));
    assert_eq!((german.language.as_deref(), german.default), (Some("de"), true));
    assert_eq!((commentary.title.as_deref(), commentary.profile.as_deref()), (Some("Commentary"), Some("LC")));
    let [forced, sdh] = info.subtitles.as_slice() else { panic!("two subtitles") };
    assert_eq!((forced.forced, forced.language.as_deref()), (true, Some("de")));
    assert_eq!((sdh.forced, sdh.title.as_deref()), (false, Some("SDH")));

    // The name starts with "-" and must reach the program as a file, not as an option.
    let args = fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(args.contains("-protocol_whitelist file"), "{args}");
    assert!(args.trim_end().ends_with(&format!("-i file:{}/-a.MKV", dir.path().display())), "{args}");
}

#[test]
fn hdr10_plus_is_found_in_the_first_frame() {
    let frames = r#"{"frames":[{"side_data_list":[{"side_data_type":"HDR Dynamic Metadata SMPTE2094-40 (HDR10+)"}]}]}"#;
    let (dir, ffprobe) = replaying(RECORDED_HDR10, frames);
    let video = probe(&ffprobe, &file(dir.path(), "b.mp4", 1)).unwrap().video.unwrap();

    assert_eq!(video.hdr, [HdrFormat::Hdr10, HdrFormat::Hdr10Plus]);
    assert_eq!((video.bit_depth, video.bitrate), (Some(10), Some(29_872)));
}

#[test]
fn dolby_vision_and_object_audio_are_kept_and_cover_art_is_not_the_video() {
    let (dir, ffprobe) = replaying(UHD_DISC, "{}");
    let info = probe(&ffprobe, &file(dir.path(), "uhd.mkv", 1)).unwrap();

    let video = info.video.unwrap();
    assert_eq!((video.codec.as_str(), video.height), ("hevc", 2160));
    assert_eq!(video.hdr, [HdrFormat::Hdr10, HdrFormat::DolbyVision]);
    assert_eq!(video.bitrate, Some(60_000_000));
    let audio: Vec<_> = info.audio.iter().map(|audio| (audio.codec.as_str(), audio.profile.as_deref())).collect();
    assert_eq!(
        audio,
        [
            ("truehd", Some("Dolby TrueHD + Dolby Atmos")),
            ("dts", Some("DTS-HD MA + DTS:X")),
            ("eac3", Some("Dolby Digital Plus + Dolby Atmos")),
        ]
    );
}

#[test]
fn odd_and_missing_values_cost_only_themselves() {
    let odd = r#"{"streams":[
        {"codec_type":"video","width":"1920","height":null,"avg_frame_rate":"0/0","bit_rate":"N/A","side_data_list":7},
        {"codec_type":"audio","channels":"many","tags":{"LANGUAGE":"und"},"disposition":[]},
        {"codec_type":"data"}
    ],"format":{"duration":"N/A"}}"#;
    let (dir, ffprobe) = replaying(odd, "{}");
    let info = probe(&ffprobe, &file(dir.path(), "odd.avi", 1)).unwrap();

    assert_eq!(info.duration_secs, None);
    let video = info.video.unwrap();
    assert_eq!((video.width, video.height, video.frame_rate, video.bitrate), (1920, 0, None, None));
    assert_eq!((info.audio[0].channels, info.audio[0].language.clone()), (0, None));
}

#[test]
fn a_disc_folder_is_probed_through_its_main_title_without_duration() {
    let (dir, ffprobe) = replaying(RECORDED_MKV, "{}");
    let root = dir.path();
    file(root, "dvd/VIDEO_TS/VTS_01_1.VOB", 30);
    file(root, "dvd/VIDEO_TS/VTS_02_0.VOB", 99);
    file(root, "dvd/VIDEO_TS/VTS_02_1.VOB", 20);
    file(root, "dvd/VIDEO_TS/VTS_02_2.VOB", 20);
    file(root, "bd/BDMV/STREAM/00001.m2ts", 10);
    file(root, "bd/BDMV/STREAM/00002.m2ts", 50);

    for (folder, title) in [("dvd/VIDEO_TS", "VTS_02_1.VOB"), ("bd/BDMV", "00002.m2ts")] {
        assert_eq!(probe(&ffprobe, &root.join(folder)).unwrap().duration_secs, None);
        let args = fs::read_to_string(root.join("args")).unwrap();
        assert!(args.lines().last().unwrap().ends_with(title), "{args}");
    }
    fs::create_dir_all(root.join("empty/BDMV")).unwrap();
    assert!(matches!(probe(&ffprobe, &root.join("empty/BDMV")), Err(ProbeError::NoDiscTitle)));
}

#[test]
fn failures_are_typed() {
    let missing = Ffprobe::locate(Some(Path::new("/nonexistent/ffprobe"))).unwrap_err();
    assert_eq!((missing.to_string().as_str(), missing.code()), ("ffprobe not found", ErrorCode::ToolMissing));

    for (script, expected) in [("exit 1", "cannot read"), ("echo nonsense", "not readable"), ("exec yes", "too large")]
    {
        let (dir, ffprobe) = fake(script);
        let error = probe(&ffprobe, &file(dir.path(), "x.mkv", 1)).unwrap_err();
        assert!(error.to_string().contains(expected), "{script}: {error}");
    }
}

#[test]
fn a_hanging_program_is_killed_on_timeout_and_on_cancel() {
    let (dir, ffprobe) = fake("exec sleep 60");
    let video = file(dir.path(), "x.mkv", 1);
    let started = Instant::now();

    let slow = ffprobe.clone().with_timeout(Duration::from_millis(100));
    assert!(matches!(probe(&slow, &video), Err(ProbeError::Timeout)));

    let cancel = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        assert!(matches!(ffprobe.probe(&video, &cancel), Err(ProbeError::Cancelled)));
    });
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
#[ignore = "needs ffprobe and ffmpeg"]
fn the_real_ffprobe_reads_a_generated_file() {
    let dir = TempDir::new().unwrap();
    let video = dir.path().join("-real: file.mkv");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=320x180:d=1"])
        .arg(&video)
        .status()
        .unwrap();
    assert!(made.success());

    let info = probe(&Ffprobe::locate(None).unwrap(), &video).unwrap();
    assert_eq!(info.video.unwrap().width, 320);
}
