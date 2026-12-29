//! The labels on the edge of the shelf, sorting, and how the titles are shown.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::library::Library;

use super::LibraryView;
use super::facts::field_text;
use super::table::gaps_of;
use crate::app::arrange::Filter;
use crate::app::commands::{self, Command};
use crate::app::field::Field;
use crate::app::i18n::t;
use crate::app::library_data::{LibraryData, Shelf};
use crate::app::library_look::{Layout, Looks, Order};
use crate::app::title::Gap;
use crate::ui::shell::WIDE;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, gap_label, icon, segments};
use crate::ui::widgets::shelf::gap_text;

impl LibraryView {
    pub(super) fn strip(&self, library: &Library, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wide = window.viewport_size().width >= px(WIDE);
        let layout = Looks::of(self.library, cx).layout;
        let data = LibraryData::global(cx);
        let count = |gap| data.shelf(self.library).map_or(0, |shelf| shelf.gap_count(gap));
        let counts: Vec<(Gap, usize)> = gaps_of(library.kind).iter().map(|gap| (*gap, count(*gap))).collect();

        let total = data.shelf(self.library).map_or(0, Shelf::count);
        let all = gap_label(
            "gap-all",
            total,
            t("gap.all"),
            self.filter.gap.is_none() && !self.lists_unassigned(cx),
            !wide,
            cx,
        )
        .on_click(cx.listener(|view, _, _, cx| view.filter_by(None, cx)));
        let lists_unassigned = self.lists_unassigned(cx);
        let unassigned = self.unassigned(cx).len();
        let unassigned = (unassigned > 0).then(|| {
            gap_label("gap-unassigned", unassigned, t("gap.unassigned"), lists_unassigned, !wide, cx)
                .debug_selector(|| "gap-unassigned".into())
                .on_click(cx.listener(move |view, _, _, cx| view.show_unassigned(!lists_unassigned, cx)))
        });
        let labels: Vec<_> = counts
            .into_iter()
            .map(|(gap, count)| {
                let active = self.filter.gap == Some(gap) && !lists_unassigned;
                let next = (!active).then_some(gap);
                gap_label(SharedString::from(format!("gap-{gap:?}")), count, gap_text(gap), active, !wide, cx)
                    .on_click(cx.listener(move |view, _, _, cx| view.filter_by(next, cx)))
            })
            .collect();
        let scan = Command::Scan(self.library);
        let filter = self.filter_button(wide, window, cx);
        let theme = theme(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(56.))
            .gap(px(5.))
            .px(px(16.))
            .bg(theme.colors.bg)
            .child(
                // A narrow window has no room for all of them.
                div()
                    .id("gaps")
                    .flex()
                    .min_w_0()
                    .gap(px(5.))
                    .overflow_x_scroll()
                    .child(all)
                    .children(unassigned)
                    .children(labels),
            )
            .child(filter)
            .child(self.views_menu(cx))
            .child(div().flex_1())
            .child(self.sort_menu(wide, cx))
            .when(wide && matches!(layout, Layout::Posters | Layout::Folders), |strip| {
                strip.child(
                    div()
                        .w(px(104.))
                        .mx(px(4.))
                        .child(Slider::new(&self.size_slider).horizontal().accessibility_label(t("library.size"))),
                )
            })
            .child(layout_choice(self.library, layout, cx))
            .child(
                PushButton::icon("scan-library", "refresh-cw", t("library.scan"))
                    .hint(commands::obstacle(&scan, self.library, cx))
                    .on_click(move |_, window, cx| commands::run(scan.clone(), window, cx)),
            )
    }

    fn filter_by(&mut self, gap: Option<Gap>, cx: &mut Context<Self>) {
        self.set_filter(Filter { gap, ..self.filter.clone() }, cx);
    }

    fn sort_menu(&self, wide: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = self.order;
        let library = self.library;
        let theme = theme(cx);
        Button::new("sort")
            .small()
            .h(px(32.))
            .text_size(theme.text.body)
            .rounded(theme.radius_control)
            .tooltip(t("sort.by"))
            .accessibility_label(t("sort.by"))
            .map(|button| {
                if wide {
                    button.label(sort_text(current.by)).dropdown_caret(true)
                } else {
                    button.w(px(32.)).icon(icon("arrow-down-a-z", px(16.)))
                }
            })
            .dropdown_menu(move |menu, _, _| {
                let fields = Field::SORTS.into_iter();
                // The table sorts by more fields; the current one is always in the list.
                let fields = fields.chain((!Field::SORTS.contains(&current.by)).then_some(current.by));
                let menu = fields.fold(menu, |menu, field| {
                    let item = PopupMenuItem::new(sort_text(field)).checked(field == current.by);
                    menu.item(item.on_click(move |_, _, cx| {
                        Looks::change(library, cx, |look| look.order = Order { by: field, reversed: false });
                    }))
                });
                let turn = PopupMenuItem::new(t("sort.reverse")).checked(current.reversed);
                menu.separator().item(turn.on_click(move |_, _, cx| {
                    Looks::change(library, cx, |look| look.order.reversed = !look.order.reversed);
                }))
            })
    }
}

fn layout_choice(library: LibraryId, current: Layout, cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let choice = |layout, name, icon| {
        Segment::new(name, layout == current, move |_, cx| {
            Looks::change(library, cx, |look| look.layout = layout);
        })
        .icon(icon)
    };
    let choices = vec![
        choice(Layout::Posters, t("library.posters"), "layout-grid"),
        choice(Layout::Shelf, t("library.shelf"), "library"),
        choice(Layout::Table, t("library.table"), "table-2"),
        choice(Layout::Folders, t("library.folders"), "folder-tree"),
    ];
    segments("layout", t("library.view"), choices, cx)
}

pub(super) fn sort_text(field: Field) -> &'static str {
    if field == Field::Added { t("sort.added") } else { field_text(field) }
}
