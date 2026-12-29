use crate::app::i18n::t;
use crate::app::listing::Listing;
use crate::app::title::Gap;

/// `listing` decides what a missing picture is called.
pub fn gap_text(gap: Gap, listing: Listing) -> &'static str {
    match gap {
        Gap::Damaged => t("gap.damaged"),
        Gap::Episodes => t("gap.episodes"),
        Gap::Match => t("gap.match"),
        Gap::Poster if listing == Listing::Albums => t("gap.cover"),
        Gap::Poster if listing == Listing::Artists => t("gap.picture"),
        Gap::Poster => t("gap.poster"),
        Gap::Nfo => t("gap.nfo"),
        Gap::Name => t("gap.name"),
        Gap::Backdrop => t("gap.backdrop"),
        Gap::Tags => t("gap.tags"),
    }
}

pub fn gap_icon(gap: Gap) -> &'static str {
    match gap {
        Gap::Damaged => "triangle-alert",
        Gap::Episodes => "gap",
        Gap::Match => "sleeve",
        Gap::Poster => "image",
        Gap::Nfo => "file-text",
        Gap::Name => "text-cursor-input",
        Gap::Backdrop => "images",
        Gap::Tags => "tags",
    }
}
