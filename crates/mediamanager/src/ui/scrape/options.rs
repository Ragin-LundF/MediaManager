//! What a job gets when it matches many files at once.

use std::cell::Cell;
use std::collections::BTreeSet;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window, div, px, relative,
};
use mm_app::ScrapeOptions;
use mm_domain::locks::LockableField;

use super::page::MatchPage;
use crate::app::commands::{self, WithFiles};
use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, toggle};

struct Group {
    name: &'static str,
    text: &'static str,
    fields: &'static [LockableField],
}

const GROUPS: [Group; 6] = [
    Group {
        name: "match.get_texts",
        text: "match.get_texts_text",
        fields: &[
            LockableField::Title,
            LockableField::OriginalTitle,
            LockableField::SortTitle,
            LockableField::Tagline,
            LockableField::Plot,
        ],
    },
    Group {
        name: "match.get_facts",
        text: "match.get_facts_text",
        fields: &[
            LockableField::ReleaseDate,
            LockableField::Runtime,
            LockableField::Certification,
            LockableField::Status,
            LockableField::Genres,
            LockableField::Tags,
            LockableField::Studios,
            LockableField::Countries,
            LockableField::Languages,
        ],
    },
    Group { name: "match.get_ratings", text: "match.get_ratings_text", fields: &[LockableField::Ratings] },
    Group {
        name: "match.get_people",
        text: "match.get_people_text",
        fields: &[LockableField::Cast, LockableField::Crew],
    },
    Group { name: "match.get_trailers", text: "match.get_trailers_text", fields: &[LockableField::Trailers] },
    Group { name: "match.get_set", text: "match.get_set_text", fields: &[LockableField::MovieSet] },
];

struct Options {
    page: Entity<MatchPage>,
    chosen: ScrapeOptions,
    /// Of the dialog itself: Enter starts, instead of flipping the first switch.
    focus: FocusHandle,
}

/// Asks what to get, for all files that are open.
pub(super) fn open(page: &Entity<MatchPage>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let shown = page.read(cx);
    let (library, count) = (shown.library, number(shown.queue.open().count()));
    let options =
        cx.new(|cx| Options { page: page.clone(), chosen: page.read(cx).options.clone(), focus: cx.focus_handle() });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            options.read(cx).focus.clone().focus(window, cx);
        }
        let theme = theme(cx);
        let blocked = commands::no_changes(library, cx);
        let start = {
            let options = options.clone();
            move |with_files, window: &mut Window, cx: &mut App| {
                let Options { page, chosen, .. } = options.read(cx);
                let (page, chosen) = (page.clone(), chosen.clone());
                page.update(cx, |page, cx| page.match_all(chosen, with_files, window, cx));
            }
        };
        let (on_enter, in_app) = (start.clone(), start.clone());
        let asks = commands::asks_before_writing(cx) && options.read(cx).writes(cx).is_some();
        let app_only = asks.then(|| {
            PushButton::new("match-app-only", t("confirm.app_only")).hint(blocked).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                in_app(WithFiles::No, window, cx);
            })
        });
        let buttons = div()
            .flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                PushButton::new("one-by-one", t("match.one_by_one")).on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .children(app_only)
            .child(
                PushButton::new("start-matching", tr("match.start", &[("n", &count)]))
                    .primary()
                    .hint(blocked)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        start(WithFiles::Yes, window, cx);
                    }),
            );
        let options = options.clone();
        dialog
            .w(px(520.))
            .rounded(theme.radius_panel)
            .title(t("match.automatic"))
            .footer(buttons)
            .on_ok(move |_, window, cx| {
                if blocked.is_none() {
                    on_enter(WithFiles::Yes, window, cx);
                }
                blocked.is_none()
            })
            .content(move |content: DialogContent, _, _| content.child(options.clone()))
    });
}

impl Options {
    /// What comes into the media folders, in words.
    fn writes(&self, cx: &App) -> Option<String> {
        commands::match_writes(self.page.read(cx).library, &self.chosen, cx)
    }

    fn row(
        name: &'static str,
        text: &'static str,
        on: bool,
        set: impl Fn(&mut Self, bool) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .py(px(3.))
            .border_t_1()
            .border_color(theme.colors.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(t(name))
                    .child(div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(t(text))),
            )
            .child(toggle(name, t(name), on, cx).on_change(cx.listener(move |options, on, _, cx| {
                set(options, *on);
                cx.notify();
            })))
            .into_any_element()
    }
}

impl Render for Options {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_movies = self.page.read(cx).has_movies();
        let artwork = Self::row(
            "match.get_artwork",
            "match.get_artwork_text",
            self.chosen.artwork,
            |options, on| options.chosen.artwork = on,
            cx,
        );
        let only_empty = Self::row(
            "match.only_empty",
            "match.only_empty_text",
            self.chosen.only_empty,
            |options, on| options.chosen.only_empty = on,
            cx,
        );
        let groups: Vec<_> = GROUPS
            .iter()
            .filter(|group| has_movies || group.name != "match.get_set")
            .map(|group| {
                let on = !group.fields.iter().all(|field| self.chosen.skipped.contains(field));
                let set = |options: &mut Self, on: bool| {
                    let fields: BTreeSet<LockableField> = group.fields.iter().copied().collect();
                    let skipped = &options.chosen.skipped;
                    options.chosen.skipped = if on { skipped - &fields } else { skipped | &fields };
                };
                Self::row(group.name, group.text, on, set, cx)
            })
            .collect();
        let writes = self.writes(cx).filter(|_| commands::asks_before_writing(cx));
        let theme = theme(cx);
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(14.))
                    .text_color(theme.colors.text_muted)
                    .line_height(relative(1.5))
                    .child(t("match.automatic_text")),
            )
            .children(groups)
            .child(artwork)
            .child(only_empty)
            .children(writes.map(|text| {
                div().debug_selector(|| "match-writes".into()).mt(px(14.)).line_height(relative(1.5)).child(text)
            }))
    }
}
