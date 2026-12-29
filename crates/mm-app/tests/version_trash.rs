//! One version of a movie or an episode goes to the trash: exactly its own files, and never the last video.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::{Fixture, fixture, movies_in, wait};
use mm_app::{Error, FileChangeKind, Files, ItemWork, WritePreview};
use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::tv::{Episode, EpisodeNumber};

type Errors = Vec<(String, ErrorCode)>;

fn id_of(files: &[MediaFile], name: &str) -> MediaFileId {
    files.iter().find(|file| file.path.ends_with(name)).unwrap_or_else(|| panic!("no {name}: {files:?}")).id
}

fn names(files: &[MediaFile]) -> Vec<String> {
    let name = |file: &MediaFile| {
        let label = file.version.as_ref().map_or_default(|version| format!(" [{version}]"));
        let part = file.part.map_or_default(|part| format!(" #{part}"));
        let missing = if file.missing { " missing" } else { "" };
        format!("{}{label}{part}{missing}", file.path.display())
    };
    let mut names: Vec<_> = files.iter().map(name).collect();
    names.sort();
    names
}

fn remove(fixture: &Fixture, library: LibraryId, name: &str) -> Errors {
    let movie = fixture.movie(library, "Heat");
    let video = id_of(&movie.files, name);
    fixture.finish(fixture.app.start_version_trash(library, ItemRef::Movie(movie.id), video, Files::Write))
}

fn refused(code: ErrorCode) -> Errors {
    vec![("Heat".to_owned(), code)]
}

/// Nothing happens, and the reason is this.
#[track_caller]
fn stays(fixture: &Fixture, library: LibraryId, name: &str, code: ErrorCode) {
    let before = (fixture.files("Movies"), names(&fixture.movie(library, "Heat").files));
    assert_eq!(remove(fixture, library, name), refused(code), "{name}");
    assert_eq!((fixture.files("Movies"), names(&fixture.movie(library, "Heat").files)), before, "{name}");
    assert_eq!(fixture.world.trash(), Vec::<String>::new(), "{name}");
}

const PLAIN: &str = "Heat (1995)/Heat (1995).mkv";
const SHARP: &str = "Heat (1995)/Heat (1995).1080p.mkv";

const VERSIONS: &[(&str, &str)] = &[
    (PLAIN, "a"),
    ("Heat (1995)/Heat (1995).srt", "s"),
    ("Heat (1995)/Heat (1995).de.forced.srt", "s"),
    ("Heat (1995)/Heat (1995).nfo", "<movie><title>Heat</title></movie>"),
    ("Heat (1995)/Heat (1995)-trailer.mkv", "t"),
    (SHARP, "bb"),
    ("Heat (1995)/Heat (1995).1080p.srt", "s"),
    ("Heat (1995)/Heat (1995).1080p.en.srt", "s"),
    ("Heat (1995)/Heat (1995).1080p.nfo", "<movie><title>Heat</title></movie>"),
    ("Heat (1995)/Heat (1995).2160p.srt", "s"),
    ("Heat (1995)/poster.jpg", "p"),
];

#[test]
fn only_files_with_the_exact_name_go_along() {
    for (video, gone) in [
        (PLAIN, vec!["Heat (1995).de.forced.srt", "Heat (1995).mkv", "Heat (1995).nfo", "Heat (1995).srt"]),
        (
            SHARP,
            vec!["Heat (1995).1080p.en.srt", "Heat (1995).1080p.mkv", "Heat (1995).1080p.nfo", "Heat (1995).1080p.srt"],
        ),
    ] {
        let (fixture, library) = movies_in(VERSIONS);
        let mut before = fixture.movie(library, "Heat");
        before.user.watched = true;
        before.user.note = Some("Mine".to_owned());
        before.locked.all = true;
        fixture.store().save_movies(std::slice::from_ref(&before)).unwrap();
        assert_eq!(remove(&fixture, library, video), []);
        assert_eq!(fixture.world.trash(), gone);

        let after = fixture.movie(library, "Heat");
        assert_eq!((after.id, &after.user, &after.locked), (before.id, &before.user, &before.locked));
        assert!(names(&after.files).iter().all(|name| !name.contains('[')), "a single version needs no name");
        fixture.scan(library);
        assert_eq!(fixture.movie(library, "Heat"), after, "a scan has nothing to add");
    }
}

