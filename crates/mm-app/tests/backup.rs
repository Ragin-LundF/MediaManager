//! Backups: what is in them, and that a restore happens as a whole or not at all.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]
#![cfg(unix)]

mod common;

use std::fs;
use std::path::PathBuf;

use common::{Fixture, fixture, movies_in, wait};
use mm_app::{App, BackupFacts, Error, LOOKS_FILE, Restored, Secret, restore_damaged};
use mm_domain::commands::UserCommand;
use mm_domain::profile::MediaServer;
use mm_domain::servers::ServerConnection;
use mm_domain::settings::Settings;

fn change(fixture: &Fixture, change: impl FnOnce(&mut Settings)) {
    let mut settings = wait(fixture.app.settings()).unwrap();
    change(&mut settings);
    wait(fixture.app.save_settings(settings)).unwrap();
}

fn server(address: &str) -> ServerConnection {
    ServerConnection { address: address.to_owned(), ..ServerConnection::default() }
}

fn files_in_data(fixture: &Fixture, folder: &str) -> usize {
    fs::read_dir(fixture.path("data").join(folder)).map_or(0, Iterator::count)
}

/// Library, settings and looks, as a user sees them.
fn state(fixture: &Fixture) -> String {
    let libraries = wait(fixture.app.libraries()).unwrap();
    let movies = wait(fixture.app.movies(None)).unwrap();
    let looks = fs::read_to_string(fixture.path("data").join(LOOKS_FILE)).unwrap_or_default();
    format!("{libraries:?}{movies:?}{:?}{looks}", wait(fixture.app.settings()).unwrap())
}

#[test]
fn a_restored_backup_brings_everything_back() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "a")]);
    fixture.write(&format!("data/{LOOKS_FILE}"), "{\"views\":1}");
    for secret in [Secret::Subtitles, Secret::SubtitleAccount, Secret::Server(MediaServer::Plex)] {
        wait(fixture.app.set_api_key(secret, "a secret".to_owned())).unwrap();
    }
    let before = state(&fixture);
    let backup = fixture.path("mine.backup");
    fs::write(&backup, "an older one").unwrap();
    wait(fixture.app.back_up(backup.clone())).unwrap();
    let text = String::from_utf8_lossy(&fs::read(&backup).unwrap()).into_owned();
    assert!(!text.contains("secret"), "no API key");

    fixture.write("Movies/Up (2009)/Up (2009).mkv", "b");
    fixture.scan(library);
    fixture.write(&format!("data/{LOOKS_FILE}"), "{\"views\":2}");
    let later = state(&fixture);
    let facts = wait(fixture.app.read_backup(backup)).unwrap();
    assert_eq!(facts, BackupFacts { libraries: 1, movies: 1, shows: 0, commands: 0 });
    assert_eq!(state(&fixture), later, "only looked at");
    let fixture = fixture.reopen();
    assert_eq!(fixture.app.restored(), None, "nobody agreed");
    assert!(!fixture.path("data/restore.new").exists());
    assert_eq!(state(&fixture), later);

    wait(fixture.app.read_backup(fixture.path("mine.backup"))).unwrap();
    wait(fixture.app.accept_backup()).unwrap();
    let fixture = fixture.reopen();
    assert_eq!(fixture.app.restored(), Some(Restored::Done));
    assert_eq!(state(&fixture), before);

    let safe = fs::read_dir(fixture.path("data/backups")).unwrap().next().unwrap().unwrap().path();
    wait(fixture.app.read_backup(safe)).unwrap();
    wait(fixture.app.accept_backup()).unwrap();
    let fixture = fixture.reopen();
    assert_eq!(state(&fixture), later, "the state before the restore is a backup as well");
    assert_eq!(fixture.reopen().app.restored(), None, "once");
}

