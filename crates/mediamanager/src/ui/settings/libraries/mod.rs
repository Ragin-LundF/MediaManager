//! Libraries: any number of each kind, each with its own folders, look, language and rules.

mod details;
mod folders;
mod looks;
mod new;

pub use details::DETAILS;
pub use new::{Added, NewLibrary};

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window, div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::library::{Library, LibraryKind};

use super::Show;
use super::edits;
use super::row::explanation;
use crate::app::i18n::{moment, number, t, tr};
use crate::app::library_data::{LibraryData, Shelf, Trouble};
use crate::app::library_look::Looks;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};
use details::LibraryDetails;

pub struct LibrariesPane {
    details: Option<Entity<LibraryDetails>>,
    new: Entity<NewLibrary>,
    show: Show,
}

impl LibrariesPane {
    pub fn new(show: Show, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { details: None, new: cx.new(|cx| NewLibrary::new(true, window, cx)), show }
    }

    pub fn open(&mut self, id: LibraryId, window: &mut Window, cx: &mut Context<Self>) {
        let show = Rc::clone(&self.show);
        self.details =
            edits::library(id, cx).map(|library| cx.new(|cx| LibraryDetails::new(&library, show, window, cx)));
        cx.notify();
    }

    /// For the search: the settings of a library are only visible once one is open.
    pub fn open_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.details.is_none()
            && let Some(id) = LibraryData::global(cx).libraries().first().map(|library| library.id)
        {
            self.open(id, window, cx);
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.details = None;
        cx.notify();
    }
}

impl Render for LibrariesPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(details) = self.details.clone().filter(|details| details.read(cx).exists(cx)) {
            let back = PushButton::new("all-libraries", t("settings.all_your_libraries"))
                .quiet()
                .with_icon("chevron-left")
                .on_click(cx.listener(|pane, _, _, cx| pane.close(cx)));
            return div().child(div().flex().ml(px(-9.)).child(back)).child(details);
        }
        self.details = None;
        let libraries = LibraryData::global(cx).libraries().to_vec();
        let cards = libraries.iter().map(|library| {
            let id = library.id;
            let edit = PushButton::new("edit", t("settings.edit"))
                .on_click(cx.listener(move |pane, _, window, cx| pane.open(id, window, cx)));
            library_card(library, cx).child(edit)
        });
        let cards: Vec<_> = cards.collect();
        div()
            .child(explanation(t("settings.libraries_detail"), cx).mb(px(6.)))
            .children(cards)
            .child(div().mt(px(18.)).child(self.new.clone()))
    }
}

fn kind_text(kind: LibraryKind) -> &'static str {
    t(match kind {
        LibraryKind::Movies => "settings.movies",
        LibraryKind::Tv => "settings.series",
        LibraryKind::Mixed => "settings.mixed",
        LibraryKind::Music => "settings.music",
    })
}

/// "5,214 movies, scanned today 14:20, own rules"
fn content_text(library: &Library, cx: &App) -> String {
    let (one, many) = match library.kind {
        LibraryKind::Movies => ("settings.one_movie", "settings.count_movies"),
        LibraryKind::Tv => ("settings.one_series", "settings.count_series"),
        LibraryKind::Mixed => ("settings.one_title", "settings.count_titles"),
        LibraryKind::Music => ("music.one_album", "music.count_albums"),
    };
    let count = LibraryData::global(cx).shelf(library.id).map(Shelf::count);
    let count = count.map(|count| tr(if count == 1 { one } else { many }, &[("n", &number(count))]));
    let scan = Looks::last_scan(library.id, cx).map(|at| tr("settings.scanned", &[("when", &moment(at))]));
    let rules = library.profile.is_some().then(|| t("settings.with_own_rules").to_owned());
    [count, scan, rules].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Spine, name, content and folders of a library. Buttons go to the end.
pub fn library_card(library: &Library, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let theme = theme(cx);
    let spine = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(34.))
        .h(px(62.))
        .rounded(theme.radius_case)
        .shadow(theme.shadow_case.clone())
        .bg(theme.library_color(&library.color))
        .text_color(theme.on_library())
        .child(icon(&library.icon, px(16.)));
    let missing = match LibraryData::global(cx).trouble(library.id) {
        Some(Trouble::DriveMissing { folder, .. }) => Some(folder.clone()),
        _ => None,
    };
    let is_offline = matches!(
        LibraryData::global(cx).trouble(library.id),
        Some(Trouble::DriveMissing { is_whole_library: true, .. })
    );
    let content = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when(is_offline, |line| {
            line.text_color(theme.colors.error).child(icon("wifi-off", px(14.))).child(t("shell.offline"))
        })
        .when(!is_offline, |line| line.child(content_text(library, cx)));
    let folders = library.roots.iter().map(|root| {
        let is_missing = missing.as_ref() == Some(&root.path);
        div()
            .flex()
            .gap(px(6.))
            .items_center()
            .child(explanation(root.path.display().to_string(), cx))
            .when(is_missing && !is_offline, |row| row.child(icon("wifi-off", px(14.))).child(t("shell.offline")))
    });
    let name = library.name.clone();
    div()
        .id(("library", u64::try_from(library.id.0).unwrap_or_default()))
        .debug_selector(move || format!("library {name}"))
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(14.))
        .border_b_1()
        .border_color(theme.colors.line)
        .child(spine)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(theme.text.lead).font_weight(FontWeight::BOLD).child(library.name.clone()))
                .child(content)
                .children(folders),
        )
}
