//! Choosing, moving and resizing the columns of the table: with the mouse, the menu of a header, or Alt and the arrows.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button as MenuButton;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, DragMoveEvent, Empty, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};
use mm_domain::library::Library;

use super::LibraryView;
use super::facts::field_text;
use super::table::column;
use crate::app::field::Field;
use crate::app::i18n::t;
use crate::app::library_look::Looks;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::{Column, cell};

/// One step with the keyboard or the menu, in points.
const STEP: f32 = 24.;

/// The header of a column on its way to another place.
pub(super) struct Moving(pub Field);

struct Resizing(Field);

struct Label(SharedString);

impl Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let label = div().px(px(8.)).py(px(4.)).rounded(theme.radius_control).border_1();
        label.border_color(theme.colors.line_strong).bg(theme.colors.surface).child(self.0.clone())
    }
}

/// What the header of a column can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Left,
    Right,
    Wider,
    Narrower,
    Hide,
}

impl Step {
    const ALL: [Self; 5] = [Self::Left, Self::Right, Self::Wider, Self::Narrower, Self::Hide];

    fn text(self) -> &'static str {
        match self {
            Self::Left => t("columns.left"),
            Self::Right => t("columns.right"),
            Self::Wider => t("columns.wider"),
            Self::Narrower => t("columns.narrower"),
            Self::Hide => t("columns.hide"),
        }
    }

    fn of_key(event: &KeyDownEvent) -> Option<Self> {
        let keys = &event.keystroke;
        let resizes = keys.modifiers.shift;
        match keys.key.as_str() {
            _ if !keys.modifiers.alt => None,
            "left" => Some(if resizes { Self::Narrower } else { Self::Left }),
            "right" => Some(if resizes { Self::Wider } else { Self::Right }),
            _ => None,
        }
    }

    fn can(self, field: Field, library: &Library, cx: &App) -> bool {
        let columns = Looks::columns(library, cx);
        match self {
            Self::Left => columns.beside(field, -1).is_some(),
            Self::Right => columns.beside(field, 1).is_some(),
            Self::Wider | Self::Narrower => true,
            // The title says which row it is.
            Self::Hide => field != Field::Title,
        }
    }

    fn run(self, field: Field, library: &Library, cx: &mut App) {
        let kind = library.kind;
        Looks::change_columns(library, cx, |columns| {
            let width = match column(field, columns) {
                Column::Fixed(width) | Column::Flexible(width, _) => width,
            };
            match self {
                Self::Left | Self::Right => {
                    if let Some(target) = columns.beside(field, if self == Self::Left { -1 } else { 1 }) {
                        columns.move_to(field, target);
                    }
                }
                Self::Wider => columns.resize(field, width + STEP),
                Self::Narrower => columns.resize(field, width - STEP),
                Self::Hide => columns.toggle(field, kind),
            }
        });
    }
}

/// The menu of a right click on a header.
pub(super) fn fill(menu: PopupMenu, field: Field, library: &Library, cx: &App) -> PopupMenu {
    Step::ALL.into_iter().fold(menu, |menu, step| {
        let item = PopupMenuItem::new(step.text()).disabled(!step.can(field, library, cx));
        let library = library.clone();
        menu.item(item.on_click(move |_, _, cx| step.run(field, &library, cx)))
    })
}

impl LibraryView {
    /// The frame of a header: another column can be dropped on it, and its right edge can be pulled.
    pub(super) fn header_frame(
        field: Field,
        library: &Library,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let (line, focus) = (theme(cx).colors.line, theme(cx).colors.focus);
        let columns = Looks::columns(library, cx);
        let (on_drop, on_pull, on_key) = (library.clone(), library.clone(), library.clone());
        let edge = div()
            .id(SharedString::from(format!("edge-{field:?}")))
            .debug_selector(|| format!("edge-{field:?}"))
            .absolute()
            .right_0()
            .top_0()
            .h_full()
            .w(px(7.))
            .flex()
            .justify_end()
            .cursor_col_resize()
            .child(div().w(px(1.)).h_full().bg(line))
            .on_drag(Resizing(field), |_, _, _, cx| cx.new(|_| Empty));
        cell(column(field, &columns))
            .relative()
            .h_full()
            .when(field != Field::Title, |frame| {
                frame.drag_over::<Moving>(move |style, _, _, _| style.border_l_2().border_color(focus)).on_drop(
                    cx.listener(move |_, moving: &Moving, _, cx| {
                        Looks::change_columns(&on_drop, cx, |columns| columns.move_to(moving.0, field));
                    }),
                )
            })
            .on_drag_move::<Resizing>(cx.listener(move |_, event: &DragMoveEvent<Resizing>, _, cx| {
                let pulled = event.drag(cx).0;
                let columns = Looks::columns(&on_pull, cx);
                let width = if pulled == field {
                    event.event.position.x - event.bounds.left()
                } else if columns.is_before(field, pulled) && columns.width(field).is_none() {
                    // It keeps its width from now on. If it gave way, the edge would not stay below the mouse.
                    event.bounds.size.width
                } else {
                    return;
                };
                Looks::change_columns(&on_pull, cx, |columns| columns.resize(field, f32::from(width)));
            }))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if let Some(step) = Step::of_key(event).filter(|step| step.can(field, &on_key, cx)) {
                    cx.stop_propagation();
                    step.run(field, &on_key, cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |view, _, _, _| view.menu_column = Some(field)))
            .child(content)
            .child(edge)
    }

    pub(super) fn chooser(library: &Library, cx: &App) -> impl IntoElement + use<> {
        let library = library.clone();
        let shown = Looks::columns(&library, cx).shown;
        MenuButton::new("columns")
            .xsmall()
            .icon(icon("columns-3", px(14.)))
            .tooltip(t("library.columns"))
            .accessibility_label(t("library.columns"))
            .dropdown_menu(move |menu, _, _| {
                let menu = Field::columns(library.kind).iter().fold(menu, |menu, field| {
                    let (field, library) = (*field, library.clone());
                    let item = PopupMenuItem::new(field_text(field)).checked(shown.contains(&field));
                    menu.item(item.on_click(move |_, _, cx| {
                        Looks::change_columns(&library, cx, |columns| columns.toggle(field, library.kind));
                    }))
                });
                let library = library.clone();
                menu.separator().item(
                    PopupMenuItem::new(t("columns.reset"))
                        .on_click(move |_, _, cx| Looks::reset_columns(library.kind, cx)),
                )
            })
    }
}

/// What follows the mouse while a header moves.
pub(super) fn moving_label(field: Field, cx: &mut App) -> gpui_kit::Entity<impl Render + use<>> {
    cx.new(|_| Label(field_text(field).into()))
}