#[test]
fn a_file_that_is_no_backup_changes_nothing() {
    let (fixture, _) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "a")]);
    let before = state(&fixture);
    let backup = fixture.path("good");
    wait(fixture.app.back_up(backup.clone())).unwrap();
    let good = fs::read(&backup).unwrap();

    let try_out = |content: &[u8]| {
        let path = fixture.path("bad");
        fs::write(&path, content).unwrap();
        wait(fixture.app.read_backup(path)).unwrap_err()
    };
    assert!(matches!(try_out(b""), Error::UnusableBackup));
    assert!(matches!(try_out(b"PK\x03\x04 something else"), Error::UnusableBackup));
    assert!(matches!(try_out(&good[..good.len() / 2]), Error::UnusableBackup));
    let mut damaged = good.clone();
    damaged[4096..12288].fill(0xAB);
    assert!(matches!(try_out(&damaged), Error::UnusableBackup));
    // `user_version` in the header of the file.
    let mut newer = good;
    newer[60..64].copy_from_slice(&9999_u32.to_be_bytes());
    assert!(matches!(try_out(&newer), Error::NewerDatabase));
    assert!(matches!(wait(fixture.app.read_backup(fixture.path("Movies"))), Err(Error::UnusableBackup)));
    assert!(wait(fixture.app.read_backup(fixture.path("gone"))).is_err());

    assert!(wait(fixture.app.accept_backup()).is_err(), "there is nothing to accept");
    let fixture = fixture.reopen();
    assert_eq!((fixture.app.restored(), state(&fixture)), (None, before));
}

#[test]
fn a_restore_that_fails_leaves_everything() {
    let (fixture, _) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "a")]);
    let backup = fixture.path("backup");
    wait(fixture.app.back_up(backup.clone())).unwrap();
    change(&fixture, |settings| settings.scan.ffprobe_path = Some(PathBuf::from("/changed/later")));
    let before = state(&fixture);
    wait(fixture.app.read_backup(backup)).unwrap();
    wait(fixture.app.accept_backup()).unwrap();
    // The present state cannot be kept, so it must not be replaced.
    fixture.write("data/backups", "a file in the way");
    let fixture = fixture.reopen();
    assert_eq!((fixture.app.restored(), state(&fixture)), (Some(Restored::Failed), before));
    assert!(fixture.path("data/restore.failed/library.db").exists(), "the user may still need it");
    assert_eq!(fixture.reopen().app.restored(), None, "it is not tried again");
}

#[test]
fn a_backup_from_somebody_else_starts_nothing_and_gets_no_key() {
    let (fixture, _) = movies_in(&[]);
    let own = wait(fixture.app.settings()).unwrap();
    let command = UserCommand {
        name: "Copy".to_owned(),
        program: "/bin/sh".into(),
        after_match: true,
        is_allowed: true,
        ..UserCommand::default()
    };
    change(&fixture, |settings| {
        settings.scan.ffprobe_path = Some("/theirs/ffprobe".into());
        settings.trailers.ytdlp_path = Some("/theirs/yt-dlp".into());
        settings.commands = vec![command.clone()];
        settings.servers.insert(MediaServer::Plex, server("http://theirs.test"));
        settings.servers.insert(MediaServer::Kodi, server("http://kodi.test"));
    });
    let backup = fixture.path("backup");
    wait(fixture.app.back_up(backup.clone())).unwrap();
    wait(fixture.app.save_settings(own.clone())).unwrap();
    change(&fixture, |settings| {
        settings.servers.insert(MediaServer::Plex, server("http://mine.test"));
    });
    wait(fixture.app.set_api_key(Secret::Server(MediaServer::Plex), "token".to_owned())).unwrap();

    assert_eq!(wait(fixture.app.read_backup(backup)).unwrap().commands, 1);
    wait(fixture.app.accept_backup()).unwrap();
    let fixture = fixture.reopen();
    let settings = wait(fixture.app.settings()).unwrap();
    assert_eq!(settings.commands, [UserCommand { is_allowed: false, ..command }]);
    assert_eq!(settings.scan.ffprobe_path, own.scan.ffprobe_path);
    assert_eq!(settings.trailers.ytdlp_path, own.trailers.ytdlp_path);
    assert_eq!(settings.servers[&MediaServer::Plex].address, "http://mine.test");
    assert!(!settings.servers.contains_key(&MediaServer::Kodi), "it would get the names of folders");
}

