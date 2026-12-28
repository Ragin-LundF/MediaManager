//! Other orders of the episodes of a show, and files that get other numbers.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, show};
use common::{Fixture, fixture, wait};
use mm_app::{
    BulkChange, EpisodeChanges, Error, FileChangeKind, Files, NumberedTitle, OrderChoice, ProviderError, ScrapeOptions,
    WritePreview,
};
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, ShowId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::scraped::ScrapedShow;
use mm_domain::tv::{AlternativeOrder, Episode, EpisodeNumber, EpisodeOrder, OrderKind};
use time::Date;

/// The id of an episode is `season * 100 + episode`.
fn with_ids(mut show: ScrapedShow) -> ScrapedShow {
    for episode in &mut show.episodes {
        let number = episode.numbers.aired.unwrap();
        let value = (number.season * 100 + number.episode).to_string();
        episode.metadata.ids = vec![id(Provider::Tvmaze, &value)];
        episode.metadata.first_aired = Date::from_ordinal_date(2010, u16::try_from(number.episode).unwrap()).ok();
    }
    show
}

fn dvd() -> AlternativeOrder {
    AlternativeOrder { provider: Provider::Tvmaze, id: "g1".to_owned(), name: "DVD".to_owned(), kind: OrderKind::Dvd }
}

fn to_dvd(keeps_episodes: bool) -> OrderChoice {
    OrderChoice { order: EpisodeOrder::Alternative, alternative: Some(dvd()), keeps_episodes }
}

/// Tidewatch: "One", "Two" and "Three" as aired. The DVD has "Two", "One" and "Four" in "Box", and no "Three".
fn scraped(files: &[&str]) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    let (library, show) = add(&fixture, files);
    (fixture, library, show)
}

fn add(fixture: &Fixture, files: &[&str]) -> (LibraryId, ShowId) {
    for file in files {
        fixture.write(&format!("Series/Tidewatch (2010)/{file}"), file);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let episodes = [(1, 1, "One"), (1, 2, "Two"), (1, 3, "Three"), (1, 4, "Four")];
    fixture.world.add_tvmaze_show(with_ids(show(id(Provider::Tvmaze, "1"), "Tidewatch", 2010, &episodes)));
    fixture.world.set_order(dvd(), &[(1, "Box")], &[("102", 1, 1), ("101", 1, 2), ("104", 1, 3)]);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    scrape(fixture, library, show);
    (library, show)
}

fn scrape(fixture: &Fixture, library: LibraryId, show: ShowId) -> Vec<(String, ErrorCode)> {
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(show)], options, Files::Write))
}

fn number(season: u32, episode: u32) -> EpisodeNumber {
    EpisodeNumber { season, episode }
}

/// Number, title and whether there is a file.
type Row = (Option<(u32, u32)>, String, bool);

fn rows(fixture: &Fixture, show: ShowId) -> Vec<Row> {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    let number = |number: EpisodeNumber| (number.season, number.episode);
    rows.into_iter().map(|row| (row.number.map(number), row.title.clone(), row.has_video())).collect()
}

fn row(episode: u32, title: &str, has_video: bool) -> Row {
    (Some((1, episode)), title.to_owned(), has_video)
}

/// The first episode in the file.
fn in_file(fixture: &Fixture, show: ShowId, file: &str) -> Episode {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    let mut episodes = rows.iter().map(|row| wait(fixture.app.episode(row.id)).unwrap().unwrap());
    episodes.find(|episode| episode.files.iter().any(|known| known.path.ends_with(file))).unwrap()
}

fn lines(changes: &EpisodeChanges) -> Vec<(Vec<String>, Vec<String>)> {
    let text = |episode: &NumberedTitle| {
        let number = episode.number.map_or("-".to_owned(), |number| format!("{}x{}", number.season, number.episode));
        format!("{number} {}", episode.title)
    };
    let texts = |episodes: &[NumberedTitle]| episodes.iter().map(text).collect();
    changes.files.iter().map(|file| (texts(&file.before), texts(&file.after))).collect()
}

fn line(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    (vec![before.to_owned()], vec![after.to_owned()])
}

