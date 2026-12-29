//! Which titles lack a language in their audio or subtitles.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{episode, file, fixture, info, movie, saved_library, show};
use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::streams::SubtitleStream;

/// `inside` are subtitles; an exclamation mark makes them forced ones.
fn video(library: &Library, path: &str, audio: &[&str], inside: &[&str]) -> MediaFile {
    let mut info = info(1920, 1080, &[], audio);
    info.subtitles = inside
        .iter()
        .map(|code| SubtitleStream {
            codec: "subrip".to_owned(),
            language: Some(code.trim_end_matches('!').to_owned()),
            title: None,
            default: false,
            forced: code.ends_with('!'),
        })
        .collect();
    MediaFile { info: Some(info), ..file(library, path, FileRole::Video) }
}

/// Of the languages that the tests use; every title lacks most others.
fn some_of(missing: &[&str]) -> String {
    let used = missing.iter().filter(|code| ["de", "en", "pt-BR"].contains(code));
    used.copied().collect::<Vec<_>>().join(" ")
}

fn subtitle(library: &Library, path: &str, language: &str, forced: bool) -> MediaFile {
    let tags = SubtitleTags { language: Some(language.to_owned()), forced, sdh: false };
    file(library, path, FileRole::Subtitle(tags))
}

#[test]
fn movies_lack_what_no_version_and_no_file_beside_it_has() {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Films", LibraryKind::Movies);
    let unknown = |path| file(&library, path, FileRole::Video);
    let mut gone = video(&library, "h/h.mkv", &["en"], &[]);
    gone.missing = true;
    let mut untagged = video(&library, "i/i.mkv", &["en"], &["de", "en", "pt-BR"]);
    untagged.info.as_mut().unwrap().audio[0].language = None;
    let movies = [
        ("other codes", vec![video(&library, "a/a.mkv", &["ger", "eng"], &["deu", "en-US", "pt"])]),
        (
            "only forced",
            vec![
                video(&library, "b/b.mkv", &["de", "en"], &["de!", "en"]),
                subtitle(&library, "b/b.de.forced.srt", "de", true),
            ],
        ),
        (
            "beside it",
            vec![video(&library, "c/c.mkv", &["en"], &["en"]), subtitle(&library, "c/c.de.srt", "de", false)],
        ),
        (
            "two versions",
            vec![video(&library, "d/d1.mkv", &["en"], &["en"]), video(&library, "d/d2.mkv", &["de"], &["de"])],
        ),
        ("not read", vec![unknown("e/e.mkv")]),
        ("one not read", vec![video(&library, "f/f1.mkv", &["en"], &[]), unknown("f/f2.mkv")]),
        ("gone", vec![gone]),
        ("no language", vec![untagged]),
    ];
    let movies = movies.map(|(title, files)| movie(&library, title, files));
    let ids = fixture.store.save_movies(&movies).unwrap();
    let missing = fixture.store.movies_without_languages(Some(library.id)).unwrap();
    let lacks: Vec<_> = ids
        .iter()
        .map(|id| missing.get(id).map(|missing| (some_of(&missing.audio), some_of(&missing.subtitles))))
        .collect();
    let some = |audio: &str, subtitles: &str| Some((audio.to_owned(), subtitles.to_owned()));
    let expected = [
        some("pt-BR", ""),
        some("pt-BR", "de pt-BR"),
        some("de pt-BR", "pt-BR"),
        some("pt-BR", "pt-BR"),
        None,
        None,
        None,
        some("de en pt-BR", ""),
    ];
    assert_eq!(lacks, expected);
}

#[test]
fn a_show_lacks_what_one_episode_with_a_video_lacks() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Series", LibraryKind::Tv);
    let id = store.save_shows(&[show(&library, "Tidewatch", vec![])]).unwrap()[0];
    let episodes = [
        episode(id, 1, 1, vec![video(&library, "T/1.mkv", &["de", "en"], &["en"])]),
        episode(id, 1, 2, vec![file(&library, "T/2.mkv", FileRole::Video)]),
        episode(id, 1, 3, vec![]),
    ];
    store.save_episodes(&episodes).unwrap();
    let missing = || store.shows_without_languages(Some(library.id)).unwrap().remove(&id).unwrap();
    assert_eq!((some_of(&missing().audio), some_of(&missing().subtitles)), ("pt-BR".to_owned(), "de pt-BR".to_owned()));
    let fourth = episode(
        id,
        1,
        4,
        vec![video(&library, "T/4.mkv", &["en"], &["en"]), subtitle(&library, "T/4.de.srt", "de", false)],
    );
    store.save_episodes(&[fourth]).unwrap();
    assert_eq!(
        (some_of(&missing().audio), some_of(&missing().subtitles)),
        ("de pt-BR".to_owned(), "de pt-BR".to_owned())
    );
}
