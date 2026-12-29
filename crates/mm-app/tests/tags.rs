//! Tags written into MP3 files, all of them made here.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

#[path = "../../mm-probe/tests/common/audio.rs"]
mod audio;
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use audio::{flac, mp3};
use common::{Fixture, fixture, wait};
use mm_app::{Error, FileChangeKind, KeptBackups, Look, Recorded, Refusal, TagField, TagRun, TagWrites, WhyNot};
use mm_domain::ids::{AlbumId, ItemRef, LibraryId, TrackId};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::music::{Album, Track};
use serde_json::{Value, json};

const ALBUM: &str = "Foxes/[2003] Night";
const BOTH: [&str; 2] = ["Disc 1/01 Dawn.mp3", "Disc 2/01 Dusk.mp3"];

/// An album of two discs, whose tags name neither disc nor album artist, with the setting on.
fn night() -> (Fixture, LibraryId) {
    let fixture = fixture();
    for (disc, title) in [("1", "Dawn"), ("2", "Dusk")] {
        let album = format!("Night (Disc {disc})");
        song(&fixture, &format!("{ALBUM}/Disc {disc}/01 {title}.mp3"), title, &album, "1");
    }
    fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
    let library = fixture.add_library("Music", LibraryKind::Music);
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    (fixture, library)
}

fn song(fixture: &Fixture, path: &str, title: &str, album: &str, number: &str) {
    let tags = [("TITLE", title), ("ARTIST", "Foxes"), ("ALBUM", album), ("TRACKNUMBER", number), ("DATE", "2003")];
    fixture.write_bytes(&format!("Music/{path}"), &mp3(&tags, 20 + title.len()));
}

fn album(fixture: &Fixture, library: LibraryId) -> (Album, Vec<Track>) {
    let row = wait(fixture.app.albums(Some(library))).unwrap().remove(0);
    wait(fixture.app.album(row.id)).unwrap().unwrap()
}

fn look(fixture: &Fixture, album: AlbumId, tracks: Option<Vec<TrackId>>) -> mm_app::Result<TagWrites> {
    wait(fixture.app.preview_tags(album, tracks, Arc::default())).map(Option::unwrap)
}

fn content(fixture: &Fixture) -> BTreeMap<String, Vec<u8>> {
    fixture
        .files("Music")
        .into_iter()
        .map(|file| (file.clone(), fs::read(fixture.path("Music").join(file)).unwrap()))
        .collect()
}

fn runs(fixture: &Fixture, album: Option<AlbumId>) -> Vec<TagRun> {
    wait(fixture.app.tag_runs(album)).unwrap()
}

/// Writes the tags of the only album and gives what its files held before.
fn written(fixture: &Fixture, library: LibraryId) -> BTreeMap<String, Vec<u8>> {
    let before = content(fixture);
    let writes = look(fixture, album(fixture, library).0.id, None).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_tag_write(writes)), []);
    before
}

fn restore(fixture: &Fixture) -> Vec<(String, ErrorCode)> {
    fixture.finish(fixture.app.start_tag_restore(runs(fixture, None)[0].id))
}

/// As if the app had ended before it could record how the write or restore of the first file went.
fn forget_end(fixture: &Fixture) {
    let folder = fixture.path("data/tag-backups").join(runs(fixture, None)[0].id.0.to_string());
    let mut run: Value = serde_json::from_slice(&fs::read(folder.join("run.json")).unwrap()).unwrap();
    run["entries"][0]["state"] = json!("open");
    fs::write(folder.join("run.json"), run.to_string()).unwrap();
}

fn song_at(fixture: &Fixture, file: &str) -> PathBuf {
    fixture.path(&format!("Music/{ALBUM}/{file}"))
}

/// As a network drive leaves it, when it goes away between the two steps of the rename.
fn take_name(fixture: &Fixture) -> PathBuf {
    let copy = song_at(fixture, "Disc 1/.mm-write-x1.tmp");
    fs::rename(song_at(fixture, BOTH[0]), &copy).unwrap();
    copy
}

fn all_ended(fixture: &Fixture) {
    for job in fixture.app.jobs() {
        fixture.finish(job.progress.id);
    }
}

