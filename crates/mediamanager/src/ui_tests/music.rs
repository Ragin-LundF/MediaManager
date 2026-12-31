//! Albums and artists: their lists and pages, and that nothing meant for movies and series reaches them.

use std::fs;
use std::path::Path;

use gpui_kit::{Action as _, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, LibraryId};
use mm_domain::library::LibraryKind;

use super::harness::{ask_before_writing, start, start_real, wait};
use super::movie::{add_library, click, go, route, titles};
use super::providers::start_with_source;
use super::settings;
use crate::app::actions::{
    CheckVideos, ExportList, OpenPalette, SaveView, ShowMatch, ShowRename, ShowSets, ToggleActivity, UpdateRatings,
};
use crate::app::backend::{Backend, has_ended};
use crate::app::commands::{Command, obstacle};
use crate::app::demo::link::Link;
use crate::app::demo::{MOVIES, MUSIC};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, Looks};
use crate::app::logbook::Logbook;
use crate::app::route::Route;
use crate::app::title::Gap;
use crate::cli::tests::audio;
use crate::ui::shell::Workspace;

const ALBUMS: usize = 2500;

fn to(link: &str) -> Route {
    Link::parse(link).route
}

fn is_there(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(selector).is_some()
}

fn albums(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize) {
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| workspace.library_view(MUSIC).read(cx).counts())
}

fn copied(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
}

#[gpui_kit::test]
fn albums_and_artists_are_two_lists_with_gaps_of_their_own(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    assert_eq!(albums(&workspace, cx), (ALBUMS, 0));
    let count = |gap, of_artists, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let data = LibraryData::global(cx);
            let shelf = if of_artists { data.artists(MUSIC) } else { data.shelf(MUSIC) };
            shelf.unwrap().gap_count(gap)
        })
    };
    let incomplete = count(Gap::Tags, false, cx);
    go(&workspace, to("lib/music?gap=tags"), cx);
    assert_eq!(albums(&workspace, cx), (incomplete, 0));

    click("albums-artists-1", cx);
    assert_eq!(route(&workspace, cx), Route::Artists(MUSIC));
    let artists = cx.update(|_, cx| LibraryData::global(cx).artists(MUSIC).unwrap().count());
    let shown = workspace.read_with(cx, |workspace, cx| workspace.artists_view(MUSIC).read(cx).counts());
    assert_eq!(shown, (artists, 0), "the filter of the albums is theirs");
    assert_eq!(count(Gap::Tags, true, cx), 0);

    // The first artist by name, and back to the albums.
    cx.simulate_keystrokes("right enter");
    let artist = route(&workspace, cx);
    assert!(matches!(artist, Route::Artist(_)), "{artist:?}");
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), Route::Artists(MUSIC));
    click("albums-artists-0", cx);
    assert!(matches!(route(&workspace, cx), Route::Library { id: MUSIC, .. }));
}

#[gpui_kit::test]
fn an_album_shows_its_discs_and_leads_to_its_neighbours(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    cx.simulate_keystrokes("right enter");
    assert_eq!(route(&workspace, cx), to("album/music-0"));
    assert!(is_there("track-0", cx) && is_there("album-side", cx));
    assert!(!is_there("tag-note", cx) && !is_there("disc-above", cx));

    // Far down, the name of the disc stays above its tracks.
    cx.simulate_keystrokes("down");
    for _ in 0..30 {
        cx.simulate_keystrokes("down");
    }
    assert!(is_there("track-30", cx) && !is_there("track-0", cx));
    let (above, track) = (cx.debug_bounds("disc-above").unwrap(), cx.debug_bounds("track-30").unwrap());
    assert!(above.bottom() <= track.top(), "the track is not covered");
    for _ in 0..12 {
        cx.simulate_keystrokes("up");
    }
    let (above, track) = (cx.debug_bounds("disc-above").unwrap(), cx.debug_bounds("track-18").unwrap());
    assert!(above.bottom() <= track.top(), "nor on the way up");

    cx.simulate_keystrokes("right");
    assert_eq!(route(&workspace, cx), to("album/music-1"));
    cx.simulate_keystrokes("left escape");
    assert!(matches!(route(&workspace, cx), Route::Library { id: MUSIC, .. }), "neighbours do not pile up");
}

