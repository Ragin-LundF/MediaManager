//! Named rename profiles, and the unwanted files a rename moves to the Trash.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, fixture, wait};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::profile::{RenameProfile, RenameTemplates};
use mm_domain::rename::{RenameOperation, RenamePlan, RenameRunState};

/// The library `Media` with a list of unwanted files and plain names.
fn scanned(kind: LibraryKind, files: &[&str], unwanted: &[&str]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    let mut settings = wait(fixture.app.settings()).unwrap();
    let templates = &mut settings.default_profile.templates;
    "${title} (${year})".clone_into(&mut templates.movie_file);
    templates.unwanted_files = unwanted.iter().map(|&pattern| pattern.to_owned()).collect();
    wait(fixture.app.save_settings(settings)).unwrap();
    for path in files {
        fixture.write(&format!("Media/{path}"), path);
    }
    let library = fixture.add_library("Media", kind);
    fixture.scan(library);
    (fixture, library)
}

fn all(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    let movies = fixture.movies(library).into_iter().map(|movie| ItemRef::Movie(movie.id));
    let shows = wait(fixture.app.shows(Some(library))).unwrap().into_iter().map(|show| ItemRef::Show(show.id));
    movies.chain(shows).collect()
}

fn preview(fixture: &Fixture, library: LibraryId) -> RenamePlan {
    wait(fixture.app.preview_rename(library, all(fixture, library))).unwrap()
}

fn trashed(plan: &RenamePlan) -> Vec<&str> {
    let operations = plan.items.iter().flat_map(|item| &item.operations);
    let paths = operations.filter_map(|operation| match operation {
        RenameOperation::Trash { path, .. } => path.to_str(),
        _ => None,
    });
    paths.collect()
}

#[test]
fn unwanted_files_go_to_the_trash_and_an_undo_says_so() {
    let files = [
        "heat.1995/Heat.mkv",
        "heat.1995/heat.txt",
        "heat.1995/RARBG.txt",
        "heat.1995/Proof/proof.txt",
        "heat.1995/notes.md",
    ];
    let (fixture, library) = scanned(LibraryKind::Movies, &files, &["*.TXT"]);
    let plan = preview(&fixture, library);
    assert_eq!(
        trashed(&plan),
        ["heat (1995)/Proof/proof.txt", "heat (1995)/RARBG.txt", "heat (1995)/heat (1995).txt"],
        "{plan:?}"
    );
    assert_eq!(fixture.files("Media").len(), files.len(), "a preview changes nothing");

    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);

    assert_eq!(fixture.files("Media"), ["heat (1995)/heat (1995).mkv", "heat (1995)/notes.md"]);
    assert!(!fixture.path("Media/heat (1995)/Proof").exists());
    assert_eq!(fixture.world.trash(), ["RARBG.txt", "heat (1995).txt", "proof.txt"]);
    let paths = fixture.movie(library, "heat").files.into_iter().map(|file| file.path);
    assert!(paths.clone().all(|path| !path.to_str().unwrap().ends_with("txt")), "{:?}", paths.collect::<Vec<_>>());
    let run = wait(fixture.app.rename_runs()).unwrap().remove(0);
    assert_eq!((run.state, run.trash_count), (RenameRunState::Finished, 3));

    let errors = fixture.finish(fixture.app.undo_rename(run.id));

    assert_eq!(errors, [("proof.txt, RARBG.txt, heat (1995).txt".to_owned(), ErrorCode::InTrash)]);
    assert_eq!(fixture.files("Media"), ["heat.1995/Heat.mkv", "heat.1995/notes.md"]);
    assert!(fixture.path("Media/heat.1995/Proof").exists());
    let run = wait(fixture.app.rename_runs()).unwrap().remove(0);
    assert_eq!((run.state, run.trash_count), (RenameRunState::Undone, 3));
}

#[test]
fn a_file_the_user_put_back_is_not_called_trashed() {
    let (fixture, library) = scanned(LibraryKind::Movies, &["heat.1995/heat.mkv", "heat.1995/a.txt"], &["a.txt"]);
    let plan = preview(&fixture, library);
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    fixture.write("Media/heat (1995)/a.txt", "heat.1995/a.txt");
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Media"), ["heat.1995/a.txt", "heat.1995/heat.mkv"]);
}

