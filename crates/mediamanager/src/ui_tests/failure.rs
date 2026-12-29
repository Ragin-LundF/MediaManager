use std::path::Path;
use std::time::Duration;

use gpui_kit::TestAppContext;
use mm_domain::settings::{Settings, UiLanguage};

use crate::app::backend::{self, Refused};
use crate::app::i18n::t;
use crate::failure::{Failure, show};

fn start(failure: Failure, cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut settings = Settings::default();
        settings.appearance.language = UiLanguage::English;
        show(failure, settings, cx);
    });
    wait(cx, TestAppContext::has_pending_prompt);
}

fn wait(cx: &mut TestAppContext, is_done: impl Fn(&TestAppContext) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if is_done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("it does not happen");
}

#[gpui_kit::test]
fn a_backup_helps_when_the_library_is_damaged(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (data, backup) = (temp.path().join("data"), temp.path().join("mine.backup"));
    let open = |data: &Path| mm_app::App::open(data, &temp.path().join("data.config"));
    let (app, _) = open(&data).unwrap();
    gpui_kit::block_on(app.back_up(backup.clone())).unwrap();
    drop(app);
    std::fs::write(data.join("./library.db"), "no database").unwrap();
    let error = open(&data).err().unwrap();
    start(Failure::Unopened(error, data.clone()), cx);

    let choose = |file: &'static str, cx: &mut TestAppContext| {
        cx.simulate_prompt_answer(t("start.restore"));
        cx.run_until_parked();
        cx.simulate_path_prompt_response(|_| Some(vec![temp.path().join(file)]));
    };
    choose("data/library.db", cx);
    wait(cx, |cx| cx.pending_prompt().is_some_and(|(_, text)| text == t("error.unusable_backup")));
    choose("mine.backup", cx);
    wait(cx, |_| data.join("restore/library.db").exists());
    assert_eq!(open(&data).unwrap().0.restored(), Some(mm_app::Restored::Done));
    assert!(backup.exists());
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_library_that_the_drive_does_not_give_is_no_reason_for_a_backup(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let open = || mm_app::App::open(&data, &temp.path().join("data.config"));
    drop(open().unwrap());
    std::fs::set_permissions(data.join("./library.db"), std::fs::Permissions::from_mode(0o000)).unwrap();
    start(Failure::Unopened(open().err().unwrap(), data.clone()), cx);
    let (_, text) = cx.pending_prompt().unwrap();
    assert_eq!(text, t("error.data_folder"));
}

#[gpui_kit::test]
fn a_portable_folder_asks_once(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("MediaManager-Data");
    std::fs::create_dir(&data).unwrap();
    let is_confirmed = || mm_app::is_folder_confirmed(&backend::config_folder(&data), &data).unwrap();
    start(Failure::Refused(Refused::Unconfirmed(data.clone())), cx);
    assert!(cx.pending_prompt().unwrap().1.contains(data.to_str().unwrap()));
    assert!(!is_confirmed());
    cx.simulate_prompt_answer(t("portable.use"));
    wait(cx, |_| is_confirmed());
}