#[test]
fn files_named_by_the_new_order_become_other_episodes() {
    let (fixture, library, show) = scraped(&["S01E01.mkv", "S01E02.mkv"]);
    let first = in_file(&fixture, show, "S01E01.mkv");
    let mine = vec![BulkChange::Watched(true)];
    fixture.finish(fixture.app.start_change(library, vec![ItemRef::Episode(first.id)], mine, Files::Write));
    assert_eq!(wait(fixture.app.episode_orders(show)).unwrap(), [dvd()]);
    let nfo = fixture.read("Series/Tidewatch (2010)/S01E01.nfo");

    let preview = WritePreview::default();
    let shown =
        wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Preview(preview.clone()))).unwrap();
    assert_eq!(lines(&shown), [line("1x1 One", "1x1 Two"), line("1x2 Two", "1x2 One")]);
    let old = [row(1, "One", true), row(2, "Two", true), row(3, "Three", false), row(4, "Four", false)];
    assert_eq!(rows(&fixture, show), old, "a preview changes nothing");
    assert_eq!(fixture.read("Series/Tidewatch (2010)/S01E01.nfo"), nfo);

    let done = wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Shown(preview))).unwrap();
    assert_eq!(done, shown);
    assert_eq!(rows(&fixture, show), [row(1, "Two", true), row(2, "One", true), row(3, "Four", false)]);
    let now = in_file(&fixture, show, "S01E01.mkv");
    assert_eq!((now.id, now.user.watched, now.numbers.aired), (first.id, true, Some(number(1, 2))));
    let detail = wait(fixture.app.show(show)).unwrap().unwrap();
    assert_eq!((detail.show.alternative, detail.seasons[0].metadata.title.as_str()), (Some(dvd()), "Box"));
    let nfo = fixture.read("Series/Tidewatch (2010)/S01E01.nfo");
    assert!(nfo.contains("<title>Two</title>") && nfo.contains("<episode>1</episode>"), "{nfo}");

    // A new file counts in the new order, and nothing else is new to a scan or scrape.
    fixture.write("Series/Tidewatch (2010)/S01E03.mkv", "third");
    fixture.scan(library);
    assert_eq!(scrape(&fixture, library, show), []);
    let expected = [row(1, "Two", true), row(2, "One", true), row(3, "Four", true)];
    assert_eq!(rows(&fixture, show), expected);

    // Back again.
    let usual = OrderChoice::default();
    wait(fixture.app.set_episode_order(show, None, usual, Files::Write)).unwrap();
    let back = [row(1, "One", true), row(2, "Two", true), row(3, "Three", true), row(4, "Four", false)];
    assert_eq!(rows(&fixture, show), back);
    let detail = wait(fixture.app.show(show)).unwrap().unwrap();
    assert_eq!((detail.show.alternative, detail.seasons[0].metadata.title.as_str()), (None, "Part 1"));
    assert!(in_file(&fixture, show, "S01E01.mkv").user.watched);
}

#[test]
fn files_named_by_another_order_get_new_numbers() {
    let (fixture, library, show) = scraped(&["S01E01.mkv", "S01E03.mkv"]);
    let changes = wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Write)).unwrap();
    // "Three" is not on the DVD.
    assert_eq!(lines(&changes), [line("1x3 Three", "- Three"), line("1x1 One", "1x2 One")]);
    let expected = [(None, "Three".to_owned(), true), row(1, "Two", false), row(2, "One", true), row(3, "Four", false)];
    let sorted = |mut rows: Vec<_>| {
        rows.sort();
        rows
    };
    assert_eq!(sorted(rows(&fixture, show)), expected);
    fixture.scan(library);
    assert_eq!(scrape(&fixture, library, show), []);
    assert_eq!(sorted(rows(&fixture, show)), expected);
    assert_eq!(fixture.files("Series/Tidewatch (2010)").iter().filter(|file| file.ends_with("mkv")).count(), 2);

    // The file names say other numbers than these, so the episodes stay on the way back, too.
    wait(fixture.app.set_episode_order(show, None, OrderChoice::default(), Files::Write)).unwrap();
    let back = [row(1, "One", true), row(2, "Two", false), row(3, "Three", true), row(4, "Four", false)];
    assert_eq!(rows(&fixture, show), back);
}