#[test]
fn restored_commands_ask_again_also_when_they_were_allowed_here() {
    let (fixture, _) = movies_in(&[]);
    let command = UserCommand { program: "/bin/echo".into(), is_allowed: true, ..UserCommand::default() };
    change(&fixture, |settings| settings.commands = vec![command]);
    let fixture = fixture.reopen();
    let is_allowed = |fixture: &Fixture| wait(fixture.app.settings()).unwrap().commands[0].is_allowed;
    assert!(is_allowed(&fixture));
    wait(fixture.app.back_up(fixture.path("backup"))).unwrap();
    wait(fixture.app.read_backup(fixture.path("backup"))).unwrap();
    wait(fixture.app.accept_backup()).unwrap();
    assert!(!is_allowed(&fixture.reopen()));
}

#[test]
fn a_damaged_database_makes_room_for_a_backup_and_is_kept() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "a")]);
    let backup = fixture.path("backup");
    wait(fixture.app.back_up(backup.clone())).unwrap();
    assert!(matches!(restore_damaged(&fixture.path("data"), &backup), Err(Error::InUse)));

    let Fixture { app, events, secrets, world, folder } = fixture;
    drop((app, events));
    let data = folder.path().join("data");
    let (database, config) = (data.join("library.db"), folder.path().join("config"));
    let open = || App::open_with(&data, &config, Box::new(secrets.clone()), Box::new(world.clone()));
    fs::write(&database, "no database").unwrap();
    assert!(matches!(open(), Err(Error::Database(_))));
    fs::write(folder.path().join("bad"), "no backup").unwrap();
    assert!(matches!(restore_damaged(&data, &folder.path().join("bad")), Err(Error::UnusableBackup)));
    assert_eq!(fs::read_to_string(&database).unwrap(), "no database");
    restore_damaged(&data, &backup).unwrap();
    let (app, events) = open().unwrap();
    let fixture = Fixture { app, events, secrets: secrets.clone(), world: world.clone(), folder };
    assert_eq!((fixture.app.restored(), fixture.movies(library).len()), (Some(Restored::Done), 1));
    assert!(backup.exists());
    let kept = fs::read_dir(fixture.path("data/backups")).unwrap().map(|entry| entry.unwrap().path());
    assert!(kept.into_iter().any(|path| fs::read(path).unwrap() == b"no database"));
}

#[test]
fn a_backup_does_not_go_among_the_data() {
    let (fixture, _) = movies_in(&[]);
    let own = fixture.path("data/library.db");
    assert!(matches!(wait(fixture.app.back_up(own)), Err(Error::File(_))));
    assert!(wait(fixture.app.back_up(fixture.path("no/such/folder/backup"))).is_err());
    let left = fs::read_dir(fixture.path("data")).unwrap().flatten().filter(|entry| entry.path().is_dir());
    assert_eq!(left.map(|entry| entry.file_name()).collect::<Vec<_>>(), ["thumbnails"], "nothing half done");
    assert_eq!(files_in_data(&fixture, "backups"), 0);
}

#[test]
fn only_one_process_works_with_the_data() {
    let (fixture, _) = movies_in(&[]);
    let open = || {
        let (secrets, world) = (Box::new(fixture.secrets.clone()), Box::new(fixture.world.clone()));
        App::open_with(&fixture.path("data"), &fixture.path("config"), secrets, world).map(drop)
    };
    assert!(matches!(open(), Err(Error::InUse)));
    fixture.reopen();
}

#[test]
fn a_backup_chosen_while_another_one_is_checked_is_not_lost() {
    let fixture = fixture();
    let backup = fixture.path("mine.backup");
    wait(fixture.app.back_up(backup.clone())).unwrap();
    fs::write(fixture.path("other"), "no backup").unwrap();
    for _ in 0..20 {
        let other = fixture.app.read_backup(fixture.path("other"));
        let mine = fixture.app.read_backup(backup.clone());
        assert!(wait(other).is_err());
        assert!(wait(mine).is_ok());
    }
}
