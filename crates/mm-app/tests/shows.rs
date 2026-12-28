//! Scraping and editing of shows.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, show};
use common::{Fixture, fixture, wait};
use mm_app::{BulkChange, Files, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::EpisodeNumber;

fn scanned(files: &[&str]) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    for path in files {
        fixture.write(&format!("Series/{path}"), path);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let id = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    (fixture, library, id)
}

fn episode(fixture: &Fixture, show: ShowId, season: u32, episode: u32) -> EpisodeRow {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    rows.into_iter().find(|row| row.number == Some(EpisodeNumber { season, episode })).unwrap()
}

#[test]
fn a_show_is_scraped_without_any_key() {
    let (fixture, library, id_) =
        scanned(&["Dark (2017)/Season 1/Dark.S01E01-E02.mkv", "Dark (2017)/Season 1/Dark.S01E03.mkv"]);
    let episodes = [(0, 1, "Special"), (1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past"), (2, 1, "Beginnings")];
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "17861"), "Dark", 2017, &episodes));

    let job = fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default(), Files::Write);

    assert_eq!(fixture.finish(job), []);
    let rows = wait(fixture.app.episodes(id_)).unwrap();
    let titles: Vec<_> = rows.iter().map(|row| (row.title.as_str(), row.has_video())).collect();
    assert_eq!(titles, [("Secrets", true), ("Lies", true), ("Past", true), ("Beginnings", false)]);
    let nfo = fixture.read("Series/Dark (2017)/Season 1/Dark.S01E01-E02.nfo");
    assert_eq!(nfo.matches("<episodedetails>").count(), 2, "{nfo}");
    // Season 2 has no file yet, so it needs no poster.
    assert_eq!(
        fixture.files("Series/Dark (2017)"),
        [
            "Season 1/Dark.S01E01-E02-thumb.jpg",
            "Season 1/Dark.S01E01-E02.jpg",
            "Season 1/Dark.S01E01-E02.mkv",
            "Season 1/Dark.S01E01-E02.nfo",
            "Season 1/Dark.S01E03-thumb.jpg",
            "Season 1/Dark.S01E03.jpg",
            "Season 1/Dark.S01E03.mkv",
            "Season 1/Dark.S01E03.nfo",
            "Season 1/Season01.jpg",
            "Season 1/poster.jpg",
            "Season 1/season.nfo",
            "poster.jpg",
            "season01-poster.jpg",
            "tvshow.nfo"
        ]
    );
    let detail = wait(fixture.app.show(id_)).unwrap().unwrap();
    assert_eq!(detail.seasons.iter().map(|season| season.number).collect::<Vec<_>>(), [1, 2]);

    // Nothing is new to a scan or a second scrape.
    let before = wait(fixture.app.episode(rows[0].id)).unwrap().unwrap();
    fixture.scan(library);
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default(), Files::Write));
    assert_eq!(wait(fixture.app.episode(rows[0].id)).unwrap().unwrap(), before);
    assert_eq!(wait(fixture.app.show(id_)).unwrap().unwrap(), detail);
}

#[test]
fn a_corrected_show_keeps_nothing_of_the_wrong_one() {
    let (fixture, library, id_) = scanned(&["Dark (2017)/Dark.S01E01.mkv", "Dark (2017)/Dark.S01E02.mkv"]);
    let wrong =
        show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Wrong one"), (1, 2, "Wrong two"), (1, 3, "Gone")]);
    fixture.world.add_tvmaze_show(wrong);
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark Matter", 2015, &[(1, 1, "Right")]));
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default(), Files::Write));
    let first = ItemRef::Episode(episode(&fixture, id_, 1, 1).id);
    fixture.finish(fixture.app.start_change(library, vec![first], vec![BulkChange::Watched(true)], Files::Write));

    let pick =
        fixture.app.apply_match(ItemRef::Show(id_), id(Provider::Tvmaze, "2"), ScrapeOptions::default(), Files::Write);
    assert_eq!(wait(pick).unwrap(), []);

    let rows = wait(fixture.app.episodes(id_)).unwrap();
    let rows: Vec<_> = rows.iter().map(|row| (row.title.as_str(), row.watched)).collect();
    assert_eq!(rows, [("Right", true), ("", false)]);
}