#[gpui_kit::test]
fn an_album_without_disc_numbers_is_one_list_and_says_why(cx: &mut TestAppContext) {
    let (workspace, cx) = start("album/music-1", cx);
    assert!(is_there("tag-note", cx));
    click("PushButton copy-files", cx);
    let files = copied(cx);
    assert_eq!(files.lines().count(), 36);
    let first: Vec<&str> = files.lines().take(3).map(|path| path.rsplit('/').nth(1).unwrap()).collect();
    assert_eq!(first, ["Part A", "Part B", "Part C"], "tracks with the same number stand together");
    assert!(files.lines().all(|path| path.starts_with("/Volumes/Archive/Music/")));

    // A track that cannot be read stays in the list.
    go(&workspace, to("album/music-4"), cx);
    assert!(is_there("track-3", cx) && is_there("track-11", cx) && is_there("tag-note", cx));
    go(&workspace, to("album/music-7"), cx);
    assert!(is_there("track-0", cx), "an album that nobody matched has its tracks");
}

#[gpui_kit::test]
fn a_track_copies_its_path_from_its_menu(cx: &mut TestAppContext) {
    let (_, cx) = start("album/music-0", cx);
    let track = cx.debug_bounds("track-2").unwrap().center();
    cx.simulate_mouse_down(track, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(track, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes("down down enter");
    let path = copied(cx);
    assert!(path.starts_with("/Volumes/Archive/Music/") && path.contains("/Part A/03 "), "{path}");
}

#[gpui_kit::test]
fn the_menu_of_a_track_is_for_that_track_alone(cx: &mut TestAppContext) {
    let (_, cx) = start("album/music-1", cx);
    let right_click = |selector: &'static str, cx: &mut VisualTestContext| {
        let place = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_mouse_down(place, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(place, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    };
    let nothing = "nothing copied".to_owned();
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(nothing.clone()));
    click("track-2", cx);
    right_click("tag-note", cx);
    cx.simulate_keystrokes("down down enter");
    assert_eq!(copied(cx), nothing, "the note is no track");

    // These keys chose the second track instead.
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.simulate_keystrokes("down down enter");
    assert!(copied(cx).contains("/Part B/01 "), "{}", copied(cx));
    click("track-4", cx);
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.simulate_keystrokes("down down enter");
    assert!(copied(cx).contains("/Part B/02 "), "{}", copied(cx));
}

#[gpui_kit::test]
fn from_an_artist_the_neighbours_are_the_albums_of_the_artist(cx: &mut TestAppContext) {
    let (workspace, cx) = start("artist/music-5", cx);
    let Route::Artist(artist) = to("artist/music-5") else { panic!() };
    cx.simulate_keystrokes("right enter");
    let first = route(&workspace, cx);
    let mut seen = vec![first.clone()];
    loop {
        cx.simulate_keystrokes("right");
        let album = route(&workspace, cx);
        if album == first {
            break;
        }
        assert!(!seen.contains(&album));
        seen.push(album);
    }
    let count = cx.update(|_, cx| {
        let albums = &LibraryData::global(cx).shelf(MUSIC).unwrap().titles;
        albums.iter().filter(|album| album.artist().is_some_and(|(id, _)| id == artist)).count()
    });
    assert_eq!(seen.len(), count, "each once, and then the first again");
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), Route::Artist(artist));
}

