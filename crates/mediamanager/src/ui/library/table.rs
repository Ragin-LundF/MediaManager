//! The titles as a table that sorts by its header.

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled, div, px, relative,
};
use mm_domain::library::{Library, LibraryKind};

use super::LibraryView;
use super::columns::{Moving, moving_label};
use super::facts::{cell_text, field_text};
use crate::app::columns::Columns;
use crate::app::field::Field;
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::library_look::Looks;
use crate::app::title::{Gap, Title};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::shelf::{gap_icon, gap_text};
use crate::ui::widgets::{Column, cell, table_header, table_row};

const CHECK: Column = Column::Fixed(18.);
const TITLE: Column = Column::Flexible(180., 2.2);
/// The button that chooses the columns, above the scroll bar.
const CHOOSER: Column = Column::Fixed(28.);
/// Between the columns, and at both ends of a row.
const GAP: f32 = 14.;
const ENDS: f32 = 40.;

pub(super) fn column(field: Field, columns: &Columns) -> Column {
    if let Some(width) = columns.width(field) {
        return Column::Fixed(width);
    }
    match field {
        Field::Title => TITLE,
        Field::Year => Column::Fixed(56.),
        Field::Runtime | Field::Added => Column::Fixed(92.),
        Field::Episodes | Field::Resolution | Field::Watched => Column::Fixed(88.),
        Field::Codec => Column::Fixed(72.),
        Field::Genres => Column::Flexible(120., 1.),
        Field::Seasons | Field::Rating => Column::Fixed(70.),
        Field::Gaps => Column::Fixed(110.),
        Field::File => Column::Flexible(120., 2.),
        Field::Size => Column::Fixed(76.),
    }
}

/// Below this width the table scrolls sideways.
#[expect(clippy::cast_precision_loss, reason = "a few columns")]
pub fn min_width(columns: &Columns) -> f32 {
    let width = |column| match column {
        Column::Fixed(width) | Column::Flexible(width, _) => width,
    };
    let fields = std::iter::once(&Field::Title).chain(&columns.shown);
    let own = width(CHECK) + width(CHOOSER) + fields.map(|field| width(column(*field, columns))).sum::<f32>();
    own + (columns.shown.len() + 2) as f32 * GAP + ENDS
}

pub(super) fn gaps_of(kind: LibraryKind) -> &'static [Gap] {
    match kind {
        LibraryKind::Movies => Gap::MOVIES,
        LibraryKind::Tv => Gap::SHOWS,
        LibraryKind::Mixed => &Gap::ALL,
    }
}

impl LibraryView {
    pub(super) fn table_header(&self, library: &Library, columns: &Columns, cx: &mut Context<Self>) -> Div {
        let cells: Vec<_> = std::iter::once(&Field::Title)
            .chain(&columns.shown)
            .map(|field| self.header_cell(*field, library, cx))
            .collect();
        table_header(cx).child(cell(CHECK)).children(cells).child(cell(CHOOSER).child(Self::chooser(library, cx)))
    }