#[test]
fn what_the_preview_shows_is_written_and_comes_back() {
    let (fixture, library) = night();
    let (shown, tracks) = album(&fixture, library);
    let mut edited = shown.clone();
    edited.metadata.genres = vec!["Rock".to_owned(), "Folk".to_owned()];
    edited.locked.fields.insert(LockableField::Genres);
    fixture.store().save_albums(&[(edited, tracks.clone())]).unwrap();

    let writes = look(&fixture, shown.id, None).unwrap();
    assert!(writes.refused.is_empty() && writes.unchanged == 0, "{writes:?}");
    for (file, disc) in writes.files.iter().zip(["1", "2"]) {
        let changes = file.preview.changes.iter().map(|change| (change.field, change.old.as_deref(), &*change.new));
        let old = format!("Night (Disc {disc})");
        let expected = [
            (TagField::AlbumArtist, None, "Foxes"),
            (TagField::Album, Some(&*old), "Night"),
            (TagField::Disc, None, disc),
            (TagField::Genre, None, "Rock; Folk"),
        ];
        assert_eq!(changes.collect::<Vec<_>>(), expected);
    }

    let before = content(&fixture);
    fixture.app.take_records();
    let job = fixture.app.start_tag_write(writes);
    assert_eq!(fixture.finish(job), []);
    let after = content(&fixture);
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "nothing lies beside them");
    for (old, new) in before.values().zip(after.values()) {
        let sound = old.windows(4).position(|bytes| bytes == [0xff, 0xfb, 0x90, 0x00]).unwrap();
        assert!(old != new && new.ends_with(&old[sound..]));
    }
    let records = fixture.app.take_records().into_iter();
    let mut ended = records.filter_map(|record| if let Recorded::Job(job) = record.what { Some(job) } else { None });
    let files = ended.find(|job| job.status.progress.kind == JobKind::WriteTags).unwrap().files.list;
    assert_eq!(
        files.iter().map(|file| file.path.clone()).collect::<Vec<_>>(),
        BOTH.map(|file| song_at(&fixture, file))
    );
    assert!(files.iter().all(|file| file.kind == FileChangeKind::Tags));

    // The library has read them again, and nothing is left to do.
    let (now, now_tracks) = album(&fixture, library);
    assert_eq!((now.id, now.locked.fields.contains(&LockableField::Genres)), (shown.id, true));
    assert_eq!(now_tracks.iter().map(|track| track.id).collect::<Vec<_>>(), [tracks[0].id, tracks[1].id]);
    assert_eq!(now_tracks[1].tags.disc, Some(2));
    assert_eq!(now_tracks[1].tags.genres, ["Rock", "Folk"]);
    assert_eq!(now.tag_problems, []);
    let known = fixture.store().known_files(library).unwrap();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    assert_eq!(fixture.store().known_files(library).unwrap(), known);
    assert!(!fixture.app.jobs().iter().max_by_key(|job| job.progress.id).unwrap().has_news);
    let again = look(&fixture, shown.id, None).unwrap();
    assert!(again.files.is_empty() && again.unchanged == 2);

    // Taking them back needs no setting.
    fixture.change_all_settings(|settings| settings.write_mp3_tags = false);
    let run = runs(&fixture, Some(shown.id)).remove(0);
    assert_eq!((run.files, run.restored, run.unfinished, &*run.title), (2, 0, 0, "Night"));
    assert_eq!(restore(&fixture), []);
    assert_eq!(content(&fixture), before);
    assert_eq!(runs(&fixture, Some(shown.id))[0].restored, 2);
    assert_eq!(album(&fixture, library).1[1].tags, tracks[1].tags);
}

#[test]
fn without_the_setting_nothing_reaches_a_file() {
    let (fixture, library) = night();
    let id = album(&fixture, library).0.id;
    let writes = look(&fixture, id, None).unwrap();
    let before = content(&fixture);
    fixture.change_all_settings(|settings| settings.write_mp3_tags = false);
    assert!(matches!(look(&fixture, id, None), Err(Error::File(ErrorCode::TagsNotAllowed))));
    // One that was asked for before.
    let job = fixture.app.start_tag_write(writes);
    assert_eq!(fixture.finish(job), [(String::new(), ErrorCode::TagsNotAllowed)]);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert!(fixture.app.retry_of(job).is_none());
    assert_eq!(content(&fixture), before);
    assert!(!fixture.path("data/tag-backups").exists());
}