#[gpui_kit::test]
fn an_artist_shows_albums_by_year_and_keeps_its_place(cx: &mut TestAppContext) {
    let (workspace, cx) = start("artist/music-5", cx);
    assert!(is_there("album-0", cx) && !is_there("no-folder", cx));
    cx.simulate_keystrokes("right");
    for _ in 0..4 {
        cx.simulate_keystrokes("down");
    }
    let place = cx.debug_bounds("artist-albums").unwrap();
    assert!(!is_there("album-0", cx), "the first row is scrolled away");
    cx.simulate_keystrokes("enter");
    assert!(matches!(route(&workspace, cx), Route::Album(_)));
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), to("artist/music-5"));
    assert!(!is_there("album-0", cx), "still at the same place");
    assert_eq!(cx.debug_bounds("artist-albums").unwrap(), place);

    go(&workspace, to("artist/music-4"), cx);
    assert!(is_there("no-folder", cx) && is_there("PushButton show-folders", cx));
    go(&workspace, to("artist/music-0"), cx);
    assert!(!is_there("no-folder", cx) && is_there("album-0", cx), "various artists need no folder");
    go(&workspace, Route::Artist(ArtistId(1)), cx);
    assert!(is_there("PushButton leave", cx), "one that is gone");
}

#[gpui_kit::test]
fn albums_are_filtered_by_an_artist_that_is_searched(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    // The artist with the fewest albums is not among the first.
    let (name, count) = cx.update(|_, cx| {
        let artists = &LibraryData::global(cx).artists(MUSIC).unwrap().titles;
        let count = |id| {
            let albums = LibraryData::global(cx).shelf(MUSIC).unwrap().titles.iter();
            albums.filter(|album| album.artist().is_some_and(|(artist, _)| ItemRef::Artist(artist) == id)).count()
        };
        let artists = artists.iter().map(|artist| (artist.name().to_owned(), count(artist.item())));
        artists.min_by_key(|(_, count)| *count).unwrap()
    });
    let value: &'static str = format!("value-Artist({name:?})").leak();
    // So tall that nothing in the filter has to be scrolled.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1440.), gpui_kit::px(2400.)));
    cx.simulate_keystrokes("f");
    assert!(is_there("find-artist", cx) && !is_there(value, cx));
    click("find-artist", cx);
    cx.simulate_input(&name.to_lowercase());
    assert!(is_there(value, cx));
    click(value, cx);
    assert_eq!(albums(&workspace, cx), (count, 0));
}

#[gpui_kit::test]
fn the_table_and_folders_show_albums_and_there_are_no_spines(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    let layout = |cx: &mut VisualTestContext| cx.update(|_, cx| Looks::of(MUSIC, cx).layout);
    let mut seen = Vec::new();
    for _ in 0..3 {
        cx.simulate_keystrokes("v");
        seen.push(layout(cx));
    }
    assert_eq!(seen, [Layout::Table, Layout::Folders, Layout::Posters]);
    cx.simulate_keystrokes("v");
    assert!(is_there("sort-Artist", cx) && is_there("sort-Length", cx) && !is_there("sort-Resolution", cx));
    click("sort-Artist", cx);
    assert!(is_there("letters", cx), "by artist there are letters");

    cx.simulate_keystrokes("v");
    let (folders, listed, all, _) =
        workspace.read_with(cx, |workspace, cx| workspace.library_view(MUSIC).read(cx).level());
    assert!(folders > 50 && listed + folders < all && all == ALBUMS, "{folders} {listed} {all}");

    go(&workspace, Route::Artists(MUSIC), cx);
    assert!(is_there("title-0", cx), "artists lie in no folder, so they stand on the wall");
}