#[test]
fn watched_and_edits_reach_episodes_and_their_nfos() {
    let (fixture, library, id_) = scanned(&["Dark/Season 1/Dark.S01E01.mkv", "Dark/Season 1/Dark.S01E02.mkv"]);
    fixture.finish(fixture.app.start_change(
        library,
        vec![ItemRef::Show(id_)],
        vec![BulkChange::Watched(true)],
        Files::Write,
    ));
    assert_eq!(wait(fixture.app.shows(Some(library))).unwrap()[0].watched_count, 2);
    assert!(fixture.read("Series/Dark/Season 1/Dark.S01E02.nfo").contains("<watched>true</watched>"));

    let before = wait(fixture.app.episode(episode(&fixture, id_, 1, 1).id)).unwrap().unwrap();
    let mut after = before.clone();
    after.metadata.title = "Secrets".to_owned();
    after.numbers.aired = Some(EpisodeNumber { season: 1, episode: 7 });
    let saved = wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();
    assert_eq!(saved.problems, []);
    assert_eq!(episode(&fixture, id_, 1, 7).title, "Secrets");
    let nfo = fixture.read("Series/Dark/Season 1/Dark.S01E01.nfo");
    assert!(nfo.contains("<episode>7</episode>") && nfo.contains("Secrets"), "{nfo}");

    let detail = wait(fixture.app.show(id_)).unwrap().unwrap();
    let mut season = detail.seasons[0].clone();
    season.metadata.title = "Cycle one".to_owned();
    wait(fixture.app.save_season(detail.seasons[0].clone(), season, Files::Write)).unwrap();
    assert!(fixture.read("Series/Dark/tvshow.nfo").contains("Cycle one"));
}

#[test]
fn kodi_can_get_an_nfo_for_each_episode_of_a_file() {
    let (fixture, library, show_id) =
        scanned(&["Dark (2017)/Season 1/Dark.S01E01-E02.mkv", "Dark (2017)/Season 1/Dark.S01E03.mkv"]);
    let episodes = [(1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past")];
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "17861"), "Dark", 2017, &episodes));
    let items = || vec![ItemRef::Show(show_id)];
    fixture.finish(fixture.app.start_scrape(library, items(), ScrapeOptions::default(), Files::Write));
    let write = || fixture.finish(fixture.app.start_nfo_write(library, items(), false, Files::Write));
    let own_nfos = || {
        let files = fixture.files("Series/Dark (2017)/Season 1");
        files.into_iter().filter(|name| name.contains("-S01E") && name.ends_with("nfo")).collect::<Vec<_>>()
    };
    let set = |servers: &[MediaServer], on| {
        let mut settings = wait(fixture.app.settings()).unwrap();
        settings.default_profile.servers = servers.iter().copied().collect();
        settings.default_profile.kodi_episode_nfos = on;
        wait(fixture.app.save_settings(settings)).unwrap();
    };
    set(&[MediaServer::Kodi], false);
    assert_eq!((write(), own_nfos()), (vec![], vec![]), "off by default");
    set(&[MediaServer::Plex], true);
    assert_eq!((write(), own_nfos()), (vec![], vec![]), "only for Kodi");
    set(&[MediaServer::Kodi], true);
    assert_eq!(write(), []);
    assert_eq!(own_nfos(), ["Dark.S01E01-E02-S01E01.nfo", "Dark.S01E01-E02-S01E02.nfo"]);
    let read = |name: &str| fixture.read(&format!("Series/Dark (2017)/Season 1/{name}.nfo"));
    let second = read("Dark.S01E01-E02-S01E02");
    assert!(second.matches("<episodedetails>").count() == 1 && second.contains("Lies"), "{second}");
    assert_eq!(read("Dark.S01E01-E02").matches("<episodedetails>").count(), 2, "for all other readers");

    // They belong to their video: a scan takes them for nothing new, and a rename brings them along.
    let before = wait(fixture.app.episodes(show_id)).unwrap();
    fixture.scan(library);
    assert_eq!(wait(fixture.app.episodes(show_id)).unwrap(), before);
    let plan = wait(fixture.app.preview_rename(library, items())).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let files = fixture.files("Series/Dark (2017)/Season 01");
    let base = files.iter().find_map(|name| name.strip_suffix(".mkv").filter(|base| base.contains("Secrets"))).unwrap();
    for ending in [".nfo", "-S01E01.nfo", "-S01E02.nfo"] {
        assert!(files.contains(&format!("{base}{ending}")), "{files:?}");
    }
}

