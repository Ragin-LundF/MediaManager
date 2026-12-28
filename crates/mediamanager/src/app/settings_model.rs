//! The settings as the app-wide GPUI global.

use gpui_kit::{App, Global};
use mm_domain::settings::{Settings, UiLanguage};

use crate::app::i18n;

pub struct SettingsModel(pub Settings);

impl Global for SettingsModel {}

/// Makes `settings` the current ones. Call it before anything shows text.
pub fn init(settings: Settings, cx: &mut App) {
    cx.set_global(SettingsModel(settings));
    apply(cx);
}

/// Puts the current settings into effect. Call it after every change of them.
pub fn apply(cx: &App) {
    use_language(cx.global::<SettingsModel>().0.appearance.language);
}

pub fn use_language(language: UiLanguage) {
    i18n::use_german(is_german(language, sys_locale::get_locale().as_deref()));
}

fn is_german(language: UiLanguage, system_locale: Option<&str>) -> bool {
    match language {
        UiLanguage::English => false,
        UiLanguage::German => true,
        UiLanguage::System => system_locale.is_some_and(|locale| locale.split(['-', '_']).next() == Some("de")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_language_counts_only_without_an_explicit_choice() {
        assert!(is_german(UiLanguage::System, Some("de-AT")));
        assert!(!is_german(UiLanguage::System, Some("fr-FR")));
        assert!(!is_german(UiLanguage::System, None));
        assert!(!is_german(UiLanguage::English, Some("de-DE")));
        assert!(is_german(UiLanguage::German, Some("en-US")));
    }
}