#[gpui_kit::test]
fn nothing_for_movies_reaches_music(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    let home = route(&workspace, cx);
    cx.simulate_keystrokes("right x e a p");
    assert_eq!(albums(&workspace, cx), (ALBUMS, 1));
    for action in [
        ShowSets.boxed_clone(),
        UpdateRatings.boxed_clone(),
        CheckVideos.boxed_clone(),
        SaveView.boxed_clone(),
        ExportList.boxed_clone(),
    ] {
        cx.update(|window, cx| window.dispatch_action(action, cx));
    }
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), home);
    assert!(!is_there("dialog-0", cx));
    let check = Command::CheckVideos(MUSIC, None);
    assert_eq!(cx.update(|_, cx| obstacle(&check, MUSIC, cx)), Some(t("command.no_videos")));
    let item = to("album/music-0");
    let Route::Album(album) = item else { panic!() };
    let items: std::sync::Arc<[ItemRef]> = [ItemRef::Album(album)].into();
    for wrong in [Route::EditMany(MUSIC, items), Route::Sets(MUSIC)] {
        go(&workspace, wrong, cx);
        assert_eq!(route(&workspace, cx), home);
    }

    go(&workspace, Route::Edit(ItemRef::Album(album)), cx);
    assert_eq!(route(&workspace, cx), Route::Edit(ItemRef::Album(album)));
    cx.simulate_keystrokes("escape");

    // The palette does not offer it either.
    cx.simulate_keystrokes("cmd-k");
    cx.simulate_input("ratings");
    cx.run_until_parked();
    // The first escape clears the search.
    cx.simulate_keystrokes("enter escape escape");
    assert_eq!(route(&workspace, cx), home);

    // Movies are as before.
    cx.simulate_keystrokes("cmd-1");
    cx.update(|window, cx| window.dispatch_action(ShowMatch.boxed_clone(), cx));
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), Route::Match(MOVIES, None));
}

#[gpui_kit::test]
fn the_palette_finds_artists_and_albums(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    let Route::Artist(id) = to("artist/music-5") else { panic!() };
    let name = cx.update(|_, cx| LibraryData::global(cx).find(ItemRef::Artist(id)).unwrap().1.name().to_owned());
    cx.dispatch_action(OpenPalette);
    cx.simulate_input(&name);
    cx.run_until_parked();
    // The first line shows all albums of the search.
    cx.simulate_keystrokes("down enter");
    assert_eq!(route(&workspace, cx), Route::Artist(id));
}

#[gpui_kit::test]
fn music_has_the_states_of_every_library(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music?state=offline", cx);
    assert!(is_there("notice", cx) && is_there("title-0", cx));
    for page in ["album/music-0", "artist/music-5"] {
        go(&workspace, to(page), cx);
        assert!(is_there("notice", cx), "{page}");
    }
    go(&workspace, Route::Artists(MUSIC), cx);
    for state in ["loading", "empty", "error"] {
        cx.update(|_, cx| crate::app::demo::install(false, true, Some(state), cx));
        go(&workspace, Route::library(MUSIC), cx);
        assert!(!is_there("title-0", cx), "{state}");
    }
    cx.update(|_, cx| crate::app::demo::install(false, true, Some("unassigned"), cx));
    go(&workspace, Route::library(MUSIC), cx);
    click("gap-unassigned", cx);
    assert!(is_there("unassigned", cx));
}

#[gpui_kit::test]
fn albums_and_artists_are_matched_by_key(cx: &mut TestAppContext) {
    let (workspace, cx) = start("match/music", cx);
    // Nobody hides audio files from here.
    cx.simulate_keystrokes("n");
    assert!(is_there("match-at-0", cx) && is_there("candidate-1", cx));
    cx.simulate_keystrokes("1");
    assert!(is_there("match-at-1", cx));

    // An album that is not matched says so, and Enter goes there; for the others there is M.
    go(&workspace, to("album/music-7"), cx);
    assert!(is_there("counter", cx));
    let item = |link| match to(link) {
        Route::Album(id) => ItemRef::Album(id),
        Route::Artist(id) => ItemRef::Artist(id),
        _ => panic!(),
    };
    let page = |link| Route::Match(MUSIC, Some([item(link)].into()));
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&workspace, cx), page("album/music-7"));
    cx.simulate_keystrokes("1");
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), to("album/music-7"), "back where it began");
    go(&workspace, to("artist/music-2"), cx);
    assert!(!is_there("counter", cx));
    cx.simulate_keystrokes("m");
    assert_eq!(route(&workspace, cx), page("artist/music-2"));
    // "Various Artists" is nobody.
    go(&workspace, to("artist/music-0"), cx);
    cx.simulate_keystrokes("m");
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), to("artist/music-0"));

    // All albums and artists of a gap, and the menu.
    go(&workspace, to("lib/music?gap=match"), cx);
    cx.simulate_keystrokes("enter");
    assert!(matches!(route(&workspace, cx), Route::Match(MUSIC, Some(_))));
    go(&workspace, Route::Artists(MUSIC), cx);
    cx.update(|window, cx| window.dispatch_action(ShowMatch.boxed_clone(), cx));
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), Route::Match(MUSIC, None));
}

