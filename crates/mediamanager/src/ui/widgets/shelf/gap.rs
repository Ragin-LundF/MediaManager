use crate::app::i18n::t;
use crate::app::title::Gap;

pub fn gap_text(gap: Gap) -> &'static str {
    match gap {
        Gap::Episodes => t("gap.episodes"),
        Gap::Match => t("gap.match"),
        Gap::Poster => t("gap.poster"),
        Gap::Nfo => t("gap.nfo"),
        Gap::Name => t("gap.name"),
        Gap::Backdrop => t("gap.backdrop"),
    }
}

pub fn gap_icon(gap: Gap) -> &'static str {
    match gap {
        Gap::Episodes => "gap",
        Gap::Match => "sleeve",
        Gap::Poster => "image",
        Gap::Nfo => "file-text",
        Gap::Name => "text-cursor-input",
        Gap::Backdrop => "images",
    }
}