#[test]
fn a_file_becomes_other_episodes_by_hand() {
    let (fixture, library, show) = scraped(&["S01E01-E02.mkv", "S01E03.mkv"]);
    let (both, third) = (in_file(&fixture, show, "S01E01-E02.mkv").id, in_file(&fixture, show, "S01E03.mkv").id);
    let renumber = |changes: &[(EpisodeId, &[EpisodeNumber])]| {
        let changes = changes.iter().map(|(id, numbers)| (*id, numbers.to_vec())).collect();
        wait(fixture.app.renumber_episodes(show, changes, Files::Write))
    };
    let taken = renumber(&[(both, &[number(1, 2), number(1, 3)])]);
    assert!(matches!(taken, Err(Error::NumberTaken(EpisodeNumber { season: 1, episode: 3 }))), "{taken:?}");

    // Both at once make room for each other.
    renumber(&[(both, &[number(1, 2), number(1, 3)]), (third, &[number(1, 1)])]).unwrap();
    let expected = [row(1, "One", true), row(2, "Two", true), row(3, "Three", true), row(4, "Four", false)];
    assert_eq!(rows(&fixture, show), expected);
    assert_eq!(in_file(&fixture, show, "S01E03.mkv").metadata.title, "One");

    // Fewer, then more than before.
    renumber(&[(both, &[number(1, 2)])]).unwrap();
    assert_eq!(rows(&fixture, show)[2], row(3, "Three", false));
    let nfo = fixture.read("Series/Tidewatch (2010)/S01E01-E02.nfo");
    assert!(nfo.contains("Two") && !nfo.contains("Three"), "{nfo}");
    let both = in_file(&fixture, show, "S01E01-E02.mkv").id;
    renumber(&[(both, &[number(1, 2), number(1, 3), number(1, 4)])]).unwrap();
    let all = [row(1, "One", true), row(2, "Two", true), row(3, "Three", true), row(4, "Four", true)];
    assert_eq!(rows(&fixture, show), all);

    fixture.scan(library);
    assert_eq!(scrape(&fixture, library, show), []);
    assert_eq!(rows(&fixture, show), all);
    // What the user said counts more than the file name, also in another order.
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    assert_eq!(in_file(&fixture, show, "S01E03.mkv").metadata.title, "One");
}

#[test]
fn numbers_change_without_a_match_and_without_an_episode_at_the_source() {
    let fixture = fixture();
    fixture.write("Series/Home/S01E01.mkv", "home");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let first = in_file(&fixture, show, "S01E01.mkv").id;
    wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(2, 5)])], Files::Write)).unwrap();
    fixture.scan(library);
    assert_eq!(rows(&fixture, show).iter().map(|row| row.0).collect::<Vec<_>>(), [Some((2, 5))]);
    let seasons = wait(fixture.app.show(show)).unwrap().unwrap().seasons;
    assert!(seasons.iter().any(|season| season.number == 2));
}

#[test]
fn an_order_the_source_does_not_give_any_more_changes_nothing() {
    let (fixture, library, show) = scraped(&["S01E01.mkv", "S01E02.mkv"]);
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    let before = rows(&fixture, show);
    fixture.world.set_order(dvd(), &[], &[]);
    assert_eq!(scrape(&fixture, library, show), [("Tidewatch".to_owned(), ErrorCode::NotFound)]);
    assert_eq!(rows(&fixture, show), before);
}

#[test]
fn another_match_counts_as_usual_until_it_is_undone() {
    let (fixture, _, show_id) = scraped(&["S01E01.mkv", "S01E02.mkv"]);
    wait(fixture.app.set_episode_order(show_id, None, to_dvd(false), Files::Write)).unwrap();
    let before = rows(&fixture, show_id);
    let other = show(id(Provider::Tvmaze, "2"), "Tidewatch Two", 2020, &[(1, 1, "Dawn"), (1, 2, "Dusk")]);
    fixture.world.add_tvmaze_show(with_ids(other));
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let item = ItemRef::Show(show_id);
    wait(fixture.app.apply_match(item, id(Provider::Tvmaze, "2"), options, Files::Write)).unwrap();
    assert_eq!(rows(&fixture, show_id), [row(1, "Dawn", true), row(2, "Dusk", true)]);
    assert_eq!(wait(fixture.app.show(show_id)).unwrap().unwrap().show.alternative, None);

    wait(fixture.app.undo_match(item, Files::Write)).unwrap();
    assert_eq!(rows(&fixture, show_id), before);
    assert_eq!(wait(fixture.app.show(show_id)).unwrap().unwrap().show.alternative, Some(dvd()));
}