#[gpui_kit::test]
fn an_album_can_be_taken_before_its_tracks_are_compared(cx: &mut TestAppContext) {
    let (_, cx) = start("match/music?state=comparing", cx);
    assert!(is_there("candidate-1", cx) && is_there("match-comparing", cx) && !is_there("match-waiting", cx));
    cx.simulate_keystrokes("1");
    assert!(is_there("match-at-1", cx));
}

#[gpui_kit::test]
fn a_special_edition_asks_what_to_call_it(cx: &mut TestAppContext) {
    let (_, cx) = start("match/music", cx);
    let link = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("/ cmd-a");
        cx.simulate_input("https://www.discogs.com/de/release/501");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.simulate_keystrokes("1");
        assert!(is_there("edition", cx));
    };
    link(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_there("edition", cx) && is_there("match-at-0", cx), "nothing is decided");
    cx.simulate_keystrokes("1");
    assert!(is_there("edition", cx));
    cx.simulate_keystrokes("enter");
    assert!(!is_there("edition", cx) && is_there("match-at-1", cx));
    link(cx);
    click("PushButton plain-title", cx);
    assert!(is_there("match-at-2", cx));
}

#[gpui_kit::test]
fn a_chosen_album_is_known_and_no_file_changes(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let folder = temp.join("Sound/Foxes/Den");
    track(&folder, "1.flac", &[("ARTIST", "Foxes"), ("ALBUM", "Den"), ("TITLE", "Dawn"), ("TRACKNUMBER", "1")]);
    let (workspace, _, main) = start_with_source(&temp, cx);
    let (_, cx) = settings::open(main);
    settings::click("PushButton add-library", cx);
    settings::choose(&temp.join("Sound"), cx);
    settings::wait_for("new library", cx);
    cx.simulate_keystrokes("enter");
    let library = |cx: &gpui_kit::App| Some(LibraryData::global(cx).libraries().first()?.id);
    wait(cx, "the music is there", move |_, cx| {
        library(cx).is_some_and(|id| titles(id, cx).len() == 1) && LibraryData::global(cx).jobs().iter().all(has_ended)
    });
    let id = main.update(|_, cx| library(cx)).unwrap();
    let unmatched = move |cx: &gpui_kit::App| {
        let data = LibraryData::global(cx);
        data.shelf(id).unwrap().gap_count(Gap::Match) + data.artists(id).unwrap().gap_count(Gap::Match)
    };
    assert_eq!(main.update(|_, cx| unmatched(cx)), 2);

    // It asks first what to get, and says that it takes its time.
    go(&workspace, Route::Match(id, None), main);
    settings::wait_for("match-time", main);
    assert!(!is_there("match-writes", main));
    main.update(|window, _| window.activate_window());
    settings::click("PushButton one-by-one", main);
    settings::wait_for("candidate-1", main);
    main.simulate_keystrokes("1");
    assert!(is_there("match-at-1", main), "no question about files that nobody changes");
    wait(main, "the album is saved", move |_, cx| unmatched(cx) == 1);
    main.simulate_keystrokes("z");
    wait(main, "it is taken back", move |_, cx| unmatched(cx) == 2);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    // The job finds the album, and with it the artist.
    go(&workspace, Route::Match(id, None), main);
    settings::wait_for("PushButton start-matching", main);
    main.simulate_keystrokes("enter");
    wait(main, "all is matched", move |_, cx| unmatched(cx) == 0);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    // The page offers what is missing next: a cover. It is written after a question.
    let album = main.update(|_, cx| titles(id, cx)[0].item());
    let ItemRef::Album(den) = album else { panic!() };
    go(&workspace, Route::Album(den), main);
    settings::wait_for("track-0", main);
    main.simulate_keystrokes("enter");
    assert_eq!(route(&workspace, main), Route::Artwork(album, ArtworkKind::Poster));
    settings::click("PushButton own-image", main);
    main.simulate_input("https://images.test/own.jpg");
    main.simulate_keystrokes("enter");
    settings::wait_for("artwork-own", main);
    ask_before_writing(true, main);
    main.simulate_keystrokes("enter");
    settings::wait_for("PushButton confirm-write", main);
    assert!(!folder.join("folder.jpg").exists());
    main.simulate_keystrokes("enter");
    wait(main, "the cover is there", |_, _| folder.join("folder.jpg").exists());
    wait(main, "it is on the page", move |_, cx| {
        !LibraryData::global(cx).find(album).is_some_and(|(_, title)| title.has(Gap::Poster))
    });
}

