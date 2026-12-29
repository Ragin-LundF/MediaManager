//! Videos that may be damaged, from the scan to the lists.
#![cfg(unix)]
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt as _;

use common::{Fixture, fixture, wait};
use mm_app::AppEvent;
use mm_domain::files::FileProblem;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::rows::AttentionFlag;

const INVALID: &str = r#"{"error":{"code":-1094995529,"string":"Invalid data found when processing input"}}"#;
const BROKEN_DRIVE: &str = r#"{"error":{"code":-5,"string":"Input/output error"}}"#;
const SOUND: &str = r#"{"streams":[{"codec_type":"audio","codec_name":"aac"}],"format":{"duration":"6000"}}"#;
const MIB: u64 = 1024 * 1024;

fn film(seconds: u32) -> String {
    format!(
        r#"{{"streams":[{{"codec_type":"video","codec_name":"hevc","width":1920,"height":1080}}],
            "format":{{"duration":"{seconds}"}}}}"#
    )
}

/// A program that answers by the name of the file: the text, and whether it failed. Every call is noted in `calls`.
fn use_ffprobe(fixture: &Fixture, answers: &[(&str, &str, bool)]) {
    let cases = answers.iter();
    let cases = cases.map(|(name, answer, fails)| format!("*{name}*) echo '{answer}'; exit {};;", u8::from(*fails)));
    let cases = cases.collect::<Vec<_>>().join("\n");
    let calls = fixture.path("calls").display().to_string();
    fixture.write("ffprobe", &format!("#!/bin/sh\necho x >> '{calls}'\ncase \"$*\" in\n{cases}\nesac\nexit 1\n"));
    fs::set_permissions(fixture.path("ffprobe"), fs::Permissions::from_mode(0o755)).unwrap();
    fixture.change_all_settings(|settings| settings.scan.ffprobe_path = Some(fixture.path("ffprobe")));
}

/// The videos with a problem, by file name.
fn problems(fixture: &Fixture, library: LibraryId) -> BTreeMap<String, FileProblem> {
    let mut found = BTreeMap::new();
    for row in fixture.movies(library) {
        let of_movie = wait(fixture.app.video_problems(ItemRef::Movie(row.id))).unwrap();
        assert_eq!(row.attention.contains(&AttentionFlag::DamagedVideo), !of_movie.is_empty(), "{}", row.title);
        let movie = wait(fixture.app.movie(row.id)).unwrap().unwrap();
        for file in movie.files.iter().filter(|file| of_movie.contains_key(&file.id)) {
            let name = file.path.file_name().unwrap().to_str().unwrap().to_owned();
            found.insert(name, of_movie[&file.id]);
        }
    }
    found
}

fn expected(files: &[(&str, FileProblem)]) -> BTreeMap<String, FileProblem> {
    files.iter().map(|(name, problem)| ((*name).to_owned(), *problem)).collect()
}

fn nfo(title: &str) -> String {
    format!("<movie><title>{title}</title><runtime>100</runtime></movie>")
}

#[test]
fn the_probe_finds_damaged_videos_and_blames_no_file_for_its_drive() {
    let fixture = fixture();
    use_ffprobe(
        &fixture,
        &[
            ("empty", INVALID, true),
            ("text", INVALID, true),
            ("sound", SOUND, false),
            ("half", &film(1800), false),
            ("whole", &film(6000), false),
            ("drive", BROKEN_DRIVE, true),
            ("image", INVALID, true),
            ("silent", "", true),
        ],
    );
    let names = ["empty.mkv", "text.mkv", "sound.mkv", "half.mkv", "whole.mkv", "drive.mkv", "image.iso", "silent.mkv"];
    for name in names {
        let title = name.split('.').next().unwrap();
        fixture.write(&format!("Movies/{title} (2001)/{name}"), if title == "empty" { "" } else { title });
        fixture.write(&format!("Movies/{title} (2001)/{title}.nfo"), &nfo(title));
    }
    // One disc of two: half of the film is right for it.
    fixture.write("Movies/Long (2002)/Long (2002) CD1 half.mkv", "disc 1");
    fixture.write("Movies/Long (2002)/Long (2002) CD1.nfo", &nfo("Long"));
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);

    let mut all = expected(&[
        ("empty.mkv", FileProblem::Empty),
        ("text.mkv", FileProblem::Unreadable),
        ("sound.mkv", FileProblem::NoVideo),
        ("half.mkv", FileProblem::Short),
    ]);
    assert_eq!(problems(&fixture, library), all);

    // Another scan finds no change, and a new file at its place is a new chance.
    fixture.scan(library);
    assert_eq!(problems(&fixture, library), all);
    use_ffprobe(&fixture, &[("text", &film(6000), false)]);
    fixture.write("Movies/text (2001)/text.mkv", "now a real film");
    fixture.scan(library);
    all.remove("text.mkv");
    assert_eq!(problems(&fixture, library), all);

    // The runtime of a film that is matched later counts without another look at the file.
    let calls = fixture.read("calls");
    let mut whole = fixture.movie(library, "whole");
    whole.metadata.runtime_minutes = Some(200);
    fixture.store().save_movies(&[whole]).unwrap();
    all.insert("whole.mkv".to_owned(), FileProblem::Short);
    assert_eq!(problems(&fixture, library), all);
    assert_eq!(fixture.read("calls"), calls);
}