fn trashed(preview: &WritePreview) -> Vec<String> {
    let changes = preview.changes().into_iter().filter(|change| change.kind == FileChangeKind::Trashed);
    changes.map(|change| change.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
fn nfos_for_each_episode_of_a_file_follow_the_order() {
    let fixture = fixture();
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Kodi].into_iter().collect();
        profile.kodi_episode_nfos = true;
    });
    let (library, show) = add(&fixture, &["S01E02-E04.mkv"]);
    let folder = "Series/Tidewatch (2010)";
    let both = in_file(&fixture, show, "S01E02-E04.mkv").id;
    // "Two" and "Four", which only the user knows.
    let numbers = vec![(both, vec![number(1, 2), number(1, 4)])];
    wait(fixture.app.renumber_episodes(show, numbers, Files::Write)).unwrap();
    let own = || {
        let files = fixture.files(folder).into_iter().filter(|file| file.ends_with("nfo"));
        files.filter_map(|file| file.strip_prefix("S01E02-E04-").map(ToOwned::to_owned)).collect::<Vec<_>>()
    };
    assert_eq!(own(), ["S01E02.nfo", "S01E04.nfo"]);
    let two = fixture.read(&format!("{folder}/S01E02-E04-S01E02.nfo"));
    fixture.write(
        &format!("{folder}/S01E02-E04-S01E02.nfo"),
        &two.replace("</episodedetails>", "<plot>Mine</plot></episodedetails>"),
    );

    let preview = WritePreview::default();
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Preview(preview.clone()))).unwrap();
    assert_eq!(trashed(&preview), ["S01E02-E04-S01E04.nfo"], "the other one was changed since the scan");
    fixture.scan(library);
    let preview = WritePreview::default();
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Preview(preview.clone()))).unwrap();
    assert_eq!(trashed(&preview), ["S01E02-E04-S01E02.nfo", "S01E02-E04-S01E04.nfo"]);
    assert_eq!(own(), ["S01E02.nfo", "S01E04.nfo"]);
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Shown(preview))).unwrap();
    assert_eq!(own(), ["S01E01.nfo", "S01E03.nfo"]);
    let first = fixture.read(&format!("{folder}/S01E02-E04-S01E01.nfo"));
    assert!(first.contains("<title>Two</title>") && first.contains("Mine"), "{first}");

    let expected = [row(1, "Two", true), row(2, "One", false), row(3, "Four", true)];
    assert_eq!(rows(&fixture, show), expected);
    fixture.scan(library);
    assert_eq!(rows(&fixture, show), expected);
    // One episode less: Kodi must not find the two old files.
    let both = in_file(&fixture, show, "S01E02-E04.mkv").id;
    wait(fixture.app.renumber_episodes(show, vec![(both, vec![number(1, 3)])], Files::Write)).unwrap();
    assert_eq!(own(), [""; 0]);
    fixture.scan(library);
    assert_eq!(rows(&fixture, show), [row(1, "Two", false), row(2, "One", false), row(3, "Four", true)]);
}

const FOUR: [&str; 4] = ["S01E01.mkv", "S01E02.mkv", "S01E03.mkv", "S01E04.mkv"];

fn sorted(mut rows: Vec<Row>) -> Vec<Row> {
    rows.sort();
    rows
}

fn without_number(title: &str) -> Row {
    (None, title.to_owned(), true)
}

/// Files that show the same number get the same name, which makes a rename fail.
fn rename_problems(fixture: &Fixture, library: LibraryId, show: ShowId) -> Vec<(String, ErrorCode)> {
    let plan = wait(fixture.app.preview_rename(library, vec![ItemRef::Show(show)])).unwrap();
    fixture.finish(fixture.app.start_rename(library, plan))
}

#[test]
fn no_file_takes_the_episode_of_another_one() {
    let (fixture, library, show) = scraped(&FOUR);
    let done = wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    let expected = [line("1x4 Four", "- Four"), line("1x1 One", "1x1 Two"), line("1x2 Two", "1x2 One")];
    assert_eq!(lines(&done), [&expected[..], &[line("1x3 Three", "1x3 Four")]].concat());
    let expected = [without_number("Four"), row(1, "Two", true), row(2, "One", true), row(3, "Four", true)];
    let is_as_expected = || assert_eq!(sorted(rows(&fixture, show)), expected);
    is_as_expected();
    fixture.scan(library);
    assert_eq!(scrape(&fixture, library, show), []);
    is_as_expected();
    assert_eq!(rename_problems(&fixture, library, show), []);
}