#[gpui_kit::test]
fn only_an_artist_with_an_own_folder_gets_images(cx: &mut TestAppContext) {
    let (workspace, cx) = start("artist/music-1", cx);
    let page = |link| match to(link) {
        Route::Artist(id) => Route::Artwork(ItemRef::Artist(id), ArtworkKind::Poster),
        _ => panic!(),
    };
    cx.simulate_keystrokes("a");
    assert_eq!(route(&workspace, cx), page("artist/music-1"));
    assert!(is_there("image-0", cx));
    for link in ["artist/music-0", "artist/music-4"] {
        go(&workspace, to(link), cx);
        cx.simulate_keystrokes("a");
        cx.run_until_parked();
        assert_eq!(route(&workspace, cx), to(link));
    }
    // Everything of a gap at once.
    go(&workspace, to("lib/music?gap=poster"), cx);
    assert!(is_there("PushButton primary", cx));
}

#[gpui_kit::test]
fn a_wrong_folder_leads_to_the_rename_of_that_artist(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music", cx);
    let artist = cx.update(|_, cx| {
        let titles = &LibraryData::global(cx).artists(MUSIC).unwrap().titles;
        let is_only_name = |title: &&crate::app::title::Title| title.first_gap() == Some(Gap::Name);
        titles.iter().find(is_only_name).unwrap().item()
    });
    let ItemRef::Artist(id) = artist else { panic!() };
    go(&workspace, Route::Artist(id), cx);
    click("PushButton primary", cx);
    assert_eq!(route(&workspace, cx), Route::Rename(MUSIC, Some([artist].into())));
}

#[gpui_kit::test]
fn a_wrong_name_leads_to_the_rename_of_that_album(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/music?gap=name", cx);
    let count = cx.update(|_, cx| LibraryData::global(cx).shelf(MUSIC).unwrap().gap_count(Gap::Name));
    assert!(count > 0);
    assert_eq!(albums(&workspace, cx), (count, 0));
    click("PushButton primary", cx);
    let Route::Rename(MUSIC, Some(items)) = route(&workspace, cx) else { panic!("{:?}", route(&workspace, cx)) };
    assert_eq!(items.len(), count);
    assert!(is_there("PushButton apply-rename", cx));

    // The first one without another gap before it.
    let album = cx.update(|_, cx| {
        let titles = &LibraryData::global(cx).shelf(MUSIC).unwrap().titles;
        let only_name = |title: &&crate::app::title::Title| {
            title.has(Gap::Name) && ![Gap::Match, Gap::Poster, Gap::Nfo].iter().any(|gap| title.has(*gap))
        };
        titles.iter().find(only_name).unwrap().item()
    });
    let ItemRef::Album(id) = album else { panic!() };
    go(&workspace, Route::Album(id), cx);
    click("PushButton primary", cx);
    assert_eq!(route(&workspace, cx), Route::Rename(MUSIC, Some([album].into())));
}