#[test]
fn the_only_nfo_and_image_of_the_title_stay() {
    let (fixture, library) = movies_in(&[
        (PLAIN, "a"),
        (SHARP, "bb"),
        ("Heat (1995)/Heat (1995).nfo", "<movie><title>Heat</title></movie>"),
        ("Heat (1995)/Heat (1995)-poster.jpg", "p"),
    ]);
    assert_eq!(remove(&fixture, library, PLAIN), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995).mkv"]);
}

#[test]
fn a_file_with_the_name_of_two_videos_stays() {
    let (fixture, library) =
        movies_in(&[(PLAIN, "a"), ("Heat (1995)/Heat (1995).avi", "bb"), ("Heat (1995)/Heat (1995).srt", "s")]);
    assert_eq!(remove(&fixture, library, PLAIN), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995).mkv"]);

    // The same with a video that no scan has found yet.
    let (fixture, library) = movies_in(&[(PLAIN, "a"), (SHARP, "bb"), ("Heat (1995)/Heat (1995).srt", "s")]);
    fixture.write("Movies/Heat (1995)/Heat (1995).avi", "new");
    assert_eq!(remove(&fixture, library, PLAIN), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995).mkv"]);
}

#[test]
fn the_last_video_stays() {
    let (fixture, library) = movies_in(&[(PLAIN, "a")]);
    stays(&fixture, library, PLAIN, ErrorCode::LastVideo);

    let other = |change: &dyn Fn(&Fixture)| {
        let (fixture, library) = movies_in(&[(PLAIN, "a"), (SHARP, "bb")]);
        change(&fixture);
        stays(&fixture, library, PLAIN, ErrorCode::LastVideo);
    };
    let sharp = format!("Movies/{SHARP}");
    // The library still knows the other one.
    other(&|fixture| fs::remove_file(fixture.path(&sharp)).unwrap());
    other(&|fixture| fixture.write(&sharp, ""));
    other(&|fixture| fixture.write(&sharp, "cut off"));
}

#[cfg(unix)]
#[test]
fn a_link_is_no_other_video() {
    let fixture = fixture();
    fixture.write(&format!("Movies/{PLAIN}"), "a");
    std::os::unix::fs::symlink("Heat (1995).mkv", fixture.path(&format!("Movies/{SHARP}"))).unwrap();
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    stays(&fixture, library, PLAIN, ErrorCode::LastVideo);
    assert_eq!(remove(&fixture, library, SHARP), []);
    assert_eq!(fixture.files("Movies"), [PLAIN]);
}

#[test]
fn parts_are_one_version() {
    let parts = [("Heat (1995)/Heat (1995) CD1.avi", "a"), ("Heat (1995)/Heat (1995) CD2.avi", "bb")];
    let (fixture, library) = movies_in(&parts);
    stays(&fixture, library, "Heat (1995) CD1.avi", ErrorCode::LastVideo);

    let files = [&parts[..], &[(SHARP, "ccc"), ("Heat (1995)/Heat (1995).srt", "s")]].concat();
    let (fixture, library) = movies_in(&files);
    assert_eq!(remove(&fixture, library, "Heat (1995) CD2.avi"), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995) CD1.avi", "Heat (1995) CD2.avi", "Heat (1995).srt"]);

    // Half a film is no other video.
    let (fixture, library) = movies_in(&files);
    fs::remove_file(fixture.path("Movies/Heat (1995)/Heat (1995) CD2.avi")).unwrap();
    stays(&fixture, library, SHARP, ErrorCode::LastVideo);
    fixture.scan(library);
    stays(&fixture, library, SHARP, ErrorCode::LastVideo);
}