#[test]
fn nothing_the_app_or_the_user_needs_is_unwanted() {
    let files = [
        "Heat (1995)/Heat (1995).mkv",
        "Heat (1995)/Heat (1995).de.srt",
        "Heat (1995)/Heat (1995).nfo",
        "Heat (1995)/poster.jpg",
        "Heat (1995)/unknown.png",
        "Heat (1995)/.hidden",
        "Heat (1995)/junk.url",
        "Heat (1995)/New Film/film.mkv",
        "Heat (1995)/New Film/film.url",
        "Heat (1995)/kept/.nomedia",
        "Heat (1995)/kept/mine.url",
        "Heat (1995)/@eaDir/thumb.url",
        "Up (2009)/VIDEO_TS/VIDEO_TS.IFO",
        "Up (2009)/VIDEO_TS/VTS_01_1.VOB",
        "Up (2009)/VIDEO_TS/disc.url",
        "ran (1985).mkv",
        "loose.url",
    ];
    let (fixture, library) = scanned(LibraryKind::Movies, &files[..6], &["*"]);
    for path in &files[6..] {
        fixture.write(&format!("Media/{path}"), path);
    }
    fixture.write("Elsewhere/outside.url", "x");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(fixture.path("Elsewhere"), fixture.path("Media/Heat (1995)/link")).unwrap();
        std::os::unix::fs::symlink(fixture.path("Elsewhere/outside.url"), fixture.path("Media/Heat (1995)/l.url"))
            .unwrap();
    }
    let heat = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let plan = wait(fixture.app.preview_rename(library, vec![heat])).unwrap();
    assert_eq!(trashed(&plan), ["Heat (1995)/junk.url"]);

    // The scan finds a film inside of the folder: it is not Heat's alone then.
    fixture.scan(library);
    assert_eq!(trashed(&preview(&fixture, library)), ["Heat (1995)/New Film/New Film.url"]);
}

#[test]
fn a_file_that_changed_or_that_the_trash_refuses_stays() {
    let files = ["heat.1995/heat.mkv", "heat.1995/a.txt", "up.2009/up.mkv", "up.2009/b.txt"];
    let (fixture, library) = scanned(LibraryKind::Movies, &files, &["*.txt"]);
    let plan = preview(&fixture, library);
    fixture.write("Media/heat.1995/a.txt", "now it holds something");
    fixture.world.fill_trash();

    let mut errors = fixture.finish(fixture.app.start_rename(library, plan));

    errors.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(errors, [("heat".to_owned(), ErrorCode::Changed), ("up".to_owned(), ErrorCode::NotTrashed)]);
    assert_eq!(
        fixture.files("Media"),
        ["heat.1995/a.txt", "heat.1995/heat.mkv", "up (2009)/b.txt", "up (2009)/up (2009).mkv"]
    );
    let run = wait(fixture.app.rename_runs()).unwrap().remove(0);
    assert_eq!(run.trash_count, 0);
    assert_eq!(fixture.finish(fixture.app.undo_rename(run.id)), []);
    assert_eq!(fixture.files("Media"), ["heat.1995/a.txt", "heat.1995/heat.mkv", "up.2009/b.txt", "up.2009/up.mkv"]);
}

#[test]
fn a_show_is_only_cleaned_as_a_whole() {
    let files =
        ["dark.2017/s1/dark.s01e01.mkv", "dark.2017/s1/dark.s01e02.mkv", "dark.2017/s1/a.txt", "dark.2017/b.txt"];
    let (fixture, library) = scanned(LibraryKind::Tv, &files, &["*.txt"]);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let episode = fixture.store().episodes(show).unwrap()[0].id;
    let plan = wait(fixture.app.preview_rename(library, vec![ItemRef::Episode(episode)])).unwrap();
    assert_eq!(trashed(&plan), [""; 0]);

    let plan = preview(&fixture, library);
    assert_eq!(trashed(&plan).len(), 2, "{plan:?}");
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let files = fixture.files("Media");
    assert!(files.len() == 2 && files.iter().all(|path| path.starts_with("dark (2017)/Season 01/")), "{files:?}");
    assert_eq!(fixture.world.trash(), ["a.txt", "b.txt"]);
}

#[test]
fn a_library_uses_the_rename_profile_it_chose() {
    let (fixture, library) = scanned(LibraryKind::Movies, &["heat.1995/heat.mkv"], &[]);
    let mut settings = wait(fixture.app.settings()).unwrap();
    let templates =
        RenameTemplates { movie_folder: "${year}".to_owned(), ..settings.default_profile.templates.clone() };
    settings.rename_profiles.push(RenameProfile { id: 7, name: "By year".to_owned(), templates });
    wait(fixture.app.save_settings(settings.clone())).unwrap();
    let target = || {
        let mut operations = preview(&fixture, library).items.remove(0).operations.into_iter();
        operations.find_map(|operation| match operation {
            RenameOperation::Move { to, .. } => Some(to.to_str().unwrap().to_owned()),
            _ => None,
        })
    };
    assert_eq!(target().as_deref(), Some("heat (1995)"), "nothing changes before a library chooses it");

    let mut chosen = wait(fixture.app.libraries()).unwrap().remove(0);
    chosen.rename_profile = Some(7);
    wait(fixture.app.save_library(chosen)).unwrap();
    assert_eq!(wait(fixture.app.libraries()).unwrap()[0].rename_profile, Some(7));
    assert_eq!(target().as_deref(), Some("1995"));

    settings.rename_profiles.clear();
    wait(fixture.app.save_settings(settings)).unwrap();
    assert_eq!(target().as_deref(), Some("heat (1995)"), "a deleted profile leaves the templates of the rules");
}