#[test]
fn one_file_that_stays_does_not_stop_the_others() {
    let fixture = fixture();
    let old = b"ID3\x02\x00\x00\x00\x00\x00\x00";
    let bare = mp3(&[], 40);
    fixture.write_bytes(&format!("Music/{ALBUM}/01 Old.mp3"), &[old, &bare[10..]].concat());
    fixture.write_bytes(&format!("Music/{ALBUM}/02 Clear.flac"), &flac(&[("ALBUM", "Night")], 60));
    song(&fixture, &format!("{ALBUM}/03 Dawn.mp3"), "Dawn", "Night", "3");
    song(&fixture, &format!("{ALBUM}/04 Dusk.mp3"), "Dusk", "Night", "4");
    fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    let (album, tracks) = album(&fixture, library);

    let writes = look(&fixture, album.id, None).unwrap();
    let name = |path: &PathBuf| path.file_name().unwrap().to_str().unwrap().to_owned();
    let mut refused: Vec<_> = writes.refused.iter().map(|(path, why)| (name(path), *why)).collect();
    refused.sort_by(|a, b| a.0.cmp(&b.0));
    let expected =
        [("01 Old.mp3".to_owned(), WhyNot::Refused(Refusal::Version)), ("02 Clear.flac".to_owned(), WhyNot::NoMp3)];
    assert_eq!(refused, expected);
    let dusk = tracks.iter().find(|track| track.title == "Dusk").unwrap().id;
    let picked = look(&fixture, album.id, Some(vec![dusk])).unwrap();
    assert_eq!(picked.files.iter().map(|file| name(&file.path)).collect::<Vec<_>>(), ["04 Dusk.mp3"]);
    assert_eq!(picked.refused, []);

    // Another program was faster.
    let mut before = content(&fixture);
    let dawn = format!("{ALBUM}/03 Dawn.mp3");
    let other = mp3(&[("TITLE", "Mine")], 24);
    fixture.write_bytes(&format!("Music/{dawn}"), &other);
    let errors = fixture.finish(fixture.app.start_tag_write(writes));
    assert_eq!(errors, [(dawn.clone(), ErrorCode::Changed)]);
    before.insert(dawn, other);
    let after = content(&fixture);
    let changed: Vec<_> = before.iter().filter(|(file, old)| after[*file] != **old).map(|(file, _)| file).collect();
    assert_eq!(changed, [&format!("{ALBUM}/04 Dusk.mp3")]);
    assert_eq!(runs(&fixture, None)[0].files, 1);
}