#[test]
fn what_went_before_a_failure_is_gone_from_the_library_too() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat (1995) CD1.avi", "a"),
        ("Heat (1995)/Heat (1995) CD2.avi", "bb"),
        (SHARP, "ccc"),
    ]);
    fixture.world.limit_trash(1);
    assert_eq!(remove(&fixture, library, "Heat (1995) CD1.avi"), refused(ErrorCode::TrashFailed));
    assert_eq!(fixture.world.trash(), ["Heat (1995) CD1.avi"]);
    let left = names(&fixture.movie(library, "Heat").files);
    assert!(left.len() == 2 && left.iter().all(|name| !name.contains("CD1")), "{left:?}");
}

#[test]
fn a_disc_stays_but_counts_as_another_video() {
    let (fixture, library) = movies_in(&[
        (PLAIN, "a"),
        ("Heat (1995)/VIDEO_TS/VIDEO_TS.IFO", "info"),
        ("Heat (1995)/VIDEO_TS/VTS_01_1.VOB", "film"),
    ]);
    stays(&fixture, library, "VIDEO_TS", ErrorCode::IsDisc);
    let vob = fixture.path("Movies/Heat (1995)/VIDEO_TS/VTS_01_1.VOB");
    fs::remove_file(&vob).unwrap();
    stays(&fixture, library, PLAIN, ErrorCode::LastVideo);
    fs::write(&vob, "film").unwrap();
    assert_eq!(remove(&fixture, library, PLAIN), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995).mkv"]);
}