#[test]
fn a_file_without_a_number_stays_so_in_the_usual_order_too() {
    let (fixture, library, show) = scraped(&FOUR);
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    // Two files are "Four" now, and only one can be 1x4.
    let usual = OrderChoice { keeps_episodes: true, ..OrderChoice::default() };
    wait(fixture.app.set_episode_order(show, None, usual, Files::Write)).unwrap();
    let expected = [
        without_number("Four"),
        row(1, "One", true),
        row(2, "Two", true),
        row(3, "Three", false),
        row(4, "Four", true),
    ];
    assert_eq!(sorted(rows(&fixture, show)), expected);
    fixture.scan(library);
    assert_eq!(scrape(&fixture, library, show), []);
    assert_eq!(sorted(rows(&fixture, show)), expected);
}

#[test]
fn versions_of_an_episode_stay_together() {
    let (fixture, library, show) = scraped(&["S01E03.mkv", "S01E05.mkv"]);
    let before = in_file(&fixture, show, "S01E05.mkv");
    let mut after = before.clone();
    after.numbers.aired = Some(number(1, 3));
    wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();
    assert_eq!(scrape(&fixture, library, show), []);
    let count = |title: &str| rows(&fixture, show).iter().filter(|row| row.1 == title && row.2).count();
    assert_eq!(count("Three"), 2);
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    assert_eq!(count("Four"), 2, "{:?}", rows(&fixture, show));
}

#[test]
fn the_number_of_the_user_counts_more_than_the_id() {
    // Changed in the form, which leaves the ids of "One".
    let (fixture, library, show) = scraped(&["S01E01.mkv"]);
    let edit = |change: fn(&mut Episode)| {
        let before = in_file(&fixture, show, "S01E01.mkv");
        let mut after = before.clone();
        change(&mut after);
        wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();
    };
    let title = |fixture: &Fixture, show| {
        let episode = in_file(fixture, show, "S01E01.mkv");
        (episode.metadata.title, episode.numbers.aired)
    };
    edit(|episode| episode.numbers.aired = Some(number(1, 4)));
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    assert_eq!(title(&fixture, show), ("Four".to_owned(), Some(number(1, 4))));
    // The same in the order of the DVD: 1x1 is "Two".
    edit(|episode| episode.numbers.alternative = Some(number(1, 1)));
    wait(fixture.app.set_episode_order(
        show,
        None,
        OrderChoice { keeps_episodes: true, ..OrderChoice::default() },
        Files::Write,
    ))
    .unwrap();
    assert_eq!(title(&fixture, show), ("Two".to_owned(), Some(number(1, 2))));

    // The NFO file still says "One".
    let first = in_file(&fixture, show, "S01E01.mkv").id;
    wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(1, 1)])], Files::Write)).unwrap();
    wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(1, 4)])], Files::AppOnly)).unwrap();
    let path = "Series/Tidewatch (2010)/S01E01.nfo";
    fixture.write(path, &(fixture.read(path) + "\n"));
    fixture.scan(library);
    wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    assert_eq!(title(&fixture, show), ("Four".to_owned(), Some(number(1, 4))));
}

#[test]
fn what_is_locked_as_a_whole_stays() {
    let (fixture, _, show) = scraped(&FOUR);
    let first = in_file(&fixture, show, "S01E01.mkv").id;
    let mut locked = wait(fixture.app.show(show)).unwrap().unwrap().show;
    locked.locked.all = true;
    fixture.store().save_shows(std::slice::from_ref(&locked)).unwrap();
    let renumbered = wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(1, 9)])], Files::Write));
    assert!(matches!(renumbered, Err(Error::Locked)), "{renumbered:?}");
    locked.locked.all = false;
    fixture.store().save_shows(&[locked]).unwrap();
    let mut episode = in_file(&fixture, show, "S01E01.mkv");
    episode.locked.all = true;
    fixture.store().save_episodes(&[episode]).unwrap();

    let changes = wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Write)).unwrap();
    assert_eq!((changes.locked, changes.unchanged), (1, 1));
    // "Two" is 1x1 on the DVD, but another file has that number.
    let expected = [without_number("Three"), without_number("Two"), row(1, "One", true), row(3, "Four", true)];
    assert_eq!(sorted(rows(&fixture, show)), expected);
}