#[test]
fn a_look_that_is_cancelled_gives_nothing() {
    let (fixture, library) = night();
    let id = album(&fixture, library).0.id;
    assert!(wait(fixture.app.preview_tags(id, None, Arc::new(AtomicBool::new(true)))).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn a_folder_that_takes_no_file_changes_nothing_and_leaves_no_run() {
    use std::os::unix::fs::PermissionsExt as _;
    let (fixture, library) = night();
    let writes = look(&fixture, album(&fixture, library).0.id, None).unwrap();
    let before = content(&fixture);
    let folders = ["Disc 1", "Disc 2"].map(|disc| song_at(&fixture, disc));
    let set =
        |mode| folders.iter().for_each(|folder| fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap());
    set(0o555);
    let errors = fixture.finish(fixture.app.start_tag_write(writes));
    set(0o755);
    assert_eq!(errors.iter().map(|error| error.1).collect::<Vec<_>>(), [ErrorCode::PermissionDenied; 2]);
    assert_eq!(content(&fixture), before);
    assert_eq!(runs(&fixture, None), []);
}

#[test]
fn a_cancelled_job_ends_between_two_files_and_can_be_taken_back() {
    let fixture = fixture();
    for number in 1..=60 {
        song(&fixture, &format!("{ALBUM}/{number:02} Song {number}.mp3"), &format!("Song {number}"), "Night", "0");
    }
    fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    let before = content(&fixture);
    let job = fixture.app.start_tag_write(look(&fixture, album(&fixture, library).0.id, None).unwrap());
    while runs(&fixture, None).is_empty() {
        std::thread::yield_now();
    }
    fixture.app.cancel_job(job);
    assert_eq!(fixture.end_of(job), JobState::Cancelled);
    assert_eq!(fixture.finish(job), []);
    let after = content(&fixture);
    assert!(before.keys().eq(after.keys()));
    let changed = before.iter().filter(|(file, old)| after[*file] != **old).count();
    assert!(changed < 60);
    assert_eq!(runs(&fixture, None).first().map_or(0, |run| run.files), changed);
    assert_eq!(album(&fixture, library).1.iter().filter(|track| track.tags.album_artist.is_some()).count(), changed);
    if changed > 0 {
        assert_eq!(restore(&fixture), []);
        assert_eq!(content(&fixture), before);
    }
}

#[test]
fn a_song_that_lost_its_name_gets_it_back_at_the_next_start() {
    let (fixture, library) = night();
    let before = written(&fixture, library);
    let after = content(&fixture);
    // Written, but nobody recorded it.
    forget_end(&fixture);
    assert_eq!(runs(&fixture, None)[0].unfinished, 1);
    let fixture = fixture.reopen();
    all_ended(&fixture);
    assert_eq!(runs(&fixture, None)[0].unfinished, 0);
    assert_eq!(content(&fixture), after);

    forget_end(&fixture);
    let copy = take_name(&fixture);
    let fixture = fixture.reopen();
    all_ended(&fixture);
    assert_eq!((runs(&fixture, None)[0].unfinished, copy.exists()), (0, false));
    assert_eq!(content(&fixture), after);
    assert!(album(&fixture, library).1.iter().all(|track| !track.files[0].missing));
    assert_eq!(restore(&fixture), []);
    assert_eq!(content(&fixture), before);
}

#[test]
fn a_drive_that_is_away_at_the_start_is_waited_for() {
    let (fixture, library) = night();
    written(&fixture, library);
    let after = content(&fixture);
    forget_end(&fixture);
    let copy = take_name(&fixture);
    let (music, away) = (fixture.path("Music"), fixture.path("Away"));
    fs::rename(&music, &away).unwrap();
    // The folder it was mounted at.
    fs::create_dir(&music).unwrap();
    let fixture = fixture.reopen();
    all_ended(&fixture);
    assert_eq!(runs(&fixture, None)[0].unfinished, 1);
    assert!(fixture.app.jobs().iter().all(|job| job.progress.error_count == 0));
    // An unfinished song is worth more than some space.
    assert_eq!(wait(fixture.app.remove_tag_backups()).unwrap(), KeptBackups { needed: 1, unreadable: 0 });

    fs::remove_dir(&music).unwrap();
    fs::rename(&away, &music).unwrap();
    // A scan of something else in the library helps as well.
    let folder = mm_app::ScanFolder { path: song_at(&fixture, "Disc 2"), is_loose: false };
    fixture.finish(fixture.app.start_folder_scan(library, vec![folder]));
    assert!(!copy.exists());
    assert_eq!(content(&fixture), after);
    assert_eq!(runs(&fixture, None)[0].unfinished, 0);
    assert!(album(&fixture, library).1.iter().all(|track| !track.files[0].missing));
}

#[test]
fn a_song_that_is_nowhere_is_told_once_and_still_looked_for() {
    let (fixture, library) = night();
    written(&fixture, library);
    let after = content(&fixture);
    forget_end(&fixture);
    let copy = take_name(&fixture);
    let hidden = fixture.path("hidden");
    fs::rename(&copy, &hidden).unwrap();
    let errors = |fixture: &Fixture| -> Vec<_> {
        all_ended(fixture);
        fixture
            .app
            .jobs()
            .iter()
            .flat_map(|job| fixture.app.job_errors(job.progress.id))
            .map(|error| error.code)
            .collect()
    };
    let fixture = fixture.reopen();
    assert_eq!(errors(&fixture), [ErrorCode::NotFound]);
    assert!(fixture.app.jobs().iter().any(|job| job.progress.kind == JobKind::RestoreTags && !job.is_quiet));
    let fixture = fixture.reopen();
    assert_eq!(errors(&fixture), []);
    assert_eq!(runs(&fixture, None)[0].unfinished, 1);
    fs::rename(&hidden, &copy).unwrap();
    let fixture = fixture.reopen();
    assert_eq!(errors(&fixture), []);
    assert_eq!(content(&fixture), after);
}

#[test]
fn old_tags_find_their_file_after_a_rename_and_leave_a_newer_one_alone() {
    let (fixture, library) = night();
    let before = written(&fixture, library);
    // Perhaps the only copy of a song: it stays, too.
    fs::write(song_at(&fixture, "Disc 1/.mm-write-x1.tmp"), "song").unwrap();
    let plan = wait(fixture.app.preview_rename(library, vec![ItemRef::Album(album(&fixture, library).0.id)])).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let (moved, tracks) = album(&fixture, library);
    assert_ne!(moved.folder, PathBuf::from(ALBUM));
    let place = |index: usize| fixture.path("Music").join(&tracks[index].files[0].path);
    assert!(place(0).with_file_name(".mm-write-x1.tmp").exists());

    let newer = mp3(&[("TITLE", "Mine")], 24);
    fs::write(place(1), &newer).unwrap();
    assert_eq!(restore(&fixture), [(format!("{ALBUM}/{}", BOTH[1]), ErrorCode::Changed)]);
    assert_eq!(fs::read(place(0)).unwrap(), before[&format!("{ALBUM}/{}", BOTH[0])]);
    assert_eq!(fs::read(place(1)).unwrap(), newer);
    assert_eq!(runs(&fixture, None)[0].restored, 1);
}

#[test]
fn old_tags_do_not_depend_on_the_ids_of_the_library() {
    let (fixture, library) = night();
    let (mut shown, tracks) = album(&fixture, library);
    shown.metadata.year = Some(1999);
    fixture.store().save_albums(&[(shown, tracks)]).unwrap();
    let before = written(&fixture, library);
    wait(fixture.app.remove_library(library)).unwrap();
    assert_eq!(restore(&fixture), BOTH.map(|file| (format!("{ALBUM}/{file}"), ErrorCode::NotFound)), "not our folder");
    song(&fixture, "Bears/Honey/01 Bee.mp3", "Bee", "Honey", "1");
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    let row = |title: &str| {
        wait(fixture.app.albums(Some(library))).unwrap().into_iter().find(|album| album.title == title).unwrap().id
    };
    assert_eq!(runs(&fixture, Some(row("Night"))).len(), 1);
    assert_eq!(restore(&fixture), []);
    all_ended(&fixture);
    let (night, _) = wait(fixture.app.album(row("Night"))).unwrap().unwrap();
    assert_eq!(night.metadata.year, Some(1999), "the library keeps what it shows, also as another album");
    let mut after = content(&fixture);
    after.remove("Bears/Honey/01 Bee.mp3").unwrap();
    assert_eq!(after, before);
}

#[test]
fn saved_tags_stay_until_they_are_removed() {
    let (fixture, library) = night();
    written(&fixture, library);
    assert!(wait(fixture.app.tag_backup_size()).unwrap() > 0);
    let after = content(&fixture);
    assert_eq!(wait(fixture.app.remove_tag_backups()).unwrap(), KeptBackups::default());
    assert_eq!(wait(fixture.app.tag_backup_size()).unwrap(), 0);
    assert_eq!(runs(&fixture, None), []);
    assert_eq!(content(&fixture), after);
}

#[test]
fn nothing_deletes_the_copy_of_a_song() {
    let (fixture, library) = night();
    let copy = song_at(&fixture, "Disc 1/.mm-write-x1.tmp");
    let alone = fixture.path("Music/Foxes/Gone/.mm-write-x2.tmp");
    fs::create_dir_all(alone.parent().unwrap()).unwrap();
    fs::write(&copy, "song").unwrap();
    fs::write(&alone, "song").unwrap();
    fixture.scan(library);
    let later = std::time::SystemTime::now() + std::time::Duration::from_hours(100);
    let found = wait(fixture.app.find_leftovers(vec![library], Look::at(later))).unwrap().unwrap();
    assert!(found.found.is_empty(), "{found:?}");
    written(&fixture, library);
    restore(&fixture);
    assert!(copy.exists() && alone.exists());
}

#[test]
fn a_restore_changes_the_files_and_not_the_library() {
    let (fixture, library) = night();
    let set = |title: &str, year, genre: &str| {
        let (mut shown, tracks) = album(&fixture, library);
        // Matched or edited, and nothing is locked.
        (shown.metadata.title, shown.metadata.year) = (title.to_owned(), Some(year));
        shown.metadata.genres = vec![genre.to_owned()];
        fixture.store().save_albums(&[(shown, tracks)]).unwrap();
    };
    let values = || {
        let (album, tracks) = album(&fixture, library);
        let tracks = tracks.into_iter().map(|track| (track.id, track.disc, track.number, track.title));
        (album.metadata, album.artist_id, album.locked, tracks.collect::<Vec<_>>())
    };
    let problems = album(&fixture, library).0.tag_problems;
    set("Night Songs", 1999, "Rock");
    let matched = values();
    let before = written(&fixture, library);
    all_ended(&fixture);
    assert_eq!(values(), matched);
    assert_eq!(restore(&fixture), []);
    all_ended(&fixture);
    assert_eq!(values(), matched);
    let is_as_before = content(&fixture) == before;
    assert!(is_as_before);
    assert_eq!(album(&fixture, library).0.tag_problems, problems, "those are of the tags");

    // Changed since the write.
    written(&fixture, library);
    set("Night Tales", 2001, "Folk");
    let edited = values();
    assert_eq!(restore(&fixture), []);
    all_ended(&fixture);
    assert_eq!(values(), edited);
    // Nor by a later scan, or after a crash that came before the end was recorded.
    forget_end(&fixture);
    let fixture = fixture.reopen();
    all_ended(&fixture);
    fixture.scan(library);
    let (now, _) = album(&fixture, library);
    assert_eq!((&*now.metadata.title, now.metadata.year), ("Night Tales", Some(2001)));
}

/// What would be written: the file name, the field and the new value.
fn offered(fixture: &Fixture, library: LibraryId) -> Vec<(String, TagField, String)> {
    let writes = look(fixture, album(fixture, library).0.id, None).unwrap();
    let changes = writes.files.iter().flat_map(|file| {
        let name = file.path.file_name().unwrap().to_str().unwrap().to_owned();
        file.preview.changes.iter().map(move |change| (name.clone(), change.field, change.new.clone()))
    });
    changes.collect()
}

#[test]
fn a_compilation_keeps_the_values_of_each_song() {
    let fixture = fixture();
    let songs = [("1", "Foxes", "1981", "Rock"), ("2", "Bears", "1994", "Jazz"), ("3", "Wolves", "2003", "Pop")];
    for (number, artist, year, genre) in songs {
        let tags = [
            ("TITLE", artist),
            ("ARTIST", artist),
            ("ALBUM", "Mix"),
            ("TRACKNUMBER", number),
            ("DISCNUMBER", "1"),
            ("DATE", year),
            ("GENRE", genre),
        ];
        fixture.write_bytes(&format!("Music/Mix/{number}.mp3"), &mp3(&tags, 40));
    }
    fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    let various = |file: &str| (file.to_owned(), TagField::AlbumArtist, "Various Artists".to_owned());
    assert_eq!(offered(&fixture, library), ["1.mp3", "2.mp3", "3.mp3"].map(various));

    // A match counts for all, also for the rest when only one was written.
    let (mut matched, tracks) = album(&fixture, library);
    matched.metadata.year = Some(1994);
    matched.metadata.genres = vec!["Folk".to_owned()];
    let (id, first) = (matched.id, tracks[0].id);
    fixture.store().save_albums(&[(matched, tracks)]).unwrap();
    assert_eq!(offered(&fixture, library).len(), 3 + 2 + 3);
    let one = look(&fixture, id, Some(vec![first])).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_tag_write(one)), []);
    let year = |file: &str| (file.to_owned(), TagField::Year, "1994".to_owned());
    let genre = |file: &str| (file.to_owned(), TagField::Genre, "Folk".to_owned());
    let rest = [various("2.mp3"), genre("2.mp3"), various("3.mp3"), year("3.mp3"), genre("3.mp3")];
    assert_eq!(offered(&fixture, library), rest);
}