#[test]
fn only_what_was_shown_goes() {
    let (fixture, library) = movies_in(VERSIONS);
    let movie = fixture.movie(library, "Heat");
    let (item, video) = (ItemRef::Movie(movie.id), id_of(&movie.files, SHARP));
    let look = |preview: &WritePreview| {
        wait(fixture.app.preview_work(library, vec![item], ItemWork::TrashVersion(video), preview.clone()))
    };
    let preview = WritePreview::default();
    look(&preview).unwrap();
    let changes = preview.changes();
    let shown: Vec<_> = changes.iter().map(|change| change.path.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(shown[0], "Heat (1995).1080p.mkv");
    assert!(shown.len() == 4 && changes.iter().all(|change| change.kind == FileChangeKind::Trashed), "{changes:?}");
    assert_eq!(fixture.world.trash(), Vec::<String>::new());

    fixture.write("Movies/Heat (1995)/Heat (1995).1080p.srt", "edited meanwhile");
    let start = |preview| fixture.finish(fixture.app.start_version_trash(library, item, video, Files::Shown(preview)));
    assert_eq!(start(preview), refused(ErrorCode::Changed));
    assert_eq!(fixture.world.trash(), Vec::<String>::new());
    // A question that shows nothing would not say why.
    assert!(matches!(look(&WritePreview::default()), Err(Error::File(ErrorCode::Changed))));

    fixture.scan(library);
    let preview = WritePreview::default();
    look(&preview).unwrap();
    assert_eq!(start(preview), []);
    assert_eq!(fixture.world.trash().len(), 4);
}

#[test]
fn a_changed_video_and_an_offline_drive_change_nothing() {
    let (fixture, library) = movies_in(VERSIONS);
    fixture.write(&format!("Movies/{PLAIN}"), "another film");
    stays(&fixture, library, PLAIN, ErrorCode::Changed);

    let before = names(&fixture.movie(library, "Heat").files);
    fs::rename(fixture.path("Movies"), fixture.path("Away")).unwrap();
    assert_eq!(remove(&fixture, library, SHARP), refused(ErrorCode::NotFound));
    assert_eq!(names(&fixture.movie(library, "Heat").files), before);
    fs::rename(fixture.path("Away"), fixture.path("Movies")).unwrap();
    assert_eq!(fixture.files("Movies").len(), VERSIONS.len());
}

#[test]
fn without_a_trash_a_version_stays_until_the_user_allows_to_lose_it() {
    let (fixture, library) = movies_in(&[(PLAIN, "a"), (SHARP, "bb")]);
    fixture.world.lose_trash();
    stays(&fixture, library, PLAIN, ErrorCode::TrashFailed);
    fixture.change_all_settings(|settings| settings.delete_without_trash = true);
    assert_eq!(remove(&fixture, library, PLAIN), []);
    assert_eq!(fixture.files("Movies"), [SHARP]);
}

#[test]
fn a_merged_version_leaves_the_folder_of_the_movie() {
    let (fixture, library) = movies_in(&[
        ("z.heat/heat.mkv", "a"),
        ("z.heat/movie.nfo", "<movie><title>Heat</title></movie>"),
        ("Another/x.mkv", "bb"),
        ("Another/movie.nfo", "<movie><title>Another</title></movie>"),
    ]);
    let other = fixture.movie(library, "Another").id;
    assert_eq!(fixture.finish(fixture.app.start_merge(library, fixture.movie(library, "Heat").id, vec![other])), []);
    assert_eq!(remove(&fixture, library, "z.heat/heat.mkv"), []);
    assert_eq!(fixture.world.trash(), ["heat.mkv"]);
    let after = fixture.movie(library, "Heat");
    assert_eq!(after.folder, std::path::Path::new("Another"));
    fixture.scan(library);
    assert_eq!((fixture.titles(library), fixture.movie(library, "Heat").id), (vec!["Heat".to_owned()], after.id));
}

fn series(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    for (path, content) in files {
        fixture.write(&format!("Series/Dark/{path}"), content);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    (fixture, library)
}

fn episodes(fixture: &Fixture, library: LibraryId) -> Vec<Episode> {
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let rows = wait(fixture.app.episodes(show)).unwrap();
    rows.iter().map(|row| wait(fixture.app.episode(row.id)).unwrap().unwrap()).collect()
}

fn remove_of(fixture: &Fixture, library: LibraryId, number: u32, name: &str) -> Vec<ErrorCode> {
    let episodes = episodes(fixture, library);
    let is_it = |episode: &&Episode| episode.numbers.aired == Some(EpisodeNumber { season: 1, episode: number });
    let episode = episodes.iter().find(is_it).unwrap();
    let video = id_of(&episode.files, name);
    let job = fixture.app.start_version_trash(library, ItemRef::Episode(episode.id), video, Files::Write);
    fixture.finish(job).into_iter().map(|(_, code)| code).collect()
}

#[test]
fn a_version_of_an_episode_goes_with_its_own_files() {
    let (fixture, library) = series(&[
        ("Dark.S01E01.mkv", "a"),
        ("Dark.S01E01.de.srt", "s"),
        ("Dark.S01E01-thumb.jpg", "t"),
        ("Dark.S01E01.1080p.mkv", "bb"),
        ("Dark.S01E01.1080p.de.srt", "s"),
        ("Dark.S01E02.mkv", "ccc"),
        ("tvshow.nfo", "<tvshow><title>Dark</title></tvshow>"),
    ]);
    assert_eq!(remove_of(&fixture, library, 2, "Dark.S01E02.mkv"), [ErrorCode::LastVideo]);
    assert_eq!(remove_of(&fixture, library, 1, "Dark.S01E01.mkv"), []);
    assert_eq!(fixture.world.trash(), ["Dark.S01E01.de.srt", "Dark.S01E01.mkv"]);
    let after = episodes(&fixture, library);
    assert_eq!(after.len(), 2);
    fixture.scan(library);
    assert_eq!(episodes(&fixture, library), after, "a scan has nothing to add");
}

#[test]
fn a_file_with_two_episodes_goes_only_when_both_keep_another() {
    let both = ("Dark.S01E01-E02.mkv", "a");
    let (fixture, library) = series(&[both, ("Dark.S01E01-E02.1080p.mkv", "bb")]);
    assert_eq!(remove_of(&fixture, library, 1, both.0), []);
    assert_eq!(fixture.world.trash(), [both.0]);
    let left = episodes(&fixture, library);
    assert!(left.len() == 2 && left.iter().all(|episode| episode.files.len() == 1), "{left:?}");
    fixture.scan(library);
    assert_eq!(episodes(&fixture, library), left);

    // The second episode is only in the common file.
    let (fixture, library) = series(&[both, ("Dark.S01E01.1080p.mkv", "bb")]);
    let mut all = episodes(&fixture, library);
    let single =
        all.iter().flat_map(|episode| &episode.files).find(|file| file.path.ends_with("Dark.S01E01.1080p.mkv"));
    let single = single.unwrap().clone();
    let common = all.iter().flat_map(|episode| &episode.files).find(|file| file.path.ends_with(both.0));
    let common = common.unwrap().clone();
    let first = all.iter_mut().find(|episode| episode.files.iter().any(|file| file.id == common.id)).unwrap();
    first.files = vec![common, single];
    fixture.store().save_episodes(std::slice::from_ref(first)).unwrap();
    let (item, video) = (ItemRef::Episode(first.id), first.files[0].id);
    let job = fixture.app.start_version_trash(library, item, video, Files::Write);
    let errors: Vec<_> = fixture.finish(job).into_iter().map(|(_, code)| code).collect();
    assert_eq!(errors, [ErrorCode::LastVideo]);
    assert_eq!(fixture.world.trash(), Vec::<String>::new());
}

/// A name makes the app forget that a file is a part, and so does a merge.
#[test]
fn half_a_film_is_no_other_video() {
    let (first, second) = ("Heat (1995)/Heat (1995) CD1.avi", "Heat (1995)/Heat (1995) CD2.avi");
    let (fixture, library) = movies_in(&[(first, "a"), (second, "bb"), (SHARP, "ccc")]);
    fs::remove_file(fixture.path(&format!("Movies/{second}"))).unwrap();
    fixture.scan(library);
    stays(&fixture, library, SHARP, ErrorCode::LastVideo);
    // A name for the version takes its number away.
    let movie = fixture.movie(library, "Heat");
    let name = vec![(id_of(&movie.files, first), "Old".to_owned())];
    assert_eq!(fixture.finish(fixture.app.start_name_versions(library, movie.id, name)), []);
    stays(&fixture, library, SHARP, ErrorCode::LastVideo);
}

#[test]
fn a_first_part_alone_is_no_other_video() {
    for alone in ["Heat (1995) CD1.avi", "Heat (1995) CD2.avi", "Heat (1995) Disc 1.avi"] {
        let (fixture, library) = movies_in(&[(&format!("Heat (1995)/{alone}"), "a"), (SHARP, "ccc")]);
        stays(&fixture, library, SHARP, ErrorCode::LastVideo);
    }
}

#[test]
fn half_a_film_of_a_merged_title_is_no_other_video() {
    let nfo = |title: &str| format!("<movie><title>{title}</title></movie>");
    for (folder, first, second) in [
        ("Other CD1", "Other CD1.avi", None),
        ("Other Part 1", "Other Part 1.avi", None),
        ("Other", "Other 1of2.avi", None),
        ("Other", "CD1/other.avi", Some("CD2/other.avi")),
        ("Other", "other-a.avi", Some("other-b.avi")),
    ] {
        let mut files = vec![
            ("Heat/heat.mkv".to_owned(), "a".to_owned()),
            ("Heat/movie.nfo".to_owned(), nfo("Heat")),
            (format!("{folder}/{first}"), "bb".to_owned()),
            (format!("{folder}/movie.nfo"), nfo("Other")),
        ];
        files.extend(second.map(|name| (format!("{folder}/{name}"), "ccc".to_owned())));
        let files: Vec<_> = files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
        let (fixture, library) = movies_in(&files);
        let merged = vec![fixture.movie(library, "Other").id];
        let job = fixture.app.start_merge(library, fixture.movie(library, "Heat").id, merged);
        assert_eq!(fixture.finish(job), []);
        if let Some(name) = second {
            fs::remove_file(fixture.path(&format!("Movies/{folder}/{name}"))).unwrap();
        }
        stays(&fixture, library, "Heat/heat.mkv", ErrorCode::LastVideo);
        fixture.scan(library);
        stays(&fixture, library, "Heat/heat.mkv", ErrorCode::LastVideo);
    }
}

#[test]
fn the_size_of_a_disc_is_no_part() {
    let (fixture, library) = movies_in(&[(PLAIN, "a"), ("Heat (1995)/Heat (1995).DVD9.mkv", "bb")]);
    assert_eq!(remove(&fixture, library, PLAIN), []);
}

#[test]
fn the_number_of_an_episode_is_no_part() {
    for kind in [LibraryKind::Tv, LibraryKind::Mixed] {
        let fixture = fixture();
        fixture.write("Series/Dark/Season 1 Disc 1/Folge 5.mkv", "a");
        fixture.write("Series/Dark/Season 1 Disc 1/Folge 05 1080p.mkv", "bb");
        let library = fixture.add_library("Series", kind);
        fixture.scan(library);
        assert_eq!(remove_of(&fixture, library, 5, "Folge 5.mkv"), []);
    }
}

/// "Part 1" in the name of both versions is the film itself.
#[test]
fn a_film_called_part_one_can_have_versions() {
    let (fixture, library) = movies_in(&[
        ("Heat Part 1 (1995)/Heat Part 1 (1995) - 720p.mkv", "a"),
        ("Heat Part 1 (1995)/Heat Part 1 (1995) - 1080p.mkv", "bb"),
    ]);
    let movie = fixture.movie(library, "Heat Part 1");
    let video = id_of(&movie.files, "Heat Part 1 (1995) - 720p.mkv");
    let job = fixture.app.start_version_trash(library, ItemRef::Movie(movie.id), video, Files::Write);
    assert_eq!(fixture.finish(job), []);
}

#[test]
fn a_note_about_a_film_is_no_other_video() {
    for note in ["Heat (1995).strm", "Heat (1995).disc", "Heat (1995).1080p.ASX"] {
        let (fixture, library) = movies_in(&[(PLAIN, "a"), (&format!("Heat (1995)/{note}"), "http://x")]);
        stays(&fixture, library, PLAIN, ErrorCode::LastVideo);
        assert_eq!(remove(&fixture, library, note), [], "{note}");
    }
}

#[cfg(unix)]
fn link(fixture: &Fixture, target: &str, link: &str) {
    let link = fixture.path(link);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(unix)]
#[test]
fn a_file_that_another_title_links_to_stays() {
    // An episode of the same show.
    let fixture = fixture();
    fixture.write("Series/Dark/Dark.S01E01.mkv", "a");
    fixture.write("Series/Dark/Dark.S01E01.1080p.mkv", "bb");
    link(&fixture, "Dark.S01E01.mkv", "Series/Dark/Dark.S01E02.mkv");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    assert_eq!(remove_of(&fixture, library, 1, "Dark.S01E01.mkv"), [ErrorCode::LinkedTo]);
    assert_eq!(remove_of(&fixture, library, 1, "Dark.S01E01.1080p.mkv"), []);

    // Another movie, over a second link and a linked folder; then one of another library.
    for (target, library_of_link) in [("../Alias/Step.mkv", "Movies"), ("../Alias/Step.mkv", "Others")] {
        let (fixture, library) = movies_in(&[(PLAIN, "a"), (SHARP, "bb")]);
        link(&fixture, "Movies/Heat (1995)", "Target");
        link(&fixture, "../Target/heat (1995).MKV", "Away/Step.mkv");
        link(&fixture, "../Away", &format!("{library_of_link}/Alias"));
        link(&fixture, target, &format!("{library_of_link}/Copy/Copy.mkv"));
        let other =
            if library_of_link == "Movies" { library } else { fixture.add_library("Others", LibraryKind::Movies) };
        fixture.scan(other);
        // The names of files are the same in any case only on some drives.
        if fixture.path("Target/heat (1995).MKV").exists() {
            stays(&fixture, library, PLAIN, ErrorCode::LinkedTo);
        }
        assert_eq!(remove(&fixture, library, SHARP), []);
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_nowhere_now_could_lead_to_the_file() {
    let (fixture, library) = movies_in(&[(PLAIN, "a"), (SHARP, "bb")]);
    link(&fixture, "Movies/Heat (1995)", "Alias");
    link(&fixture, "../../Alias/Heat (1995).mkv", "Others/Copy/Copy.mkv");
    let others = fixture.add_library("Others", LibraryKind::Movies);
    fixture.scan(others);
    fs::remove_file(fixture.path("Alias")).unwrap();
    stays(&fixture, library, PLAIN, ErrorCode::LinkedTo);
    // The same while the drive with the link is away.
    fs::rename(fixture.path("Others"), fixture.path("Away")).unwrap();
    stays(&fixture, library, PLAIN, ErrorCode::LinkedTo);
    fs::rename(fixture.path("Away"), fixture.path("Others")).unwrap();
    // One that is gone leads nowhere.
    fs::remove_file(fixture.path("Others/Copy/Copy.mkv")).unwrap();
    assert_eq!(remove(&fixture, library, PLAIN), []);
}

#[cfg(unix)]
#[test]
fn two_entries_that_lead_to_one_file_are_one_video() {
    let (fixture, library) = movies_in(&[
        ("Aaa/heat.mkv", "a"),
        ("Aaa/movie.nfo", "<movie><title>Heat</title></movie>"),
        ("Bbb/heat.mkv", "b"),
        ("Bbb/movie.nfo", "<movie><title>Other</title></movie>"),
    ]);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    for folder in ["Aaa", "Bbb"] {
        let file = fs::File::options().write(true).open(fixture.path(&format!("Movies/{folder}/heat.mkv")));
        file.unwrap().set_modified(time).unwrap();
    }
    fixture.scan(library);
    let other = fixture.movie(library, "Other").id;
    let job = fixture.app.start_merge(library, fixture.movie(library, "Heat").id, vec![other]);
    assert_eq!(fixture.finish(job), []);
    fs::remove_dir_all(fixture.path("Movies/Bbb")).unwrap();
    link(&fixture, "Aaa", "Movies/Bbb");
    // Also when the picked one is the link: its file is that of the other.
    stays(&fixture, library, "Aaa/heat.mkv", ErrorCode::LastVideo);
    stays(&fixture, library, "Bbb/heat.mkv", ErrorCode::LastVideo);
}

#[test]
fn a_word_that_ends_like_a_language_is_no_language() {
    let (fixture, library) = movies_in(&[
        ("Ali/Ali.mkv", "a"),
        ("Ali/Ali.en.srt", "s"),
        ("Ali/Ali (de).srt", "s"),
        ("Ali/Ali 1080p.mkv", "bb"),
        ("Ali/Alien.srt", "s"),
        ("Ali/Alide.forced.srt", "s"),
    ]);
    let movie = fixture.movie(library, "Ali");
    let video = id_of(&movie.files, "Ali/Ali.mkv");
    let job = fixture.app.start_version_trash(library, ItemRef::Movie(movie.id), video, Files::Write);
    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.world.trash(), ["Ali (de).srt", "Ali.en.srt", "Ali.mkv"]);
}

#[test]
fn a_split_version_that_stays_keeps_the_name_a_scan_gives() {
    let parts = [("Heat (1995)/Heat (1995).1080p.CD1.mkv", "a"), ("Heat (1995)/Heat (1995).1080p.CD2.mkv", "bb")];
    let (fixture, library) = movies_in(&[&parts[..], &[(PLAIN, "ccc")]].concat());
    assert_eq!(remove(&fixture, library, PLAIN), []);
    let (fresh, other) = movies_in(&parts);
    let after = names(&fixture.movie(library, "Heat").files);
    assert_eq!(after, names(&fresh.movie(other, "Heat").files));
    fixture.scan(library);
    assert_eq!(names(&fixture.movie(library, "Heat").files), after);
}