    fn header_cell(&self, field: Field, library: &Library, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let order = self.order;
        let is_current = order.by == field;
        let arrow = if field.starts_high() == order.reversed { "arrow-up" } else { "arrow-down" };
        let direction = if arrow == "arrow-up" { t("sort.ascending") } else { t("sort.descending") };
        let label = if is_current { format!("{}, {direction}", field_text(field)) } else { field_text(field).into() };
        let button = Button::new(SharedString::from(format!("sort-{field:?}")))
            .debug_selector(|| format!("sort-{field:?}"))
            .accessibility_label(label)
            .selected(is_current)
            .size_full()
            .justify_start()
            .gap(px(4.))
            .rounded(theme.radius_control.min(px(4.)))
            .font_weight(FontWeight::SEMIBOLD)
            .when(is_right(field), Styled::justify_end)
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.border_2().border_color(theme.colors.focus))
            .map(|button| match field {
                Field::Gaps => button.children(gaps_of(library.kind).iter().map(|gap| {
                    slot().id(gap_icon(*gap)).tooltip(tooltip(gap_text(*gap))).child(icon(gap_icon(*gap), px(13.)))
                })),
                _ => button.child(div().truncate().line_height(relative(1.4)).child(field_text(field))),
            })
            .when(is_current && field != Field::Gaps, |button| button.child(icon(arrow, px(13.))))
            .on_click(cx.listener(move |view, _, _, cx| {
                Looks::change(view.library, cx, |look| look.order = look.order.choose(field));
            }));
        let button = button.when(field != Field::Title, |button| {
            button.on_drag(Moving(field), move |_, _, _, cx| moving_label(field, cx))
        });
        Self::header_frame(field, library, button, cx)
    }

    pub(super) fn table_row(&mut self, position: usize, columns: &Columns, cx: &mut Context<Self>) -> AnyElement {
        let Some(title) = self.title(position) else { return div().into_any_element() };
        let theme = theme(cx);
        let selected = self.selection.contains(title.item());
        let name = if title.has(Gap::Match) { title.file_name.clone() } else { title.name().to_owned().into() };
        let library = LibraryData::global(cx).library(self.library);
        let gaps = library.map_or(&Gap::ALL[..], |library| gaps_of(library.kind));
        let cells: Vec<_> = columns.shown.iter().map(|field| data_cell(title, *field, gaps, columns, cx)).collect();
        let tick = Button::new(("tick", position))
            .focusable(false)
            .accessibility_label(t("library.select"))
            .selected(selected)
            .size(px(18.))
            .border_1()
            .border_color(if selected { theme.colors.accent } else { theme.colors.line_strong })
            .rounded(theme.radius_control.min(px(4.)))
            .when(selected, |tick| {
                tick.bg(theme.colors.accent).text_color(theme.colors.on_accent).child(icon("check", px(13.)))
            })
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if event.modifiers().shift {
                    view.click(position, event.modifiers(), window, cx);
                } else {
                    view.toggle(position, cx);
                }
            }));
        table_row(("row", position), selected, cx)
            .relative()
            .when(self.cursor == position && self.shows_cursor, |row| {
                row.child(div().absolute().inset_0().border_2().border_color(theme.colors.focus))
            })
            .child(cell(CHECK).child(tick))
            .child(
                cell(column(Field::Title, columns))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().truncate().child(name)),
            )
            .children(cells)
            .child(cell(CHOOSER))
            .on_mouse_down(MouseButton::Right, cx.listener(move |view, _, _, cx| view.choose_for_menu(position, cx)))
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                view.click(position, event.modifiers(), window, cx);
            }))
            .into_any_element()
    }
}

fn data_cell(title: &Title, field: Field, gaps: &[Gap], columns: &Columns, cx: &gpui_kit::App) -> Div {
    let theme = theme(cx);
    let cell = cell(column(field, columns)).when(is_right(field), Styled::justify_end);
    match field {
        Field::Gaps => {
            let missing: Vec<&str> = gaps.iter().filter(|gap| title.has(**gap)).map(|gap| gap_text(*gap)).collect();
            let label = if missing.is_empty() { t("library.complete").to_owned() } else { missing.join(", ") };
            let slots = gaps.iter().map(|gap| gap_slot(title.has(*gap), theme.colors.gap, theme.colors.warn));
            cell.child(div().id("gaps").role(Role::Group).aria_label(label).flex().gap(px(4.)).children(slots))
        }
        Field::Watched if title.is_watched() => cell.child(icon("check", px(13.)).text_color(theme.colors.ok)),
        // The year read from the name of an unknown file is a guess.
        Field::Year if title.has(Gap::Match) => cell,
        _ => cell
            .when(matches!(field, Field::File | Field::Runtime | Field::Genres | Field::Added), |cell| {
                cell.text_color(theme.colors.text_muted)
            })
            .child(div().truncate().child(cell_text(title, field))),
    }
}

/// Missing is a dashed hole, so nobody has to tell colours apart. What is there needs no mark.
fn gap_slot(is_missing: bool, hole: Hsla, ink: Hsla) -> Div {
    if is_missing {
        slot().border(px(1.5)).border_dashed().border_color(hole).text_color(ink).child(icon("x", px(13.)))
    } else {
        slot()
    }
}

fn is_right(field: Field) -> bool {
    field == Field::Size
}

fn slot() -> Div {
    div().flex().flex_none().items_center().justify_center().size(px(18.))
}

fn tooltip(text: &'static str) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyView {
    move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
}
