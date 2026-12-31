//! Subtitles from a server of the test.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::test_server::{Reply, TestServer};
use common::world::{id, movie, show};
use common::{Fixture, movies_in, scrape, wait};
use mm_app::{Error, FileChangeKind, Files, ProviderError, Retry, ScrapeOptions, Secret, SubtitleQuota, WritePreview};
use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId, ShowId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::streams::{MediaInfo, SubtitleStream};
use mm_domain::tv::EpisodeOrder;

fn hit(file: u64, language: &str, more: &str) -> String {
    format!(r#"{{"attributes":{{"language":"{language}","release":"R{file}",{more}"files":[{{"file_id":{file}}}]}}}}"#)
}

fn list(target: &str, hits: &[String]) -> Reply {
    Reply::ok(target, &format!(r#"{{"data":[{}]}}"#, hits.join(",")))
}

fn link(name: &str, left: u32) -> Reply {
    Reply::ok("/download", &format!(r#"{{"link":"https://dl.test/{name}","remaining":{left}}}"#))
}

fn connect(fixture: &Fixture, mut replies: Vec<Reply>) -> TestServer {
    replies.push(Reply::ok("/login", r#"{"token":"T"}"#));
    let server = TestServer::start(replies);
    fixture.world.set_subtitles(&server.url);
    wait(fixture.app.set_api_key(Secret::Subtitles, "key".to_owned())).unwrap();
    wait(fixture.app.set_api_key(Secret::SubtitleAccount, "ada pass word".to_owned())).unwrap();
    server
}

fn downloads(server: &TestServer) -> usize {
    server.targets().iter().filter(|target| target.contains("/download")).count()
}

/// As if `ffprobe` had read these files and found no subtitles inside.
fn probe(fixture: &Fixture, files: &[MediaFile]) {
    let videos = files.iter().filter(|file| file.role == FileRole::Video);
    let infos: Vec<_> = videos.map(|video| (video.id, MediaInfo::default())).collect();
    fixture.store().save_media_infos(&infos).unwrap();
}

/// Large enough for a hash.
fn large() -> String {
    "x".repeat(200_000)
}

/// "Heat", matched and probed.
fn heat(files: &[(&str, &str)]) -> (Fixture, LibraryId, ItemRef, MediaFileId) {
    let (fixture, library) = movies_in(files);
    let mut heat = movie("949", "Heat", 1995);
    heat.artwork.clear();
    fixture.world.add_movie(heat);
    scrape(&fixture, library, "Heat");
    let movie = fixture.movie(library, "Heat");
    probe(&fixture, &movie.files);
    let video = movie.files.iter().find(|file| file.role == FileRole::Video).unwrap().id;
    (fixture, library, ItemRef::Movie(movie.id), video)
}

#[test]
fn missing_languages_are_filled_and_nothing_else() {
    let (fixture, library, item, video) =
        heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.fr.srt", "mine")]);
    fixture.change_all_settings(|settings| {
        settings.subtitles.languages = ["de", "en", "fr", "it", "es"].map(str::to_owned).into();
    });
    let (codec, language) = ("subrip".to_owned(), Some("spa".to_owned()));
    let stream = SubtitleStream { codec, language, title: None, default: false, forced: false };
    let info = MediaInfo { subtitles: vec![stream], ..MediaInfo::default() };
    fixture.store().save_media_infos(&[(video, info)]).unwrap();
    let hits = [
        hit(1, "de", r#""ai_translated":true,"#),
        hit(2, "de", r#""foreign_parts_only":true,"moviehash_match":true,"#),
        hit(3, "de", r#""hearing_impaired":true,"download_count":9,"#),
        hit(4, "de", ""),
        hit(5, "en", r#""hearing_impaired":true,"#),
        hit(6, "it", r#""machine_translated":true,"#),
    ];
    let server = connect(&fixture, vec![list("/subtitles", &hits), link("a", 9), link("b", 8)]);

    let job = fixture.app.start_subtitles(library, vec![item]);

    assert_eq!(fixture.finish(job), [("Heat".to_owned(), ErrorCode::NoSubtitle)], "none in Italian");
    assert_eq!(fixture.app.retry_of(job), Some(Retry::Subtitles(1)));
    let subtitles = |fixture: &Fixture| {
        let files = fixture.files("Movies/Heat (1995)").into_iter();
        files.filter(|file| file.ends_with("srt")).collect::<Vec<_>>()
    };
    assert_eq!(subtitles(&fixture), ["Heat.de.srt", "Heat.en.sdh.srt", "Heat.fr.srt"]);
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.de.srt"), "https://dl.test/a");
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.fr.srt"), "mine");
    let requests = server.requests();
    assert!(requests[0].starts_with("/subtitles?languages=de%2Cen%2Cit&tmdb_id=949 "), "{}", requests[0]);
    let picked: Vec<_> = requests.iter().filter(|request| request.contains("file_id")).collect();
    assert!(picked[0].contains(r#""file_id":4"#) && picked[1].contains(r#""file_id":5"#), "{picked:?}");

    let known = fixture.movie(library, "Heat");
    let tags = SubtitleTags { language: Some("en".to_owned()), forced: false, sdh: true };
    assert!(known.files.iter().any(|file| file.role == FileRole::Subtitle(tags.clone())));
    fixture.scan(library);
    assert_eq!(fixture.movie(library, "Heat"), known, "a scan sees the same");
}

#[test]
fn a_job_ends_when_the_account_has_nothing_left() {
    let files = [("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "video")];
    let (fixture, library, item, _) = heat(&files);
    fixture.world.add_movie(movie("14160", "Up", 2009));
    scrape(&fixture, library, "Up");
    let up = fixture.movie(library, "Up");
    probe(&fixture, &up.files);
    let up = ItemRef::Movie(up.id);
    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), Reply::status("/download", 406)]);

    let job = fixture.app.start_subtitles(library, vec![item, up]);

    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert_eq!(fixture.app.job_errors(job)[0].code, ErrorCode::QuotaUsed);
    assert_eq!(downloads(&server), 1);
}

#[test]
fn parts_only_get_what_was_made_for_them() {
    let (fixture, library, item, _) = heat(&[("Heat (1995)/Heat CD1.mkv", "one"), ("Heat (1995)/Heat CD2.mkv", "two")]);
    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), link("a", 9)]);
    let errors = fixture.finish(fixture.app.start_subtitles(library, vec![item]));
    assert_eq!(errors, [("Heat".to_owned(), ErrorCode::NoSubtitle), ("Heat".to_owned(), ErrorCode::NoSubtitle)]);
    assert_eq!(downloads(&server), 0);
}

#[test]
fn a_video_that_was_not_read_yet_costs_nothing() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), link("a", 9)]);
    let errors = fixture.finish(fixture.app.start_subtitles(library, vec![item]));
    assert_eq!((errors, server.targets().len()), (vec![("Heat".to_owned(), ErrorCode::NotProbed)], 0));
}

#[test]
fn a_subtitle_of_another_version_does_not_count() {
    let (fixture, library, item, _) = heat(&[
        ("Heat (1995)/Heat.mkv", "one"),
        ("Heat (1995)/Heat.Extended.mkv", "two"),
        ("Heat (1995)/Heat.Extended.pt.srt", "mine"),
    ]);
    fixture.change_all_settings(|settings| settings.subtitles.languages = vec!["pt".to_owned()]);
    connect(&fixture, vec![list("/subtitles", &[hit(1, "pt-PT", "")]), link("a", 9)]);
    assert_eq!(fixture.finish(fixture.app.start_subtitles(library, vec![item])), []);
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.pt-PT.srt"), "https://dl.test/a");
    assert!(!fixture.path("Movies/Heat (1995)/Heat.Extended.pt-PT.srt").exists());
}

#[test]
fn the_region_is_kept() {
    let (fixture, library, item, _) =
        heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.pt-PT.srt", "mine")]);
    fixture.change_all_settings(|settings| {
        settings.subtitles.languages = ["pt-PT", "pt-BR", "zh-TW"].map(str::to_owned).into();
    });
    let hits = [hit(1, "pt-PT", ""), hit(2, "zh-CN", ""), hit(3, "pt-BR", "")];
    let server = connect(&fixture, vec![list("/subtitles", &hits), link("a", 9)]);

    let errors = fixture.finish(fixture.app.start_subtitles(library, vec![item]));

    assert_eq!(errors, [("Heat".to_owned(), ErrorCode::NoSubtitle)], "none for Taiwan");
    let request = server.requests().remove(0);
    assert!(request.starts_with("/subtitles?languages=pt-br%2Czh-tw&"), "{request}");
    let folder = "Movies/Heat (1995)";
    assert_eq!(fixture.files(folder).iter().filter(|file| file.ends_with("srt")).count(), 2);
    assert_eq!(fixture.read(&format!("{folder}/Heat.pt-BR.srt")), "https://dl.test/a");
    let known = fixture.movie(library, "Heat");
    fixture.scan(library);
    assert_eq!(fixture.movie(library, "Heat"), known, "a scan sees the same");
}

#[test]
fn a_picked_subtitle_is_written_as_shown_and_downloaded_once() {
    let (fixture, _, item, video) = heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.de.srt", "old")]);
    let user = r#"{"data":{"allowed_downloads":20,"remaining_downloads":12}}"#;
    let replies = vec![list("/subtitles", &[hit(4, "de", "")]), link("a", 11), Reply::ok("/infos/user", user)];
    let server = connect(&fixture, replies);
    let quota = wait(fixture.app.subtitle_quota()).unwrap();
    assert_eq!(quota, SubtitleQuota { left: 12, per_day: 20 });
    let hits = wait(fixture.app.subtitles(item, video, Vec::new())).unwrap();
    let set = |files| wait(fixture.app.set_subtitle(item, video, hits[0].clone(), files));

    let preview = WritePreview::default();
    assert_eq!(set(Files::Preview(preview.clone())).unwrap(), None);
    assert_eq!(preview.changes()[0].kind, FileChangeKind::Replaced);
    assert_eq!(downloads(&server), 0, "a preview costs nothing");

    fixture.write("Movies/Heat (1995)/Heat.de.srt", "changed meanwhile");
    assert!(matches!(set(Files::Shown(preview.clone())), Err(Error::FilesChanged)));
    let again = preview.again();
    set(Files::Preview(again.clone())).unwrap();
    assert_eq!(set(Files::Shown(again)).unwrap(), Some(11));

    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.de.srt"), "https://dl.test/a");
    assert_eq!(downloads(&server), 1, "it was here already");
}

#[test]
fn the_keys_are_needed_and_stay_with_the_secrets() {
    let (fixture, library, item, _) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    let job = fixture.app.start_subtitles(library, vec![item]);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert_eq!(fixture.app.job_errors(job)[0].code, ErrorCode::Unauthorized);

    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), link("a", 1)]);
    wait(fixture.app.set_api_key(Secret::SubtitleAccount, String::new())).unwrap();
    assert!(matches!(wait(fixture.app.subtitle_quota()), Err(Error::Provider(ProviderError::MissingKey))));
    let job = fixture.app.start_subtitles(library, vec![item]);
    assert_eq!((fixture.end_of(job), downloads(&server)), (JobState::Failed, 0));

    wait(fixture.app.set_api_key(Secret::SubtitleAccount, "ada pass word".to_owned())).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_subtitles(library, vec![item])), []);
    for file in fixture.files("data") {
        let content = std::fs::read(fixture.path("data").join(&file)).unwrap();
        assert!(!content.windows(9).any(|part| part == b"pass word"), "{file}");
    }
}

/// "Dark" with one video, probed.
fn dark(video: &str) -> (Fixture, LibraryId, ShowId) {
    let fixture = common::fixture().with_key();
    fixture.write(&format!("Series/Dark (2017)/Season 01/{video}.mkv"), &large());
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    fixture.world.add_tmdb_show(show(id(Provider::Tmdb, "70523"), "Dark", 2017, &[(1, 1, "A"), (1, 2, "B")]));
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(show)], options, Files::AppOnly));
    for episode in fixture.store().episodes(show).unwrap() {
        probe(&fixture, &episode.files);
    }
    (fixture, library, show)
}

