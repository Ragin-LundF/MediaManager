use std::fs;
use std::time::Duration;

use gpui_kit::{BorrowAppContext as _, Modifiers, TestAppContext, VisualTestContext};
use mm_domain::profile::MediaServer;
use mm_domain::servers::{ServerConnection, ServerUser};

use super::harness::{start, wait};
use super::movie::titles;
use super::providers::matching_library;
use super::settings::{click, click_end, open, show, wait_for};
use super::test_server::{Reply, TestServer};
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::Group;

fn type_into(field: &'static str, text: &str, cx: &mut VisualTestContext) {
    click(field, cx);
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_server_is_set_up_and_tested(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (_, _, _, main) = matching_library(folder.path(), &["Heat"], cx);
    let server = TestServer::start(vec![
        Reply::ok("/System/Info", r#"{"ServerName":"Attic"}"#),
        Reply::ok("/Library/VirtualFolders", r#"[{"Name":"Films","Locations":["/data/films"]}]"#),
    ]);
    let (view, cx) = open(main);
    show(&view, Group::Connections, cx);
    assert!(cx.debug_bounds("row connect.jellyfin_key").is_none(), "nothing to say without an address");
    let stored = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.global::<SettingsModel>().0.servers.get(&MediaServer::Jellyfin).cloned())
    };
    // Neither half an address nor one with a password.
    type_into("address connect.jellyfin", "http://me:secret@nas", cx);
    assert_eq!(stored(cx), None);
    cx.simulate_keystrokes("enter");
    assert_eq!(stored(cx), None);
    wait_for("problem", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input(&server.url);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    assert!(cx.debug_bounds("row connect.jellyfin_key").is_some());

    // Looked for under the path of this computer, which the server does not know.
    wait_for("problem", cx);

    type_into("path Jellyfin 0", "/data/films", cx);
    assert!(stored(cx).unwrap().paths.is_empty(), "not while it is typed");
    click("address connect.jellyfin", cx);
    assert!(cx.debug_bounds("problem").is_none(), "that was about the old path");
    let known = stored(cx).unwrap();
    assert_eq!((known.address, known.paths[0].there.as_str()), (server.url.clone(), "/data/films"));
}

#[gpui_kit::test]
fn what_kodi_knows_is_taken_over_only_after_a_yes(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("Films/Heat")).unwrap();
    let nfo = r#"<movie><title>Heat</title><uniqueid type="tmdb" default="true">949</uniqueid></movie>"#;
    fs::write(folder.path().join("Films/Heat/movie.nfo"), nfo).unwrap();
    let (_, library, _, main) = matching_library(folder.path(), &["Heat"], cx);
    let answer = r#"{"id":1,"jsonrpc":"2.0","result":{"movies":[{"movieid":1,"playcount":2,"lastplayed":"","uniqueid":{"tmdb":"949"}}],"tvshows":[],"episodes":[]}}"#;
    let server = TestServer::start(vec![Reply::ok("/jsonrpc", answer)]);
    let (view, cx) = open(main);
    show(&view, Group::Connections, cx);
    type_into("address connect.kodi", &server.url, cx);
    cx.simulate_keystrokes("enter");
    // The settings are saved after a moment.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(200));

    click_end("row connect.kodi_import", 30., cx);
    wait_for("dialog-0", cx);
    // It comes in with a movement.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let is_watched = move |cx: &gpui_kit::App| titles(library, cx).iter().any(crate::app::title::Title::is_watched);
    assert!(!cx.update(|_, cx| is_watched(cx)));
    let question = cx.debug_bounds("dialog-0").expect("the question");
    let confirm = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(confirm, Modifiers::none());
    wait(cx, "Heat is watched", move |_, cx| is_watched(cx));
    assert_eq!(fs::read_to_string(folder.path().join("Films/Heat/movie.nfo")).unwrap(), nfo);
}

#[gpui_kit::test]
fn what_a_user_of_jellyfin_has_watched_is_taken_over(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("Films/Heat")).unwrap();
    let nfo = r#"<movie><title>Heat</title><uniqueid type="tmdb" default="true">949</uniqueid></movie>"#;
    fs::write(folder.path().join("Films/Heat/movie.nfo"), nfo).unwrap();
    let (_, library, _, main) = matching_library(folder.path(), &["Heat"], cx);
    let played = |name: &str, id: &str| {
        format!(r#"{{"Id":"{id}","Name":"{name}","ProviderIds":{{"Tmdb":"{id}"}},"UserData":{{"Played":true}}}}"#)
    };
    let movies = format!(r#"{{"Items":[{},{}],"TotalRecordCount":2}}"#, played("Heat", "949"), played("Alien", "348"));
    let both = Reply::ok("/Users", r#"[{"Id":"anna","Name":"Anna"},{"Id":"ben","Name":"Ben"}]"#);
    let server = TestServer::start(vec![
        Reply::ok("/System/Info", r#"{"ServerName":"Attic"}"#),
        Reply::ok("/Library/VirtualFolders", "[]"),
        // Two for the first try without a user, one for the comparison. Then Ben is gone.
        both.clone(),
        both.clone(),
        both,
        Reply::ok("/Users", r#"[{"Id":"anna","Name":"Anna"}]"#),
        Reply::ok("/Items?UserId=ben&IncludeItemTypes=Movie", &movies),
        Reply::ok("/Items?UserId=ben", r#"{"Items":[],"TotalRecordCount":0}"#),
    ]);
    let (view, cx) = open(main);
    show(&view, Group::Connections, cx);
    type_into("address connect.jellyfin", &server.url, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let user = |cx: &mut VisualTestContext| {
        let servers = cx.update(|_, cx| cx.global::<SettingsModel>().0.servers.clone());
        servers[&MediaServer::Jellyfin].user.as_ref().map(|user| user.name.clone())
    };
    let compare = |cx: &mut VisualTestContext| click_end("row connect.jellyfin_import", 30., cx);
    compare(cx);
    wait_for("problem", cx);
    assert_eq!(user(cx), None);
    click_end("row connect.jellyfin_user", 30., cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert_eq!(user(cx).as_deref(), Some("Ben"));
    assert!(cx.debug_bounds("problem").is_none());

    compare(cx);
    wait_for("dialog-0", cx);
    // It comes in with a movement.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let is_watched = move |cx: &gpui_kit::App| titles(library, cx).iter().any(crate::app::title::Title::is_watched);
    assert!(!cx.update(|_, cx| is_watched(cx)));
    let question = cx.debug_bounds("dialog-0").expect("the question");
    let confirm = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(confirm, Modifiers::none());
    wait(cx, "Heat is watched", move |_, cx| is_watched(cx));

    cx.executor().advance_clock(Duration::from_secs(1));
    click("PushButton show-missing", cx);
    assert!(cx.debug_bounds("missing titles").is_some());
    click("PushButton copy-missing", cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Alien"));

    compare(cx);
    wait_for("problem", cx);
    assert_eq!(user(cx), None, "the next one has to be chosen");
    assert!(server.targets().iter().all(|target| target.starts_with('/')), "only read: {:?}", server.targets());
}

#[gpui_kit::test]
fn what_was_compared_for_another_user_address_or_key_is_not_offered(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("Films/Heat")).unwrap();
    let nfo = r#"<movie><title>Heat</title><uniqueid type="tmdb" default="true">949</uniqueid></movie>"#;
    fs::write(folder.path().join("Films/Heat/movie.nfo"), nfo).unwrap();
    let (.., main) = matching_library(folder.path(), &["Heat"], cx);
    let heat = r#"{"Items":[{"Id":"1","Name":"Heat","ProviderIds":{"Tmdb":"949"},"UserData":{"Played":true}}],"TotalRecordCount":1}"#;
    let movies = "/Items?UserId=ben&IncludeItemTypes=Movie";
    let server = TestServer::start(vec![
        Reply::ok("/Users", r#"[{"Id":"anna","Name":"Anna"},{"Id":"ben","Name":"Ben"}]"#),
        Reply::ok(movies, heat).after(Duration::from_millis(500)),
        Reply::ok("/Items", r#"{"Items":[],"TotalRecordCount":0}"#),
    ]);
    let (view, cx) = open(main);
    let connect = |address: &str, user: &str, cx: &mut VisualTestContext| {
        let user = Some(ServerUser { id: user.to_lowercase(), name: user.to_owned() });
        let connection = ServerConnection { address: address.to_owned(), user, ..ServerConnection::default() };
        cx.update(|_, cx| {
            cx.update_global::<SettingsModel, _>(|model, _| {
                drop(model.0.servers.insert(MediaServer::Jellyfin, connection));
            });
        });
        cx.run_until_parked();
    };
    connect(&server.url, "Ben", cx);
    show(&view, Group::Connections, cx);
    wait_for("PushButton remove-key", cx);
    for (count, change) in ["user", "address", "key"].into_iter().enumerate() {
        connect(&server.url, "Ben", cx);
        click_end("row connect.jellyfin_import", 30., cx);
        wait(cx, "it is asked", |_, _| {
            server.targets().iter().filter(|target| target.starts_with(movies)).count() > count
        });
        match change {
            "user" => connect(&server.url, "Anna", cx),
            "address" => connect("http://127.0.0.1:9", "Ben", cx),
            _ => {
                // "Remove" stands before "Replace".
                click_end("row connect.jellyfin_key", 170., cx);
                wait_for("entry connect.jellyfin_key", cx);
            }
        }
        for _ in 0..500 {
            cx.run_until_parked();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            if cx.debug_bounds("PushButton stop-comparing").is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cx.debug_bounds("PushButton stop-comparing").is_none(), "{change}: it has ended");
        assert!(cx.debug_bounds("dialog-0").is_none(), "{change}: nothing is offered");
        assert!(cx.debug_bounds("problem").is_none(), "{change}: and nothing went wrong");
    }
}

/// Asks for a code that is valid for `seconds`, and waits until `selector` is there. Gives how often Trakt was asked.
fn log_in(seconds: u32, replies: Vec<Reply>, selector: &'static str, cx: &mut TestAppContext) -> usize {
    let folder = tempfile::tempdir().unwrap();
    let (_, _, world, main) = matching_library(folder.path(), &["Heat"], cx);
    let code = format!(
        r#"{{"device_code":"d","user_code":"AB12","verification_url":"https://trakt.tv/activate","expires_in":{seconds},"interval":1}}"#
    );
    let mut all = vec![Reply::ok("/oauth/device/code", &code), Reply::ok("/oauth/revoke", "")];
    all.extend(replies);
    let server = TestServer::start(all);
    *world.trakt.lock().unwrap() = Some(server.url.clone());
    let (view, cx) = open(main);
    show(&view, Group::Connections, cx);
    // The keychain of the tests has everything.
    wait_for("PushButton log-out", cx);
    click("PushButton log-out", cx);
    // It is there but off until the logout is done.
    while !server.targets().iter().any(|target| target.contains("/oauth/device/code")) {
        wait_for("PushButton log-in", cx);
        click("PushButton log-in", cx);
        std::thread::sleep(Duration::from_millis(20));
    }
    wait_for(selector, cx);
    server.targets().iter().filter(|target| target.contains("/oauth/device/token")).count()
}

#[gpui_kit::test]
fn a_login_survives_a_bad_connection(cx: &mut TestAppContext) {
    let token = |status| Reply::status("/oauth/device/token", status);
    let done = r#"{"access_token":"a","refresh_token":"r","expires_in":604800}"#;
    let replies = vec![token(503), token(429), token(400), Reply::ok("/oauth/device/token", done)];
    assert_eq!(log_in(600, replies, "PushButton log-out", cx), 4);
}

#[gpui_kit::test]
fn a_login_ends_with_its_code(cx: &mut TestAppContext) {
    let asked = log_in(3, vec![Reply::status("/oauth/device/token", 400)], "problem", cx);
    assert!(asked <= 2, "{asked}");
}

#[gpui_kit::test]
fn the_demo_asks_nobody(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Connections, cx);
    click_end("row connect.trakt_sync", 30., cx);
    assert!(cx.debug_bounds("problem").is_some());
}