#[test]
fn a_song_without_a_value_gets_the_one_that_all_others_have() {
    let offers = |songs: &[(&str, &str, &str)]| {
        let fixture = fixture();
        for (number, year, genre) in songs {
            let mut tags =
                vec![("TITLE", "Song"), ("ALBUM", "Night"), ("ALBUMARTIST", "Foxes"), ("TRACKNUMBER", *number)];
            tags.extend([("DATE", *year), ("GENRE", *genre)].into_iter().filter(|(_, value)| !value.is_empty()));
            fixture.write_bytes(&format!("Music/Night/{number}.mp3"), &mp3(&tags, 40));
        }
        fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
        let library = fixture.add_library("Music", LibraryKind::Music);
        fixture.scan(library);
        offered(&fixture, library)
    };
    let (year, genre) = ((TagField::Year, "2003"), (TagField::Genre, "Rock"));
    let of = |file: &str, (field, value): (TagField, &str)| (file.to_owned(), field, value.to_owned());
    let same = [("1", "2003", "Rock"), ("2", "2003", "Rock"), ("3", "", "")];
    assert_eq!(offers(&same), [of("3.mp3", year), of("3.mp3", genre)]);
    // Nobody knows which one it should be.
    assert_eq!(offers(&[("1", "2003", "Rock"), ("2", "2003", "Rock"), ("3", "", ""), ("4", "1900", "Jazz")]), []);
}