pub fn track(folder: &Path, file: &str, tags: &audio::Tags<'_>) {
    fs::create_dir_all(folder).unwrap();
    let content = if file.ends_with("flac") { audio::flac(tags, 252) } else { audio::mp3(tags, 40) };
    fs::write(folder.join(file), content).unwrap();
}

/// Shows its new names first.
fn rename_and_take_back(music: &Path, den: AlbumId, main: &mut VisualTestContext) {
    let foxes = music.join("Foxes/Den (2001)");
    let before = fs::read(foxes.join("1.flac")).unwrap();
    main.dispatch_action(ShowRename);
    settings::wait_for("PushButton apply-rename", main);
    main.simulate_keystrokes("enter");
    assert!(foxes.join("1.flac").exists(), "Enter alone never renames");
    main.simulate_keystrokes("cmd-enter");
    settings::wait_for("PushButton undo-rename", main);
    wait(main, "the list knows the new folder and that its name is right", move |_, cx| {
        let (_, title) = LibraryData::global(cx).find(ItemRef::Album(den)).unwrap();
        title.home().folder.starts_with("The Foxes") && !title.has(Gap::Name)
    });
    let den_folder = main.update(|_, cx| {
        let (_, title) = LibraryData::global(cx).find(ItemRef::Album(den)).unwrap();
        music.join(&title.home().folder)
    });
    assert_eq!(fs::read(den_folder.join("01 - Dawn.flac")).unwrap(), before);
    assert!(den_folder.join("album.nfo").exists() && music.join("The Foxes/artist.nfo").exists());
    assert!(!music.join("Foxes").exists());
    settings::click("PushButton undo-rename", main);
    settings::wait_for("history-page", main);
    let den_folder = foxes.join("1.flac");
    wait(main, "the old names are back", move |_, _| den_folder.exists());
    wait(main, "all has ended", |_, cx| LibraryData::global(cx).jobs().iter().all(has_ended));
}

