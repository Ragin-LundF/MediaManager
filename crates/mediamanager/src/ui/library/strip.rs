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

use super::LibraryView;
use super::facts::field_text;
use crate::app::arrange::Filter;
use crate::app::commands::{self, Command};
use crate::app::field::Field;
use crate::app::i18n::t;
use crate::app::library_data::Shelf;
use crate::app::library_look::{Layout, Looks, Order};
use crate::app::listing::Listing;
use crate::app::title::Gap;
use crate::ui::shell::WIDE;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, gap_label, icon, segments};
use crate::ui::widgets::shelf::{gap_icon, gap_text};

/// From this width of the window on, the gap labels of music have their full size.
const WIDE_FOR_MUSIC: f32 = 1280.;
/// Below this width only icons stand for the names of the many labels of albums. One more label needs more room.
const NARROW_FOR_ALBUMS: f32 = 1000.;
const ONE_MORE_LABEL: f32 = 120.;

impl LibraryView {
    pub(super) fn strip(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let listing = self.listing(cx);
        let wide = window.viewport_size().width >= px(WIDE);
        let lists_unassigned = self.lists_unassigned(cx);
        let unassigned = self.unassigned(cx).len();
        // The labels of music take more room, and larger text leaves less.
        let room = window.viewport_size().width * (16. / f32::from(window.rem_size()));
        let more = px(if unassigned > 0 { ONE_MORE_LABEL } else { 0. });
        let (is_compact, has_names) = if listing.is_music() {
            (room < px(WIDE_FOR_MUSIC) + more, listing == Listing::Artists || room >= px(NARROW_FOR_ALBUMS) + more)
        } else {
            (!wide, true)
        };
        let image = |icon| (!has_names).then_some(icon);
        let layout = listing.layout(Looks::of(self.library, cx).layout);
        let count = |gap| self.shelf(cx).map_or(0, |shelf| shelf.gap_count(gap));
        let mut counts: Vec<(Gap, usize)> = listing.gaps().iter().map(|gap| (*gap, count(*gap))).collect();
        // Rare, and there is little room.
        counts.retain(|(gap, count)| *gap != Gap::Damaged || *count > 0 || self.filter.gap == Some(*gap));

        let total = self.shelf(cx).map_or(0, Shelf::count);
        let all = gap_label(
            "gap-all",
            total,
            t("gap.all"),
            None,
            self.filter.gap.is_none() && !lists_unassigned,
            is_compact,
            cx,
        )
        .on_click(cx.listener(|view, _, _, cx| view.filter_by(None, cx)));
        let unassigned = (unassigned > 0).then(|| {
            gap_label(
                "gap-unassigned",
                unassigned,
                t(if listing.is_music() { "music.loose" } else { "gap.unassigned" }),
                image("disc-3"),
                lists_unassigned,
                is_compact,
                cx,
            )
            .debug_selector(|| "gap-unassigned".into())
            .on_click(cx.listener(move |view, _, _, cx| view.show_unassigned(!lists_unassigned, cx)))
        });
        let labels: Vec<_> = counts
            .into_iter()
            .map(|(gap, count)| {
                let active = self.filter.gap == Some(gap) && !lists_unassigned;
                let next = (!active).then_some(gap);
                gap_label(
                    SharedString::from(format!("gap-{gap:?}")),
                    count,
                    gap_text(gap, listing),
                    image(gap_icon(gap)),
                    active,
                    is_compact,
                    cx,
                )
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
            .when(!listing.is_music(), |strip| strip.child(self.views_menu(cx)))
            .child(div().flex_1())
            .child(self.sort_menu(listing, wide, cx))
            .when(wide && matches!(layout, Layout::Posters | Layout::Folders), |strip| {
                strip.child(
                    div()
                        .w(px(104.))
                        .mx(px(4.))
                        .child(Slider::new(&self.size_slider).horizontal().accessibility_label(t("library.size"))),
                )
            })
            .child(layout_choice(self.library, listing, layout, cx))
            .child(
                PushButton::icon("scan-library", "refresh-cw", t("library.scan"))
                    .hint(commands::obstacle(&scan, self.library, cx))
                    .on_click(move |_, window, cx| commands::run(scan.clone(), window, cx)),
            )
    }

    fn filter_by(&mut self, gap: Option<Gap>, cx: &mut Context<Self>) {
        self.set_filter(Filter { gap, ..self.filter.clone() }, cx);
    }

    fn sort_menu(&self, listing: Listing, wide: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                    button.label(sort_text(current.by, listing)).dropdown_caret(true)
                } else {
                    button.w(px(32.)).icon(icon("arrow-down-a-z", px(16.)))
                }
            })
            .dropdown_menu(move |menu, _, _| {
                let sorts = listing.sorts();
                let fields = sorts.iter().copied();
                // The table sorts by more fields; the current one is always in the list.
                let fields = fields.chain((!sorts.contains(&current.by)).then_some(current.by));
                let menu = fields.fold(menu, |menu, field| {
                    let item = PopupMenuItem::new(sort_text(field, listing)).checked(field == current.by);
                    menu.item(item.on_click(move |_, _, cx| {
                        let order = Order { by: field, reversed: false };
                        Looks::change(library, cx, |look| look.set_order(listing, order));
                    }))
                });
                let turn = PopupMenuItem::new(t("sort.reverse")).checked(current.reversed);
                menu.separator().item(turn.on_click(move |_, _, cx| {
                    let order = Order { reversed: !current.reversed, ..current };
                    Looks::change(library, cx, |look| look.set_order(listing, order));
                }))
            })
    }
}

fn layout_choice(
    library: LibraryId,
    listing: Listing,
    current: Layout,
    cx: &gpui_kit::App,
) -> impl IntoElement + use<> {
    let choice = |layout: Layout| {
        let (name, icon) = match layout {
            Layout::Posters if listing.is_music() => (t("music.covers"), "layout-grid"),
            Layout::Posters => (t("library.posters"), "layout-grid"),
            Layout::Shelf => (t("library.shelf"), "library"),
            Layout::Table => (t("library.table"), "table-2"),
            Layout::Folders => (t("library.folders"), "folder-tree"),
        };
        Segment::new(name, layout == current, move |_, cx| {
            Looks::change(library, cx, |look| look.layout = layout);
        })
        .icon(icon)
    };
    let choices = listing.layouts().iter().map(|layout| choice(*layout)).collect();
    segments("layout", t("library.view"), choices, cx)
}

pub(super) fn sort_text(field: Field, listing: Listing) -> &'static str {
    if field == Field::Added { t("sort.added") } else { field_text(field, listing) }
}
