use std::fs;
use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use mm_domain::profile::MediaServer;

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