#[gpui_kit::test]
fn a_real_music_library_stands_beside_the_movies(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let music = temp.join("Sound");
    let foxes = music.join("Foxes/Den (2001)");
    let of_foxes = |title, number| [("ARTIST", "Foxes"), ("ALBUM", "Den"), ("TITLE", title), ("TRACKNUMBER", number)];
    track(&foxes, "1.flac", &of_foxes("Dawn", "1"));
    track(&foxes, "2.mp3", &of_foxes("Dusk", "2"));
    // A category that looks like an artist to a media server.
    for artist in ["Bears", "Wolves"] {
        let tags = [("ARTIST", artist), ("ALBUM", artist), ("TITLE", "Howl"), ("TRACKNUMBER", "1")];
        track(&music.join("Pack").join(artist), "1.mp3", &tags);
    }
    fs::write(music.join("Pack/artist.nfo"), "<artist><title>Pack</title></artist>").unwrap();

    let (workspace, main) = start_real(&temp.join("data"), cx);
    let films = add_library(&temp, &["Salt Road (1998)"], main);
    let (_, cx) = settings::open(main);
    settings::click("PushButton add-library", cx);
    settings::choose(&music, cx);
    settings::wait_for("new library", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "the music is there", |_, cx| {
        let library = LibraryData::global(cx).libraries().iter().find(|library| library.kind == LibraryKind::Music);
        library.is_some_and(|library| titles(library.id, cx).len() == 3)
    });
    let id: LibraryId = cx.update(|_, cx| {
        LibraryData::global(cx).libraries().iter().find(|library| library.kind == LibraryKind::Music).unwrap().id
    });
    assert_eq!(cx.update(|_, cx| titles(films, cx).len()), 1);

    let (den, artist) = main.update(|_, cx| {
        let den = titles(id, cx).into_iter().find(|title| title.name() == "Den").unwrap();
        (den.item(), den.artist().unwrap().0)
    });
    let ItemRef::Album(den) = den else { panic!() };
    go(&workspace, Route::Album(den), main);
    settings::wait_for("track-1", main);
    assert!(!is_there("track-2", main) && !is_there("tag-note", main));
    go(&workspace, Route::Artist(artist), main);
    settings::wait_for("album-0", main);
    assert!(!is_there("no-folder", main));

    // Files are only written after a question.
    ask_before_writing(true, main);
    main.simulate_keystrokes("e");
    assert_eq!(route(&workspace, main), Route::Edit(ItemRef::Artist(artist)));
    settings::wait_for("PushButton save", main);
    main.simulate_keystrokes("cmd-a");
    main.simulate_input("The Foxes");
    main.simulate_keystrokes("cmd-s");
    settings::wait_for("PushButton confirm-write", main);
    assert!(!music.join("Foxes/artist.nfo").exists());
    main.simulate_keystrokes("enter");
    wait(main, "the name has another spelling", move |_, cx| {
        LibraryData::global(cx).find(ItemRef::Artist(artist)).is_some_and(|(_, title)| title.name() == "The Foxes")
    });
    settings::wait_for("album-0", main);
    let artist_nfo = fs::read_to_string(music.join("Foxes/artist.nfo")).unwrap();
    assert!(artist_nfo.contains("<title>The Foxes</title>"), "{artist_nfo}");
    go(&workspace, Route::library(id), main);
    main.simulate_keystrokes("cmd-a");
    settings::click("PushButton file-text", main);
    settings::wait_for("PushButton confirm-write", main);
    main.simulate_keystrokes("enter");
    let has_gap = move |cx: &gpui_kit::App| LibraryData::global(cx).shelf(id).unwrap().gap_count(Gap::Nfo) > 0;
    wait(main, "each album has its file", move |_, cx| !has_gap(cx));
    assert!(foxes.join("album.nfo").exists() && music.join("Pack/Bears/album.nfo").exists());
    let of_category = fs::read_to_string(music.join("Pack/artist.nfo")).unwrap();
    assert_eq!(of_category, "<artist><title>Pack</title></artist>");
    ask_before_writing(false, main);
    go(&workspace, Route::Artist(artist), main);
    settings::wait_for("album-0", main);

    // The hint is no problem, and still everybody sees it.
    main.dispatch_action(ToggleActivity);
    settings::wait_for("problem 0", main);
    let log = main.update(|_, cx| (cx.global::<Logbook>().plain(false), cx.global::<Logbook>().plain(true)));
    assert!(log.0.contains("Hint: Pack/artist.nfo: ") && !log.1.contains("artist.nfo"), "{}", log.0);

    // A new track shows on the open page after a scan.
    go(&workspace, Route::Album(den), main);
    settings::wait_for("track-1", main);
    track(&foxes, "3.mp3", &of_foxes("Night", "3"));
    main.update(|_, cx| Backend::app(cx)).unwrap().start_scan(id);
    settings::wait_for("track-2", main);
    wait(main, "all has ended", |_, cx| LibraryData::global(cx).jobs().iter().all(has_ended));

    rename_and_take_back(&music, den, main);

    // The page of an artist whose albums are deleted says so.
    go(&workspace, Route::Artist(artist), main);
    settings::wait_for("album-0", main);
    fs::remove_dir_all(music.join("Foxes")).unwrap();
    main.update(|_, cx| Backend::app(cx)).unwrap().start_scan(id);
    settings::wait_for("PushButton leave", main);
    assert!(!is_there("album-0", main));
}