#[test]
fn a_hidden_movie_needs_no_attention() {
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/heat.mkv", "");
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let row = fixture.movies(library).remove(0);
    assert!(row.attention.contains(&AttentionFlag::DamagedVideo));
    wait(fixture.app.set_hidden(vec![ItemRef::Movie(row.id)], true)).unwrap();
    assert_eq!(fixture.movies(library)[0].attention, []);
}

/// A Matroska file that says it has 50 MB. It takes no room on the disk.
fn write_mkv(fixture: &Fixture, path: &str, length: u64) {
    let header = [0x1A, 0x45, 0xDF, 0xA3, 0x83, 0xEC, 0x81, 0x00, 0x18, 0x53, 0x80, 0x67];
    fixture.write_bytes(path, &[&header[..], &((50 * MIB) | (1 << 56)).to_be_bytes()].concat());
    File::options().write(true).open(fixture.path(path)).unwrap().set_len(length).unwrap();
}

const WHOLE: u64 = 50 * MIB + 20;

#[test]
fn the_check_finds_cut_videos_and_says_what_it_cannot_check() {
    let fixture = fixture();
    write_mkv(&fixture, "Movies/Whole (2001)/whole.mkv", WHOLE);
    write_mkv(&fixture, "Movies/Cut (2001)/cut.mkv", 40 * MIB);
    write_mkv(&fixture, "Movies/Other (2001)/other.mkv", 40 * MIB);
    write_mkv(&fixture, "Movies/Growing (2001)/growing.mkv", 40 * MIB);
    write_mkv(&fixture, "Movies/Gone (2001)/gone.mkv", WHOLE);
    for name in ["a.ts", "b.ts", "c.AVI", "Disc/VIDEO_TS/VTS_01_1.VOB"] {
        fixture.write(&format!("Movies/{name} (2001)/{name}"), name);
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    write_mkv(&fixture, "Movies/Growing (2001)/growing.mkv", 41 * MIB);
    fs::remove_file(fixture.path("Movies/Gone (2001)/gone.mkv")).unwrap();

    // Only what was asked for.
    let cut = ItemRef::Movie(fixture.movie(library, "Cut").id);
    let errors = fixture.finish(fixture.app.start_video_check(library, Some(vec![cut])));
    assert_eq!(errors, [("cut.mkv".to_owned(), ErrorCode::EndsEarly)]);
    assert_eq!(problems(&fixture, library), expected(&[("cut.mkv", FileProblem::EndsEarly)]));

    let mut errors = fixture.finish(fixture.app.start_video_check(library, None));
    errors.sort_by(|a, b| a.0.cmp(&b.0));
    let error = |name: &str, code| (name.to_owned(), code);
    assert_eq!(
        errors,
        [
            error("AVI (1)", ErrorCode::CannotCheck),
            error("TS (2)", ErrorCode::CannotCheck),
            error("VIDEO_TS (1)", ErrorCode::CannotCheck),
            error("cut.mkv", ErrorCode::EndsEarly),
            error("gone.mkv", ErrorCode::NotFound),
            error("growing.mkv", ErrorCode::Changed),
            error("other.mkv", ErrorCode::EndsEarly),
        ]
    );
    let found = expected(&[("cut.mkv", FileProblem::EndsEarly), ("other.mkv", FileProblem::EndsEarly)]);
    assert_eq!(problems(&fixture, library), found);

    // The whole file at last.
    write_mkv(&fixture, "Movies/Cut (2001)/cut.mkv", WHOLE);
    fixture.scan(library);
    assert_eq!(problems(&fixture, library), expected(&[("other.mkv", FileProblem::EndsEarly)]));
}

#[test]
fn a_drive_that_goes_away_ends_the_check_and_blames_no_video() {
    let fixture = fixture();
    for number in 0..5 {
        write_mkv(&fixture, &format!("Movies/Film {number} (2001)/{number}.mkv"), 40 * MIB);
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    fs::rename(fixture.path("Movies"), fixture.path("Away")).unwrap();
    let job = fixture.app.start_video_check(library, None);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    let folder = fixture.path("Movies").display().to_string();
    assert_eq!(fixture.finish(job), [(folder, ErrorCode::NotFound)]);
    assert_eq!(problems(&fixture, library), BTreeMap::new());

    // A scan that finds it offline takes it out of the next check.
    fixture.scan(library);
    let job = fixture.app.start_video_check(library, None);
    assert_eq!((fixture.end_of(job), fixture.finish(job)), (JobState::Done, Vec::new()));
}

#[test]
fn a_cut_episode_marks_its_show() {
    let fixture = fixture();
    write_mkv(&fixture, "Series/Dark/Season 01/Dark S01E01.mkv", WHOLE);
    write_mkv(&fixture, "Series/Dark/Season 01/Dark S01E02.mkv", 40 * MIB);
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let show = || wait(fixture.app.shows(Some(library))).unwrap().remove(0);
    assert!(!show().attention.contains(&AttentionFlag::DamagedVideo));
    let item = ItemRef::Show(show().id);
    assert_eq!(fixture.finish(fixture.app.start_video_check(library, Some(vec![item]))).len(), 1);
    assert!(show().attention.contains(&AttentionFlag::DamagedVideo));
    let episodes = wait(fixture.app.episodes(show().id)).unwrap();
    let damaged = episodes.iter().map(|row| row.attention.contains(&AttentionFlag::DamagedVideo));
    assert_eq!(damaged.collect::<Vec<_>>(), [false, true]);
    let of_episode = wait(fixture.app.video_problems(ItemRef::Episode(episodes[1].id))).unwrap();
    assert_eq!(of_episode.into_iter().collect::<Vec<_>>(), [(episodes[1].video.unwrap(), FileProblem::EndsEarly)]);
    assert!(fixture.app.jobs().iter().any(|job| job.progress.kind == JobKind::Check));
}

#[test]
fn what_the_check_found_outlives_the_probe_and_a_second_check_is_quiet() {
    let fixture = fixture();
    write_mkv(&fixture, "Movies/Cut (2001)/cut.mkv", 40 * MIB);
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    fixture.finish(fixture.app.start_video_check(library, None));
    let found = expected(&[("cut.mkv", FileProblem::EndsEarly)]);
    assert_eq!(problems(&fixture, library), found);

    // It reads the start of the file only, and that is fine.
    use_ffprobe(&fixture, &[("cut", &film(6000), false)]);
    fixture.scan(library);
    assert!(fixture.movie(library, "Cut").files[0].info.is_some());
    assert_eq!(problems(&fixture, library), found);

    while fixture.events.try_recv().is_ok() {}
    fixture.finish(fixture.app.start_video_check(library, None));
    let is_news = |event| matches!(event, AppEvent::ItemsChanged(_));
    assert!(!std::iter::from_fn(|| fixture.events.try_recv().ok()).any(is_news), "nothing has changed");
}

#[test]
fn a_check_beside_the_probe_keeps_what_it_finds() {
    let fixture = fixture();
    write_mkv(&fixture, "Movies/Cut (2001)/cut.mkv", 40 * MIB);
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let (begun, go_on) = (fixture.path("begun"), fixture.path("go-on"));
    let script = format!(
        "#!/bin/sh\ntouch '{}'\nwhile ! test -e '{}'; do sleep 0.01; done\necho '{}'\n",
        begun.display(),
        go_on.display(),
        film(6000)
    );
    fixture.write("ffprobe", &script);
    fs::set_permissions(fixture.path("ffprobe"), fs::Permissions::from_mode(0o755)).unwrap();
    fixture.change_all_settings(|settings| settings.scan.ffprobe_path = Some(fixture.path("ffprobe")));
    let probe = fixture.app.start_probe(library);
    while !begun.exists() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(fixture.end_of(fixture.app.start_video_check(library, None)), JobState::Done);
    fs::write(go_on, "").unwrap();
    assert_eq!(fixture.end_of(probe), JobState::Done);
    assert!(fixture.movie(library, "Cut").files[0].info.is_some());
    assert_eq!(problems(&fixture, library), expected(&[("cut.mkv", FileProblem::EndsEarly)]));
}

#[test]
fn a_cut_video_keeps_its_mark_when_it_moves() {
    let moves = [
        ("Movies/Cut (2001)", "Movies/Cut (2001) [neu]", "cut.mkv"),
        ("Movies/Cut (2001)/cut.mkv", "Movies/Cut (2001)/Film/cut.mkv", "cut.mkv"),
        ("Movies/Cut (2001)/cut.mkv", "Movies/Cut (2001)/other.mkv", "other.mkv"),
        ("Movies/Cut (2001)/cut.mkv", "Movies/Cut (2001)/cut [1080p].mkv", "cut [1080p].mkv"),
    ];
    for (from, to, name) in moves {
        let fixture = fixture();
        write_mkv(&fixture, "Movies/Cut (2001)/cut.mkv", 40 * MIB);
        let library = fixture.add_library("Movies", LibraryKind::Movies);
        fixture.scan(library);
        fixture.finish(fixture.app.start_video_check(library, None));
        fs::create_dir_all(fixture.path(to).parent().unwrap()).unwrap();
        fs::rename(fixture.path(from), fixture.path(to)).unwrap();
        fixture.scan(library);
        assert_eq!(problems(&fixture, library), expected(&[(name, FileProblem::EndsEarly)]), "{to}");
    }
}

#[test]
fn a_moved_episode_keeps_its_mark_and_a_new_file_has_none() {
    let fixture = fixture();
    let folder = "Series/Dark/Season 01";
    write_mkv(&fixture, &format!("{folder}/Dark S01E01.mkv"), 40 * MIB);
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    fixture.finish(fixture.app.start_video_check(library, None));
    let is_damaged = || {
        let show = wait(fixture.app.shows(Some(library))).unwrap().remove(0);
        show.attention.contains(&AttentionFlag::DamagedVideo)
    };
    let moved = format!("{folder}/Dark - S01E01 - Secrets.mkv");
    fs::rename(fixture.path(&format!("{folder}/Dark S01E01.mkv")), fixture.path(&moved)).unwrap();
    fixture.scan(library);
    assert!(is_damaged());

    fs::remove_file(fixture.path(&moved)).unwrap();
    write_mkv(&fixture, &format!("{folder}/Dark S01E01 again.mkv"), WHOLE);
    fixture.scan(library);
    assert!(!is_damaged());
}

#[test]
fn a_joined_recording_is_not_short() {
    let fixture = fixture();
    use_ffprobe(&fixture, &[("mkv", &film(1800), false), ("recording", &film(1800), false)]);
    for name in ["film.mkv", "recording.ts", "recording.MPG", "recording.vob"] {
        fixture.write(&format!("Movies/{name} (2001)/{name}"), name);
        fixture.write(&format!("Movies/{name} (2001)/movie.nfo"), &nfo(name));
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    assert_eq!(problems(&fixture, library), expected(&[("film.mkv", FileProblem::Short)]));
}

#[test]
fn a_folder_that_is_gone_does_not_end_the_check_of_the_others() {
    let fixture = fixture();
    write_mkv(&fixture, "Away/A (2001)/a.mkv", 40 * MIB);
    write_mkv(&fixture, "Away/B (2001)/b.mkv", 40 * MIB);
    write_mkv(&fixture, "Here/C (2001)/c.mkv", 40 * MIB);
    let roots = [fixture.path("Away"), fixture.path("Here")];
    let both = common::library("Movies", LibraryKind::Movies, &[&roots[0], &roots[1]]);
    let library = wait(fixture.app.save_library(both)).unwrap();
    fixture.scan(library);
    fs::rename(&roots[0], fixture.path("Unplugged")).unwrap();
    let job = fixture.app.start_video_check(library, None);
    assert_eq!(fixture.end_of(job), JobState::Done);
    let gone = (roots[0].display().to_string(), ErrorCode::NotFound);
    assert_eq!(fixture.finish(job), [gone, ("c.mkv".to_owned(), ErrorCode::EndsEarly)]);
    assert_eq!(problems(&fixture, library), expected(&[("c.mkv", FileProblem::EndsEarly)]));
}