#[test]
fn numbers_change_by_hand_while_the_source_does_not_answer() {
    let (fixture, library, show) = scraped(&["S01E01.mkv"]);
    let first = in_file(&fixture, show, "S01E01.mkv").id;
    fixture.world.interrupt(Provider::Tvmaze, ProviderError::Offline, 1);
    wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(1, 7)])], Files::Write)).unwrap();
    let now = in_file(&fixture, show, "S01E01.mkv");
    assert_eq!((now.numbers.aired, now.metadata.title.as_str()), (Some(number(1, 7)), "One"));
    fixture.world.interrupt(Provider::Tvmaze, ProviderError::Offline, 1);
    wait(fixture.app.renumber_episodes(show, vec![(first, vec![number(1, 2)])], Files::Write)).unwrap();
    assert_eq!(in_file(&fixture, show, "S01E01.mkv").metadata.title, "Two", "the library knows it");
    assert_eq!(scrape(&fixture, library, show), []);
    let expected = [row(1, "One", false), row(2, "Two", true), row(3, "Three", false), row(4, "Four", false)];
    assert_eq!(rows(&fixture, show), expected);
}

#[test]
fn only_the_changes_that_were_shown_are_made() {
    let (fixture, _, show) = scraped(&["S01E01.mkv", "S01E02.mkv"]);
    let preview = Files::Preview(WritePreview::default());
    let shown = wait(fixture.app.set_episode_order(show, None, to_dvd(false), preview)).unwrap();
    let before = rows(&fixture, show);
    fixture.world.set_order(dvd(), &[], &[("104", 1, 1), ("101", 1, 2)]);
    for files in [Files::Write, Files::AppOnly, Files::Preview(WritePreview::default())] {
        let done = wait(fixture.app.set_episode_order(show, Some(shown.clone()), to_dvd(false), files));
        assert!(matches!(done, Err(Error::FilesChanged)), "{done:?}");
    }
    assert_eq!(rows(&fixture, show), before);
    fixture.world.set_order(dvd(), &[(1, "Box")], &[("102", 1, 1), ("101", 1, 2), ("104", 1, 3)]);
    wait(fixture.app.set_episode_order(show, Some(shown), to_dvd(false), Files::Write)).unwrap();
}

fn lock(fixture: &Fixture, show: ShowId, title: &str) -> EpisodeId {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    let id = rows.iter().find(|row| row.title == title).unwrap().id;
    let mut episode = wait(fixture.app.episode(id)).unwrap().unwrap();
    episode.locked.all = true;
    fixture.store().save_episodes(&[episode]).unwrap();
    id
}

#[test]
fn a_locked_episode_is_neither_renumbered_nor_removed_nor_replaced() {
    let (fixture, _, show) = scraped(&["S01E01-E02.mkv", "S01E03.mkv"]);
    let (two, four) = (lock(&fixture, show, "Two"), lock(&fixture, show, "Four"));
    let third = in_file(&fixture, show, "S01E03.mkv").id;
    let before = rows(&fixture, show);
    for (file, numbers, locked) in [
        (two, vec![number(1, 1), number(1, 9)], "Two"),
        (two, vec![number(1, 1)], "Two"),
        (third, vec![number(1, 4)], "Four"),
        (third, vec![number(1, 3), number(1, 4)], "Four"),
    ] {
        let done = wait(fixture.app.renumber_episodes(show, vec![(file, numbers)], Files::Write));
        assert!(matches!(&done, Err(Error::EpisodeLocked(episode)) if episode.title == locked), "{done:?}");
        assert_eq!(rows(&fixture, show), before);
    }
    // The other episode of the file is free.
    wait(fixture.app.renumber_episodes(show, vec![(two, vec![number(1, 2), number(1, 9)])], Files::Write)).unwrap();
    assert_eq!(wait(fixture.app.episode(two)).unwrap().unwrap().metadata.title, "Two");
    assert!(wait(fixture.app.episode(four)).unwrap().is_some());
}

#[test]
fn a_locked_episode_without_a_file_keeps_its_place() {
    let (fixture, _, show) = scraped(&FOUR[..3]);
    let four = lock(&fixture, show, "Four");
    let changes = wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
    assert!(lines(&changes).contains(&line("1x3 Three", "- Three")), "{changes:?}");
    let expected = [without_number("Three"), row(1, "Two", true), row(2, "One", true), row(4, "Four", false)];
    assert_eq!(sorted(rows(&fixture, show)), expected);
    assert!(wait(fixture.app.episode(four)).unwrap().unwrap().locked.all);
}

