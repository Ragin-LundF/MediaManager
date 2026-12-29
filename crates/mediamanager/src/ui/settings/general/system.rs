//! System: the question before files are written, scanning, the tool for technical data, and where the app keeps its
//! own data.

use std::path::PathBuf;

use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, PathPromptOptions, Render, Styled as _,
    Window, div, px,
};
use mm_domain::settings::{ScanInterval, Settings};

use super::backup::BackupRows;
use super::offline::OfflineRows;
use super::tag_backups::TagBackups;
use super::word_list::WordList;
use crate::app::backend::Backend;
use crate::app::i18n::t;
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::{SettingRow, section};
use crate::ui::widgets::controls::{PushButton, Segment, segments, toggle};

pub struct SystemPane {
    skipped: Entity<WordList>,
    bad_words: Entity<WordList>,
    offline: Entity<OfflineRows>,
    backups: Entity<BackupRows>,
    tag_backups: Entity<TagBackups>,
}

impl SystemPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let skipped = cx.new(|cx| {
            WordList::new(
                "settings.skipped_folders",
                "settings.skipped_folders_detail",
                |settings| &mut settings.scan.skipped_folders,
                window,
                cx,
            )
        });
        let bad_words = cx.new(|cx| {
            WordList::new(
                "settings.bad_words",
                "settings.bad_words_detail",
                |settings| &mut settings.scan.bad_words,
                window,
                cx,
            )
        });
        let (offline, backups) = (cx.new(OfflineRows::new), cx.new(BackupRows::new));
        Self { skipped, bad_words, offline, backups, tag_backups: cx.new(TagBackups::new) }
    }
}

impl Render for SystemPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(section(t("settings.media_files"), cx))
            .child(ask_before_writing(cx))
            .child(delete_without_trash(cx))
            .child(write_mp3_tags(cx))
            .child(self.tag_backups.clone())
            .child(section(t("settings.scanning"), cx))
            .child(at_start(cx))
            .child(watch_folders(cx))
            .child(interval(cx))
            .child(self.skipped.clone())
            .child(self.bad_words.clone())
            .child(section(t("settings.tools"), cx))
            .child(ffprobe(cx))
            .child(ytdlp(cx))
            .child(section(t("settings.offline"), cx))
            .child(self.offline.clone())
            .child(section(t("settings.backups"), cx))
            .child(self.backups.clone())
            .child(section(t("settings.about"), cx))
            .child(SettingRow::new("settings.deleted_files").detail(t("settings.deleted_files_detail")))
            .child(log(cx))
            .child(SettingRow::new("settings.version").control(env!("CARGO_PKG_VERSION")))
    }
}

fn ask_before_writing(cx: &App) -> SettingRow {
    let key = "settings.ask_before_writing";
    let switch = toggle(key, t(key), settings(cx).ask_before_writing, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.ask_before_writing = *on));
    SettingRow::new(key).detail(t("settings.ask_before_writing_detail")).control(switch)
}

fn delete_without_trash(cx: &App) -> SettingRow {
    let key = "settings.delete_without_trash";
    let switch = toggle(key, t(key), settings(cx).delete_without_trash, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.delete_without_trash = *on));
    SettingRow::new(key).detail(t("settings.delete_without_trash_detail")).control(switch)
}

fn write_mp3_tags(cx: &App) -> SettingRow {
    let key = "settings.write_mp3_tags";
    let switch = toggle(key, t(key), settings(cx).write_mp3_tags, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.write_mp3_tags = *on));
    SettingRow::new(key).detail(t("settings.write_mp3_tags_detail")).control(switch)
}

fn at_start(cx: &App) -> SettingRow {
    let key = "settings.scan_at_start";
    let switch = toggle(key, t(key), settings(cx).scan.at_start, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.scan.at_start = *on));
    SettingRow::new(key).detail(t("settings.scan_at_start_detail")).control(switch)
}

fn watch_folders(cx: &App) -> SettingRow {
    let key = "settings.watch_folders";
    let switch = toggle(key, t(key), settings(cx).scan.watch_folders, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.scan.watch_folders = *on));
    SettingRow::new(key).detail(t("settings.watch_folders_detail")).control(switch)
}

fn interval(cx: &App) -> SettingRow {
    let key = "settings.scan_interval";
    let current = settings(cx).scan.interval;
    let choice = |interval, key| {
        Segment::new(t(key), interval == current, move |_, cx| {
            change_settings(cx, |settings| settings.scan.interval = interval);
        })
    };
    let choices = vec![
        choice(ScanInterval::Off, "settings.interval_off"),
        choice(ScanInterval::Hourly, "settings.interval_hour"),
        choice(ScanInterval::SixHours, "settings.interval_six_hours"),
        choice(ScanInterval::Daily, "settings.interval_day"),
    ];
    let control = segments("scan-interval", t(key), choices, cx);
    SettingRow::new(key).detail(t("settings.scan_interval_detail")).control(control)
}

fn ffprobe(cx: &App) -> SettingRow {
    let path = settings(cx).scan.ffprobe_path.as_ref();
    let reset = path.map(|_| {
        PushButton::new("reset-ffprobe", t("settings.find_itself"))
            .quiet()
            .on_click(|_, _, cx| change_settings(cx, |settings| settings.scan.ffprobe_path = None))
    });
    let choose = PushButton::new("choose-ffprobe", t("settings.choose")).on_click(|_, _, cx| {
        choose_tool(|settings| &mut settings.scan.ffprobe_path, cx);
    });
    let detail = match path {
        Some(path) => path.display().to_string(),
        None => t("settings.ffprobe_detail").to_owned(),
    };
    SettingRow::new("settings.ffprobe").detail(detail).control(div().flex().gap(px(8.)).children(reset).child(choose))
}

fn ytdlp(cx: &App) -> SettingRow {
    let path = settings(cx).trailers.ytdlp_path.as_ref();
    let reset = path.map(|_| {
        PushButton::new("reset-ytdlp", t("settings.find_itself"))
            .quiet()
            .on_click(|_, _, cx| change_settings(cx, |settings| settings.trailers.ytdlp_path = None))
    });
    let choose = PushButton::new("choose-ytdlp", t("settings.choose")).on_click(|_, _, cx| {
        choose_tool(|settings| &mut settings.trailers.ytdlp_path, cx);
    });
    let detail = match path {
        Some(path) => path.display().to_string(),
        None => t("settings.ytdlp_detail").to_owned(),
    };
    SettingRow::new("settings.ytdlp").detail(detail).control(div().flex().gap(px(8.)).children(reset).child(choose))
}

fn log(cx: &App) -> SettingRow {
    let file = Backend::log_file(cx);
    let show = PushButton::new("show-log", t("settings.show_log"))
        .hint(file.is_none().then(|| t("command.demo")))
        .on_click(move |_, _, cx| {
            if let Some(file) = &file {
                cx.reveal_path(file);
            }
        });
    SettingRow::new("settings.log").detail(t("settings.log_detail")).control(show)
}

/// Asks for the program whose place is `part` of the settings.
fn choose_tool(part: fn(&mut Settings) -> &mut Option<PathBuf>, cx: &mut App) {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t("add_library.choose").into()),
    };
    let chosen = cx.prompt_for_paths(options);
    cx.spawn(async move |cx| {
        // No answer means the same as cancelling.
        let path = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
        if let Some(path) = path {
            cx.update(|cx| change_settings(cx, |settings| *part(settings) = Some(path)));
        }
    })
    .detach();
}