fn kodi_nfo(number: u32, title: &str, plot: &str) -> String {
    format!(
        "<episodedetails><title>{title}</title><season>1</season><episode>{number}</episode>\
         <plot>{plot}</plot></episodedetails>"
    )
}

/// A library with `Dark/Dark.S01E01-E02.mkv`, these files beside it, and an NFO for each episode wanted for Kodi.
fn with_kodi_nfos(files: &[(&str, String)]) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Kodi].into_iter().collect();
        profile.kodi_episode_nfos = true;
    });
    fixture.write("Series/Dark/Dark.S01E01-E02.mkv", "video");
    for (name, content) in files {
        fixture.write(&format!("Series/Dark/Dark.S01E01-E02{name}"), content);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let id = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    (fixture, library, id)
}

fn texts(fixture: &Fixture, show: ShowId) -> Vec<(String, Option<String>)> {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    let episodes = rows.iter().map(|row| wait(fixture.app.episode(row.id)).unwrap().unwrap().metadata);
    episodes.map(|metadata| (metadata.title, metadata.plot)).collect()
}

fn text(title: &str, plot: &str) -> (String, Option<String>) {
    (title.to_owned(), Some(plot.to_owned()))
}

#[test]
fn the_nfos_kodi_exports_for_each_episode_are_all_read() {
    let own = [("-S01E01.nfo", kodi_nfo(1, "Secrets", "one")), ("-S01E02.nfo", kodi_nfo(2, "Lies", "two"))];
    let (fixture, library, show_id) = with_kodi_nfos(&own);
    assert_eq!(texts(&fixture, show_id), [text("Secrets", "one"), text("Lies", "two")]);

    let write = fixture.app.start_nfo_write(library, vec![ItemRef::Show(show_id)], false, Files::Write);
    assert_eq!(fixture.finish(write), []);
    let read = |name: &str| fixture.read(&format!("Series/Dark/Dark.S01E01-E02{name}.nfo"));
    assert!(read("-S01E02").contains("Lies") && read("-S01E02").contains("two"));
    assert!(read("").contains("Secrets") && read("").contains("Lies"));
}

#[test]
fn an_episode_takes_from_both_nfos_and_the_newer_one_wins() {
    let common = format!("{}{}", kodi_nfo(1, "Common one", "common"), kodi_nfo(2, "Common two", "common"));
    let own = [("-S01E02.nfo", kodi_nfo(2, "Own two", "")), (".nfo", common.clone())];
    let (fixture, _, show_id) = with_kodi_nfos(&own[..1]);
    drop(fixture);
    for (is_own_newer, title) in [(true, "Own two"), (false, "Common two")] {
        let (fixture, library, other) = with_kodi_nfos(&[]);
        assert_eq!(other, show_id);
        for (name, content) in &own {
            let path = format!("Series/Dark/Dark.S01E01-E02{name}");
            fixture.write(&path, content);
            let seconds = if (*name == ".nfo") == is_own_newer { 1_000 } else { 2_000 };
            let file = std::fs::File::options().write(true).open(fixture.path(&path)).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)).unwrap();
        }
        fixture.scan(library);
        assert_eq!(texts(&fixture, show_id), [text("Common one", "common"), text(title, "common")]);
    }
}

#[test]
fn an_nfo_the_library_never_read_is_not_replaced_by_less() {
    let path = "Series/Dark/Dark.S01E01-E02-S01E02.nfo";
    for is_known in [false, true] {
        let (fixture, library, show_id) = with_kodi_nfos(&[]);
        fixture.write(path, &kodi_nfo(2, "Lies", "two"));
        if is_known {
            // Older versions of the app knew the file, but read only the first one.
            let mut unread = fixture.store().episodes(show_id).unwrap().remove(1);
            fixture.scan(library);
            unread.files = fixture.store().episodes(show_id).unwrap().remove(1).files;
            fixture.store().save_episodes(&[unread]).unwrap();
        }
        let write = || {
            let items = vec![ItemRef::Show(show_id)];
            fixture.finish(fixture.app.start_nfo_write(library, items, false, Files::Write))
        };
        assert_eq!(texts(&fixture, show_id)[1], (String::new(), None));
        for _ in 0..2 {
            assert_eq!(write(), []);
            assert_eq!(texts(&fixture, show_id)[1], text("Lies", "two"), "known: {is_known}");
            assert!(fixture.read(path).contains("Lies") && fixture.read(path).contains("two"));
        }
    }
}