/// What a plan with the pattern `*` would trash of `more`, which nobody scanned, beside what was scanned.
fn doomed(scanned_files: &[&str], more: &[&str]) -> Vec<String> {
    let (fixture, library) = scanned(LibraryKind::Movies, scanned_files, &["*"]);
    for path in more {
        fixture.write(&format!("Media/{path}"), path);
    }
    trashed(&preview(&fixture, library)).into_iter().map(str::to_owned).collect()
}

#[test]
fn no_type_a_media_server_may_use_is_unwanted() {
    let types = [
        "idx", "sup", "mks", "ttml", "dfxp", "sbv", "stl", "lrc", "opus", "eac3", "ec3", "wv", "mp2", "dsf", "tak",
        "avif", "heic", "tif", "tiff", "jxl", "jfif", "bif", "edl", "mpls", "bup", "clpi", "inf", "m3u",
    ];
    let movie = |name: &str, file: &str| format!("{name} (2000)/{file}");
    let films: Vec<String> = types.iter().map(|name| movie(name, "film.mkv")).collect();
    let known: Vec<String> = types.iter().map(|name| movie(name, &format!("film.{name}"))).collect();
    let more: Vec<String> = types.iter().map(|name| movie(name, &format!("other.{}", name.to_uppercase()))).collect();
    let text = |files: &[String]| files.iter().map(|file| file.clone().leak() as &str).collect::<Vec<_>>();
    let scanned_files = [text(&films), text(&known)].concat();
    assert_eq!(doomed(&scanned_files, &text(&more)), [""; 0]);

    // These can be films the scan does not know.
    let types = ["ogv", "f4v", "wtv", "m2t", "tp", "trp", "3g2", "mxf", "vc1", "hevc", "001"];
    let films: Vec<String> = types.iter().map(|name| movie(name, "film.mkv")).collect();
    let more = types.iter().flat_map(|name| [movie(name, &format!("new.{name}")), movie(name, "a.txt")]);
    assert_eq!(doomed(&text(&films), &text(&more.collect::<Vec<_>>())), [""; 0]);

    let junk = ["Heat (1995)/a.exe", "Heat (1995)/a.txt", "Heat (1995)/a.url"];
    assert_eq!(doomed(&["Heat (1995)/Heat (1995).mkv"], &junk), junk);
}

#[test]
fn a_disc_and_what_lies_beside_it_stay() {
    let disc = ["Heat (1995)/BDMV/index.bdmv", "Heat (1995)/BDMV/STREAM/00001.m2ts"];
    let beside = [
        "Heat (1995)/AACS/Unit_Key_RO.txt",
        "Heat (1995)/ANY!/disc.txt",
        "Heat (1995)/BDMV/a.txt",
        "Heat (1995)/CERTIFICATE/id.txt",
        "Heat (1995)/disc.inf",
        "Heat (1995)/read me.txt",
    ];
    assert_eq!(doomed(&disc, &beside), ["Heat (1995)/read me.txt"]);
    let parts = ["Heat (1995)/CD1/VIDEO_TS/VIDEO_TS.IFO", "Heat (1995)/CD2/VIDEO_TS/VIDEO_TS.IFO"];
    assert_eq!(doomed(&parts, &["Heat (1995)/CD1/AUDIO_TS/a.txt", "Heat (1995)/Scans/a.txt"]), [""; 0]);
    let loose = ["Heat (1995)/VTS_01_1.VOB", "Heat (1995)/VTS_01_0.BUP"];
    assert_eq!(doomed(&loose, &["Heat (1995)/a.txt"]), [""; 0]);
}

#[test]
fn a_folder_with_a_film_or_disc_somewhere_below_stays() {
    let heat = ["Heat (1995)/Heat (1995).mkv"];
    for film in ["New Film/BDMV/index.bdmv", "New Film/CD1/two.avi", "New Film/a/b/c.ogv", "New Film/VIDEO_TS/x"] {
        let film = format!("Heat (1995)/{film}");
        let more = [&*film, "Heat (1995)/New Film/read me.txt", "Heat (1995)/Proof/a.txt"];
        assert_eq!(doomed(&heat, &more), ["Heat (1995)/Proof/a.txt"], "{film}");
    }
}