#[test]
fn no_missing_episode_gets_the_number_a_locked_one_keeps() {
    for is_listed in [true, false] {
        let (fixture, _, show) = scraped(&["S01E04.mkv"]);
        lock(&fixture, show, "Four");
        fixture.world.set_order(dvd(), &[], &[("102", 1, 1), ("101", 1, 2), ("104", 1, 3), ("103", 1, 4)]);
        if !is_listed {
            let three = wait(fixture.app.episodes(show)).unwrap().into_iter().find(|row| row.title == "Three").unwrap();
            fixture.store().remove_items(&[ItemRef::Episode(three.id)]).unwrap();
        }
        wait(fixture.app.set_episode_order(show, None, to_dvd(false), Files::Write)).unwrap();
        assert_eq!(rows(&fixture, show), [row(1, "Two", false), row(2, "One", false), row(4, "Four", true)]);
    }
}

#[test]
fn an_order_is_only_left_without_its_numbers_when_the_source_has_it_no_more() {
    let (fixture, _, show) = scraped(&FOUR);
    let aired = rows(&fixture, show);
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Write)).unwrap();
    let before = rows(&fixture, show);
    let leave = || {
        let choice = OrderChoice { keeps_episodes: true, ..OrderChoice::default() };
        wait(fixture.app.set_episode_order(show, None, choice, Files::Write))
    };

    fixture.world.interrupt(Provider::Tvmaze, ProviderError::Offline, 1);
    assert!(matches!(leave(), Err(Error::Provider(ProviderError::Offline))));
    assert_eq!(rows(&fixture, show), before);

    fixture.world.set_order(dvd(), &[], &[]);
    leave().unwrap();
    assert_eq!(rows(&fixture, show), aired);
}

/// The NFO files of single episodes of the only file, by the number in their names.
fn with_kodi_nfos(file: &str) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Kodi].into_iter().collect();
        profile.kodi_episode_nfos = true;
    });
    let (library, show) = add(&fixture, &[file]);
    (fixture, library, show)
}

#[test]
fn what_only_the_nfos_know_goes_with_the_episode() {
    let (fixture, library, show) = with_kodi_nfos("S01E01-E02.mkv");
    let path = |name: &str| format!("Series/Tidewatch (2010)/S01E01-E02{name}.nfo");
    for (name, titles) in [("", &["One", "Two"][..]), ("-S01E01", &["One"]), ("-S01E02", &["Two"])] {
        let nfo = titles.iter().fold(fixture.read(&path(name)), |nfo, title| {
            let own =
                format!("<title>{title}</title><thumb>https://images.test/{title}.jpg</thumb><mine>{title}</mine>");
            nfo.replace(&format!("<title>{title}</title>"), &own)
        });
        fixture.write(&path(name), &nfo);
    }
    fixture.scan(library);
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Write)).unwrap();
    assert_eq!(rows(&fixture, show)[..2], [row(1, "Two", true), row(2, "One", true)]);
    for (name, title, other) in [("-S01E01", "Two", "One"), ("-S01E02", "One", "Two")] {
        let nfo = fixture.read(&path(name));
        assert!(nfo.contains(&format!("<mine>{title}</mine>")) && nfo.contains(&format!("{title}.jpg")), "{nfo}");
        assert!(!nfo.contains(other), "{nfo}");
    }
    let nfo = fixture.read(&path(""));
    let (first, second) = nfo.split_once("</episodedetails>").unwrap();
    assert!(first.contains("<mine>Two</mine>") && first.contains("Two.jpg") && !first.contains("One"), "{nfo}");
    assert!(second.contains("<mine>One</mine>") && second.contains("One.jpg"), "{nfo}");
}

#[test]
fn the_nfo_of_an_episode_that_loses_its_number_stays() {
    let (fixture, _, show) = with_kodi_nfos("S01E01-E03.mkv");
    let both = in_file(&fixture, show, "S01E01-E03.mkv").id;
    wait(fixture.app.renumber_episodes(show, vec![(both, vec![number(1, 1), number(1, 3)])], Files::Write)).unwrap();
    let preview = WritePreview::default();
    wait(fixture.app.set_episode_order(show, None, to_dvd(true), Files::Preview(preview.clone()))).unwrap();
    assert_eq!(trashed(&preview), ["S01E01-E03-S01E01.nfo"], "\"Three\" is not on the DVD");
}
