//! What a library says when there are no titles to show, or something is wrong.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::jobs::JobKind;
use mm_domain::library::Library;

use super::LibraryView;
use crate::app::arrange::Filter;
use crate::app::backend::{self, has_ended};
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::library_data::{Job, LibraryData, Trouble};
use crate::app::listing::Listing;
use crate::app::title::Gap;
use crate::ui::jobs::{job_text, percent, state_text};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};
use crate::ui::widgets::{empty, leader};

/// A line above the titles when they are shown, but cannot be changed: the drive is away.
pub fn drive_notice(library: LibraryId, cx: &App) -> Option<impl IntoElement + use<>> {
    let Some(Trouble::DriveMissing { folder, .. }) = LibraryData::global(cx).trouble(library) else {
        return None;
    };
    let folder = folder.display().to_string();
    let theme = theme(cx);
    Some(
        div()
            .id("notice")
            .debug_selector(|| "notice".into())
            .role(Role::Status)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .py(px(9.))
            .px(px(20.))
            .bg(theme.colors.error_soft)
            .border_b_1()
            .border_color(theme.colors.line)
            .child(icon("hard-drive", px(16.)).text_color(theme.colors.error))
            .child(div().flex_1().min_w_0().child(tr("library.drive_missing", &[("path", &folder)])))
            .child(scan_button("notice-scan", t("common.try_again"), false, library, cx)),
    )
}

pub fn scan_button(id: &'static str, label: &'static str, large: bool, library: LibraryId, cx: &App) -> AnyElement {
    let scan = Command::Scan(library);
    PushButton::new(id, label)
        .with_icon("refresh-cw")
        .when(large, PushButton::large)
        .hint(commands::obstacle(&scan, library, cx))
        .on_click(move |_, window, cx| commands::run(scan.clone(), window, cx))
        .into_any_element()
}

impl LibraryView {
    pub(super) fn nothing(&self, library: &Library, cx: &mut Context<Self>) -> AnyElement {
        let data = LibraryData::global(cx);
        let is_music = self.listing(cx).is_music();
        // The filter speaks for the open folder only.
        let open = self.open_folder().filter(|open| open.path(&library.roots).len() > 1);
        let open = open.and_then(|open| open.name(&library.roots));
        let name: &str = open.as_deref().unwrap_or(&library.name);
        if self.shelf(cx).is_none() {
            return match data.trouble(self.library) {
                Some(Trouble::NotLoaded) => {
                    empty(t("library.not_loaded"), t("library.not_loaded_text"), false, Vec::new(), cx)
                        .into_any_element()
                }
                _ => empty(t("library.loading"), "", true, Vec::new(), cx).into_any_element(),
            };
        }
        if !self.is_arranged {
            // For a few milliseconds.
            return div().flex_1().into_any_element();
        }
        if self.titles.is_empty() {
            let is_scan = |job: &&Job| job.progress.kind == JobKind::Scan && job.library == Some(self.library);
            if let Some(scan) = data.jobs().iter().filter(is_scan).find(|job| !has_ended(job)) {
                let progress = div()
                    .debug_selector(|| "reading".into())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(leader(percent(scan), cx))
                    .child(state_text(scan))
                    .into_any_element();
                return empty(&job_text(scan, cx), t("library.reading"), true, vec![progress], cx).into_any_element();
            }
            if backend::has_news(self.library, cx) {
                return empty(t("library.loading"), "", true, Vec::new(), cx).into_any_element();
            }
            let folders: Vec<String> = library.roots.iter().map(|root| root.path.display().to_string()).collect();
            let text =
                tr(if is_music { "music.empty_text" } else { "library.empty_text" }, &[("path", &folders.join(", "))]);
            let scan = scan_button("empty-scan", t("library.scan"), true, self.library, cx);
            return empty(t(if is_music { "music.empty" } else { "library.empty" }), &text, true, vec![scan], cx)
                .into_any_element();
        }
        if self.filter.is_empty() {
            return empty(t("library.all_hidden"), t("library.all_hidden_text"), true, Vec::new(), cx)
                .into_any_element();
        }
        let show_all = PushButton::new("show-all", t("library.show_all"))
            .on_click(cx.listener(|view, _, _, cx| view.set_filter(Filter::default(), cx)))
            .into_any_element();
        if self.filter.text.is_empty() && self.filter.criteria.is_empty() {
            let text = tr(
                self.filter.gap.map_or("library.no_gaps_text", |gap| closed_key(gap, self.listing(cx))),
                &[("name", &name)],
            );
            empty(t("library.no_gaps"), &text, false, vec![show_all], cx).into_any_element()
        } else {
            let text = if self.filter.criteria.is_empty() && self.filter.gap.is_none() {
                tr("library.none_fits_text", &[("name", &name), ("q", &self.filter.text)])
            } else {
                tr("library.none_fits_filter", &[("name", &name)])
            };
            empty(t("library.none_fits"), &text, false, vec![show_all], cx).into_any_element()
        }
    }
}

fn closed_key(gap: Gap, listing: Listing) -> &'static str {
    match gap {
        Gap::Damaged => "library.closed_damaged",
        Gap::Match if listing.is_music() => "music.closed_match",
        Gap::Nfo if listing.is_music() => "music.closed_nfo",
        Gap::Poster if listing == Listing::Albums => "music.closed_cover",
        Gap::Poster if listing == Listing::Artists => "music.closed_picture",
        Gap::Match => "library.closed_match",
        Gap::Poster => "library.closed_poster",
        Gap::Nfo => "library.closed_nfo",
        Gap::Name => "library.closed_name",
        Gap::Backdrop => "library.closed_backdrop",
        Gap::Episodes => "library.closed_episodes",
        Gap::Tags => "music.closed_tags",
    }
}
