//! OpenSubtitles.com: the key and account of the user, the languages, and what the account has left.

use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    Task, Window, div, px,
};

use super::key::{KeyChanged, KeyField, SUBTITLE_ACCOUNT, SUBTITLES};
use super::subtitle_language_choices;
use crate::app::backend::Backend;
use crate::app::i18n::{language, t, tr};
use crate::ui::extras::subtitle_error;
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::general::chip;
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::{PushButton, select};

pub struct SubtitleRows {
    keys: [Entity<KeyField>; 2],
    /// What the server said last, or what went wrong.
    quota: Option<Result<String, String>>,
    asking: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl SubtitleRows {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keys = [&SUBTITLES, &SUBTITLE_ACCOUNT].map(|service| cx.new(|cx| KeyField::new(service, window, cx)));
        let subscriptions = keys.each_ref().map(|key| {
            cx.subscribe(key, |rows, _, _: &KeyChanged, cx| {
                // It was about the account before.
                (rows.quota, rows.asking) = (None, None);
                cx.notify();
            })
        });
        Self { keys, quota: None, asking: None, _subscriptions: subscriptions }
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(app) = Backend::app(cx) else { return };
        self.asking = Some(cx.spawn(async move |rows, cx| {
            let quota = app.subtitle_quota().await;
            let _ = rows.update(cx, |rows, cx| {
                let text = |quota: mm_app::SubtitleQuota| {
                    tr("subtitle.left_of", &[("n", &quota.left), ("all", &quota.per_day)])
                };
                rows.quota = Some(quota.map(text).map_err(|error| subtitle_error(&error)));
                rows.asking = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn quota_row(&self, cx: &mut Context<Self>) -> SettingRow {
        let row = SettingRow::new("settings.subtitle_quota");
        let ask = PushButton::new("ask-quota", t("settings.ask_quota"))
            .disabled(self.asking.is_some())
            .hint(Backend::app(cx).is_none().then(|| t("command.demo")))
            .on_click(cx.listener(|rows, _, _, cx| rows.ask(cx)));
        let row = match &self.quota {
            _ if self.asking.is_some() => row.detail(tr("settings.key_testing", &[("name", &SUBTITLES.name)])),
            Some(Ok(left)) => row.detail(left.clone()),
            Some(Err(problem)) => row.problem(Some(problem.clone())),
            None => row.detail(t("settings.subtitle_quota_detail")),
        };
        row.control(ask)
    }
}

fn languages(cx: &Context<SubtitleRows>) -> SettingRow {
    let title = "settings.subtitle_languages";
    let chips = settings(cx).subtitles.languages.iter().map(|code| {
        let gone = code.clone();
        let remove = move |_: &mut Window, cx: &mut gpui_kit::App| {
            change_settings(cx, |settings| settings.subtitles.languages.retain(|code| *code != gone));
        };
        chip(&SharedString::from(language(code)), remove, cx)
    });
    let chips: Vec<_> = chips.collect();
    let choices = subtitle_language_choices("", |code, cx| {
        change_settings(cx, |settings| {
            let languages = &mut settings.subtitles.languages;
            if !languages.iter().any(|known| known == code) {
                languages.push(code.to_owned());
            }
        });
    });
    let add = select(title, t("settings.add_language"), choices, cx);
    SettingRow::new(title)
        .detail(t("settings.subtitle_languages_detail"))
        .below(div().flex().flex_wrap().gap(px(8.)).children(chips).child(add))
}

impl Render for SubtitleRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(self.keys.clone()).child(self.quota_row(cx)).child(languages(cx))
    }
}