#[test]
fn a_song_of_another_album_keeps_its_album_and_album_artist() {
    let fixture = fixture();
    for (number, album, artist) in [("1", "Night", "Foxes"), ("2", "Night", "Foxes"), ("3", "Honey", "Bears")] {
        let tags = [("TITLE", "Song"), ("ALBUM", album), ("ALBUMARTIST", artist), ("TRACKNUMBER", number)];
        fixture.write_bytes(&format!("Music/Night/{number}.mp3"), &mp3(&tags, 40));
    }
    fixture.write_bytes("Music/Night/4.mp3", &mp3(&[("TITLE", "Song"), ("TRACKNUMBER", "4")], 40));
    fixture.change_all_settings(|settings| settings.write_mp3_tags = true);
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    assert_eq!(offered(&fixture, library), []);
}

#[test]
fn only_a_record_with_old_tags_that_nobody_can_read_stays() {
    let (fixture, library) = night();
    written(&fixture, library);
    let folder = fixture.path("data/tag-backups");
    let run = folder.join(runs(&fixture, None)[0].id.0.to_string());
    fs::write(run.join("run.json"), "{").unwrap();
    fs::create_dir(folder.join("5")).unwrap();
    assert_eq!(wait(fixture.app.remove_tag_backups()).unwrap(), KeptBackups { needed: 0, unreadable: 1 });
    assert!(run.join("0.tags").exists() && !folder.join("5").exists());
}

#[test]
fn a_copy_that_a_crash_left_beside_its_song_is_told_and_stays() {
    let (fixture, library) = night();
    written(&fixture, library);
    forget_end(&fixture);
    let copy = song_at(&fixture, "Disc 1/.mm-write-x1.tmp");
    fs::copy(song_at(&fixture, BOTH[0]), &copy).unwrap();
    let fixture = fixture.reopen();
    all_ended(&fixture);
    let errors = |fixture: &Fixture| -> Vec<_> {
        let jobs = fixture.app.jobs().into_iter();
        jobs.flat_map(|job| fixture.app.job_errors(job.progress.id)).map(|error| (error.label, error.code)).collect()
    };
    assert_eq!(errors(&fixture), [(copy.display().to_string(), ErrorCode::CopyBeside)]);
    assert!(copy.exists() && runs(&fixture, None)[0].unfinished == 0);
    let fixture = fixture.reopen();
    all_ended(&fixture);
    assert_eq!(errors(&fixture), [], "once");
}