#[test]
fn an_episode_is_searched_by_show_and_number() {
    let (fixture, library, show) = dark("Dark - S01E01");
    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), link("a", 9)]);
    assert_eq!(fixture.finish(fixture.app.start_subtitles(library, vec![ItemRef::Show(show)])), []);
    let target = &server.targets()[0];
    assert!(target.starts_with("/subtitles?episode_number=1&languages=de&moviehash="), "{target}");
    assert!(target.contains("&parent_tmdb_id=70523&season_number=1 "), "{target}");
    assert_eq!(fixture.read("Series/Dark (2017)/Season 01/Dark - S01E01.de.srt"), "https://dl.test/a");
}

#[test]
fn a_file_with_several_episodes_only_gets_what_was_made_for_it_and_all_of_them_have_it() {
    let (fixture, library, show) = dark("Dark - S01E01-E02");
    let subtitles = |hits: &[String]| {
        let server = connect(&fixture, vec![list("/subtitles", hits), link("a", 9)]);
        (fixture.finish(fixture.app.start_subtitles(library, vec![ItemRef::Show(show)])), server.targets().remove(0))
    };
    let (errors, target) = subtitles(&[hit(1, "de", "")]);
    assert_eq!(errors, [("A".to_owned(), ErrorCode::NoSubtitle)], "that is one for the first half");
    assert!(target.starts_with("/subtitles?languages=de&moviehash=") && !target.contains("tmdb"), "{target}");

    assert_eq!(subtitles(&[hit(1, "de", r#""moviehash_match":true,"#)]).0, []);
    assert_eq!(fixture.read("Series/Dark (2017)/Season 01/Dark - S01E01-E02.de.srt"), "https://dl.test/a");
    for row in wait(fixture.app.episodes(show)).unwrap() {
        let episode = wait(fixture.app.episode(row.id)).unwrap().unwrap();
        assert!(episode.files.iter().any(|file| matches!(file.role, FileRole::Subtitle(_))));
    }
}

#[test]
fn only_the_aired_number_is_sent() {
    let (fixture, library, show) = dark("Dark - S01E01");
    let mut episode = fixture.store().episodes(show).unwrap().remove(0);
    let number = episode.numbers.aired.take();
    episode.numbers.dvd = number;
    fixture.store().save_episodes(&[episode.clone()]).unwrap();
    let mut known = fixture.store().show(show).unwrap().unwrap();
    known.order = EpisodeOrder::Dvd;
    fixture.store().save_shows(&[known]).unwrap();
    let video = episode.files.iter().find(|file| file.role == FileRole::Video).unwrap().id;

    let server = connect(&fixture, vec![list("/subtitles", &[hit(1, "de", "")]), link("a", 9)]);
    let errors = fixture.finish(fixture.app.start_subtitles(library, vec![ItemRef::Show(show)]));
    assert_eq!((errors.len(), downloads(&server)), (1, 0), "it could be of any episode");
    wait(fixture.app.subtitles(ItemRef::Episode(episode.id), video, Vec::new())).unwrap();
    for target in server.targets() {
        assert!(!target.contains("episode_number"), "{target}");
    }
    assert!(server.targets()[1].contains("parent_tmdb_id=70523"), "{:?}", server.targets());
}

#[test]
fn no_download_is_spent_on_what_is_there() {
    let (fixture, library, item, _) =
        heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.Remastered.de.srt", "mine")]);
    fixture.change_all_settings(|settings| {
        settings.subtitles.languages = ["de", "pt-BR", "pt"].map(str::to_owned).into();
    });
    let hits = [hit(1, "de", ""), hit(2, "pt-BR", "")];
    let server = connect(&fixture, vec![list("/subtitles", &hits), link("a", 9)]);
    assert_eq!(fixture.finish(fixture.app.start_subtitles(library, vec![item])), []);
    assert_eq!(downloads(&server), 1, "only the Portuguese one, and only once");
    assert!(!fixture.path("Movies/Heat (1995)/Heat.de.srt").exists());
}

#[test]
fn a_list_knows_the_missing_languages_whatever_the_settings_say() {
    let (fixture, library, _, _) = heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.ger.srt", "mine")]);
    let missing = fixture.movies(library).remove(0).missing_languages;
    // A saved view may ask for a language that left the settings.
    assert!(missing.audio.contains(&"de") && missing.audio.contains(&"fr"));
    assert!(!missing.subtitles.contains(&"de") && missing.subtitles.contains(&"fr"));
}
