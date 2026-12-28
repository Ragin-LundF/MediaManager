//! The titles as a table. B14 adds sorting by the header.

use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::release::Resolution;

use super::LibraryView;
use crate::app::i18n::{decimal, t, tr};
use crate::app::title::Gap;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::shelf::{gap_icon, gap_text};
use crate::ui::widgets::{Column, cell, table_header, table_row};

const CHECK: Column = Column::Fixed(18.);
const TITLE: Column = Column::Flexible(180., 2.2);
const YEAR: Column = Column::Fixed(48.);
const RUNTIME: Column = Column::Fixed(86.);
const RESOLUTION: Column = Column::Fixed(78.);
const RATING: Column = Column::Fixed(58.);
const GAPS: Column = Column::Fixed(110.);
const FILE: Column = Column::Flexible(80., 2.);

pub(super) fn gaps_of(kind: LibraryKind) -> &'static [Gap] {
    match kind {
        LibraryKind::Movies => Gap::MOVIES,
        LibraryKind::Tv => Gap::SHOWS,
    }
}

impl LibraryView {
    #[expect(clippy::unused_self, reason = "B14 sorts from here")]
    pub(super) fn table_header(&self, library: &Library, cx: &mut Context<Self>) -> Div {
        let slots = gaps_of(library.kind)
            .iter()
            .map(|gap| slot().id(gap_icon(*gap)).tooltip(tooltip(gap_text(*gap))).child(icon(gap_icon(*gap), px(13.))));
        table_header(cx)
            .child(cell(CHECK))
            .child(cell(TITLE).child(t("sort.title")))
            .child(cell(YEAR).child(t("sort.year")))
            .child(cell(RUNTIME).child(t("sort.runtime")))
            .child(cell(RESOLUTION).child(t("library.resolution")))
            .child(cell(RATING).child(t("sort.rating")))
            .child(cell(GAPS).gap(px(4.)).children(slots))
            .child(cell(FILE).child(t("library.file")))
    }

    pub(super) fn table_row(&mut self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(title) = self.title(position) else { return div().into_any_element() };
        let theme = theme(cx);
        let muted = theme.colors.text_muted;
        let selected = self.selected.contains(&title.item());
        let unknown = title.has(Gap::Match);
        let name = if unknown { title.file_name.clone() } else { SharedString::from(title.name().to_owned()) };
        let runtime = title
            .runtime_minutes()
            .map(|minutes| tr("common.duration", &[("h", &(minutes / 60)), ("m", &(minutes % 60))]));
        let kind = match title.item() {
            mm_domain::ids::ItemRef::Movie(_) => LibraryKind::Movies,
            _ => LibraryKind::Tv,
        };
        let slots = gaps_of(kind).iter().map(|gap| {
            if title.has(*gap) {
                slot()
                    .border(px(1.5))
                    .border_dashed()
                    .border_color(theme.colors.gap)
                    .text_color(theme.colors.warn)
                    .child(icon("x", px(13.)))
            } else {
                slot().text_color(muted).child(icon("check", px(13.)))
            }
        });
        table_row(("row", position), selected || self.is_cursor(position), cx)
            .child(cell(CHECK).children(selected.then(|| icon("check", px(13.)))))
            .child(cell(TITLE).font_weight(FontWeight::SEMIBOLD).child(div().truncate().child(name)))
            .child(cell(YEAR).children(title.year().filter(|_| !unknown).map(|year| year.to_string())))
            .child(cell(RUNTIME).text_color(muted).children(runtime))
            .child(cell(RESOLUTION).children(title.resolution().map(resolution_text)))
            .child(cell(RATING).children(title.rating().map(decimal)))
            .child(cell(GAPS).gap(px(4.)).children(slots))
            .child(cell(FILE).text_color(muted).child(div().truncate().child(title.file_name.clone())))
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                view.click(position, event.modifiers(), window, cx);
            }))
            .into_any_element()
    }

    fn is_cursor(&self, position: usize) -> bool {
        self.cursor == position && position > 0
    }
}

fn resolution_text(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Sd => "SD",
        Resolution::P576 => "576p",
        Resolution::P720 => "720p",
        Resolution::P1080 => "1080p",
        Resolution::P1440 => "1440p",
        Resolution::P2160 => "2160p",
        Resolution::P4320 => "4320p",
    }
}

fn slot() -> Div {
    div().flex().flex_none().items_center().justify_center().size(px(18.))
}

fn tooltip(text: &'static str) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyView {
    move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
}
