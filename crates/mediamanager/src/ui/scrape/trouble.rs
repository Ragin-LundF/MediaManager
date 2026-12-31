//! Why no answer came from the metadata sources, and the way out.

use gpui_kit::{App, IntoElement as _, SharedString, Window};
use mm_app::{Error, ProviderError};

use crate::app::backend::error_text;
use crate::app::i18n::t;
use crate::ui::settings;
use crate::ui::widgets::controls::PushButton;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A key is missing or refused.
    Key,
    Offline,
    /// Too many requests, by the app or by all others; it is over soon.
    Busy,
    /// Nobody knows yet which title it is.
    NoMatch,
    Other(SharedString),
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        match error {
            Error::Provider(ProviderError::MissingKey | ProviderError::RejectedKey) => Self::Key,
            Error::Provider(ProviderError::Offline | ProviderError::Unavailable) => Self::Offline,
            Error::Provider(ProviderError::RateLimited | ProviderError::Busy) => Self::Busy,
            Error::NoMatch => Self::NoMatch,
            error => Self::Other(error_text(&error).into()),
        }
    }
}

impl Trouble {
    /// What is wrong, and what to do.
    pub fn texts(&self) -> (&'static str, SharedString) {
        self.texts_for(false)
    }

    /// Music has other sources.
    pub fn texts_for(&self, is_music: bool) -> (&'static str, SharedString) {
        let (title, text) = match self {
            Self::Key if is_music => ("match.no_music_source", "match.no_music_source_text"),
            Self::Offline if is_music => ("match.music_offline", "match.offline_text"),
            Self::Busy if is_music => ("match.music_busy", "match.busy_text"),
            Self::Key => ("match.no_key", "match.no_key_text"),
            Self::Offline => ("match.offline", "match.offline_text"),
            Self::Busy => ("match.busy", "match.busy_text"),
            Self::NoMatch => ("artwork.no_match", "artwork.no_match_text"),
            Self::Other(text) => return (t("match.failed"), text.clone()),
        };
        (t(title), t(text).into())
    }

    /// The button that leads out. `try_again` asks the source once more.
    pub fn way_out(&self, try_again: impl Fn(&mut Window, &mut App) + 'static) -> gpui_kit::AnyElement {
        let button = match self {
            Self::Key => PushButton::new("open-settings", t("match.open_settings"))
                .with_icon("settings")
                .on_click(|_, _, cx| settings::open(cx)),
            _ => PushButton::new("try-again", t("common.try_again"))
                .with_icon("refresh-cw")
                .on_click(move |_, window, cx| try_again(window, cx)),
        };
        button.large().into_any_element()
    }
}