#[test]
fn a_new_episode_number_takes_the_nfo_of_the_old_one_away() {
    let own = [("-S01E01.nfo", kodi_nfo(1, "Secrets", "one")), ("-S01E02.nfo", kodi_nfo(2, "Lies", "two"))];
    let (fixture, _, show_id) = with_kodi_nfos(&own);
    // Two episodes in one file: this one is not the app's to take away.
    let foreign = format!("{}{}", kodi_nfo(8, "x", "x"), kodi_nfo(9, "y", "y"));
    fixture.write("Series/Dark/Dark.S01E01-E02-S01E09.nfo", &foreign);
    let before = wait(fixture.app.episode(episode(&fixture, show_id, 1, 2).id)).unwrap().unwrap();
    let mut after = before.clone();
    after.metadata.title = "Other".to_owned();
    after.numbers.aired = Some(EpisodeNumber { season: 1, episode: 7 });
    let preview = mm_app::WritePreview::default();
    wait(fixture.app.save_episode(before.clone(), after.clone(), Files::Preview(preview.clone()))).unwrap();
    let trashed = |change: &mm_app::FileChange| change.kind == mm_app::FileChangeKind::Trashed;
    let shown: Vec<_> = preview.changes().into_iter().filter(trashed).map(|change| change.path).collect();
    assert_eq!(shown, [std::path::Path::new("Dark/Dark.S01E01-E02-S01E02.nfo")]);

    let saved = wait(fixture.app.save_episode(before, after, Files::Shown(preview))).unwrap();

    assert_eq!(saved.problems, []);
    let files = fixture.files("Series/Dark");
    let own: Vec<_> = files.iter().filter_map(|name| name.strip_prefix("Dark.S01E01-E02-")).collect();
    assert_eq!(own, ["S01E01.nfo", "S01E07.nfo", "S01E09.nfo"]);
    assert_eq!(fixture.world.trash(), ["Dark.S01E01-E02-S01E02.nfo"]);
    let known = fixture.store().episodes(show_id).unwrap();
    assert!(
        known.iter().flat_map(|episode| &episode.files).all(|file| !file.path.ends_with("Dark.S01E01-E02-S01E02.nfo"))
    );
}

#[test]
fn an_nfo_changed_outside_never_brings_back_what_the_user_took_away() {
    use mm_domain::locks::LockableField;
    let own = [("-S01E01.nfo", kodi_nfo(1, "Secrets", "one")), ("-S01E02.nfo", kodi_nfo(2, "Lies", "two"))];
    let (fixture, library, show_id) = with_kodi_nfos(&own);
    let path = "Series/Dark/Dark.S01E01-E02-S01E02.nfo";
    let load = || fixture.store().episodes(show_id).unwrap().remove(1);
    let change_outside = || {
        let more = "<watched>true</watched><playcount>3</playcount><userrating>9</userrating><outline>short</outline>\
                    <runtime>50</runtime></episodedetails>";
        fixture.write(path, &kodi_nfo(2, "Outside", "outside").replace("</episodedetails>", more));
    };

    // Cleared in this very save, without a lock.
    change_outside();
    let before = load();
    let mut after = before.clone();
    after.metadata.plot = None;
    after.user.note = Some("mine".to_owned());
    let saved = wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();
    assert_eq!(saved.problems, []);
    let episode = load();
    assert_eq!((episode.metadata.title.as_str(), &episode.metadata.plot), ("Lies", &None));
    assert_eq!(episode.metadata.runtime_minutes, Some(50), "a gap is filled");
    assert!(!episode.user.watched && episode.user.play_count == 0 && episode.user.rating.is_none());
    let nfo = fixture.read(path);
    assert!(!nfo.contains("<plot>") && !nfo.contains("<watched>true") && !nfo.contains("<userrating>"), "{nfo}");

    // Locked before.
    let mut locked = load();
    locked.locked.fields.extend([LockableField::Plot, LockableField::Runtime]);
    locked.metadata.runtime_minutes = None;
    locked.metadata.outline = None;
    fixture.store().save_episodes(&[locked]).unwrap();
    change_outside();
    let write = fixture.app.start_nfo_write(library, vec![ItemRef::Show(show_id)], false, Files::Write);
    assert_eq!(fixture.finish(write), []);
    let metadata = load().metadata;
    assert_eq!((metadata.plot, metadata.outline, metadata.runtime_minutes), (None, None, None));
    assert!(!fixture.read(path).contains("outside") && !load().user.watched);
}
