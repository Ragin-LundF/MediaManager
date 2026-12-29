//! Filters saved under a name: the menu beside the filter, and the question for the name.

use std::cell::Cell;

use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Selectable as _, Sizable as _, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Window, div, px, relative,
};
use mm_domain::ids::LibraryId;

use super::LibraryView;
use super::facts::criterion_text;
use super::strip::sort_text;
use crate::app::actions::Go;
use crate::app::i18n::{t, tr};
use crate::app::listing::Listing;
use crate::app::saved_views::{SavedView, SavedViews, is_same};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, field, icon, input};
use crate::ui::widgets::shelf::gap_text;
use crate::ui::widgets::{choices, toast, toast_with_undo};

impl LibraryView {
    /// The saved views that show exactly what is on the page.
    pub(super) fn current_views<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a SavedView> {
        let views = SavedViews::of(self.library, cx).iter();
        views.filter(|view| view.filter.is_same(&self.filter) && view.order == self.order)
    }

    pub(super) fn views_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = self.library;
        let current: Vec<SavedView> = self.current_views(cx).cloned().collect();
        let page = cx.entity();
        let theme = theme(cx);
        Button::new("views")
            .debug_selector(|| "views".into())
            .small()
            .size(px(32.))
            .rounded(theme.radius_control)
            .icon(icon("bookmark", px(16.)))
            .selected(!current.is_empty())
            .tooltip(t("views.title"))
            .accessibility_label(t("views.title"))
            .dropdown_menu(move |menu, _, cx| {
                let views = SavedViews::of(library, cx).iter();
                let mut menu = views.fold(menu.max_h(px(480.)).scrollable(true), |menu, view| {
                    let item = PopupMenuItem::new(view.name.clone()).checked(current.contains(view));
                    let route = view.route(library);
                    menu.item(item.on_click(move |_, window, cx| {
                        window.dispatch_action(Box::new(Go(route.clone())), cx);
                    }))
                });
                menu = menu.separator().item(
                    PopupMenuItem::new(t("views.save")).icon(icon("bookmark-plus", px(16.))).on_click({
                        let page = page.clone();
                        move |_, window, cx| page.update(cx, |page, cx| page.name_view(None, window, cx))
                    }),
                );
                for view in &current {
                    let (rename, remove) = (view.clone(), view.clone());
                    let page = page.clone();
                    let name: &str = &view.name;
                    let rename_text = tr("views.rename", &[("name", &name)]);
                    let remove_text = tr("views.remove", &[("name", &name)]);
                    menu = menu
                        .item(PopupMenuItem::new(rename_text).icon(icon("pencil", px(16.))).on_click(
                            move |_, window, cx| {
                                page.update(cx, |page, cx| page.name_view(Some(rename.clone()), window, cx));
                            },
                        ))
                        .item(
                            PopupMenuItem::new(remove_text)
                                .icon(icon("trash-2", px(16.)))
                                .on_click(move |_, window, cx| forget(library, remove.clone(), window, cx)),
                        );
                }
                let page = page.clone();
                menu.separator().item(
                    PopupMenuItem::new(t("export.open"))
                        .icon(icon("file-output", px(16.)))
                        .on_click(move |_, window, cx| super::export::open(&page, window, cx)),
                )
            })
    }

    /// Asks for the name of what is shown now, or for another one of `old`.
    pub(super) fn name_view(&self, old: Option<SavedView>, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library;
        let shown = || SavedView { name: String::new(), filter: self.filter.clone(), order: self.order };
        let (is_new, view) = (old.is_none(), old.unwrap_or_else(shown));
        // Deferred: this page is in use right now.
        window.defer(cx, move |window, cx| open_naming(library, view, is_new, window, cx));
    }
}

fn forget(library: LibraryId, view: SavedView, window: &mut Window, cx: &mut App) {
    SavedViews::remove(library, &view.name, cx);
    let name: &str = &view.name;
    let text = tr("views.removed", &[("name", &name)]);
    toast_with_undo(text, move |_, cx| SavedViews::save(library, view.clone(), None, cx), window, cx);
}

/// What a view keeps, in words.
fn describe(view: &SavedView) -> String {
    let filter = &view.filter;
    let mut parts: Vec<String> = filter.gap.iter().map(|gap| gap_text(*gap, Listing::Movies).to_owned()).collect();
    parts.extend((!filter.text.is_empty()).then(|| format!("“{}”", filter.text)));
    parts.extend(filter.criteria.iter().map(criterion_text));
    if parts.is_empty() {
        parts.push(t("views.all").to_owned());
    }
    let is_high_first = view.order.by.starts_high() != view.order.reversed;
    let direction = if is_high_first { t("sort.descending") } else { t("sort.ascending") };
    parts.push(format!("{} ({direction})", sort_text(view.order.by, Listing::Movies)));
    parts.join(" · ")
}

struct Naming {
    library: LibraryId,
    view: SavedView,
    is_new: bool,
    name: Entity<InputState>,
    _typed: Subscription,
}

fn open_naming(library: LibraryId, view: SavedView, is_new: bool, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let naming = cx.new(|cx| {
        let old = view.name.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(old));
        let typed = cx.subscribe_in(&name, window, |naming: &mut Naming, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => naming.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Naming { library, view, is_new, name, _typed: typed }
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let name = naming.read(cx).name.clone();
            name.update(cx, |name, cx| name.focus(window, cx));
        }
        let naming = naming.clone();
        dialog
            .w(px(480.))
            .rounded(theme(cx).radius_panel)
            .title(if is_new { t("views.save_title") } else { t("views.rename_title") })
            // Enter in the field is handled there and may leave the dialog open.
            .on_ok(|_, _, _| false)
            .content(move |content: DialogContent, _, _| content.child(naming.clone()))
    });
}

impl Naming {
    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn save(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if name.is_empty() {
            return;
        }
        window.close_dialog(cx);
        let text = tr("views.saved", &[("name", &name)]);
        let old = (!self.is_new).then_some(self.view.name.as_str());
        SavedViews::save(self.library, SavedView { name, ..self.view.clone() }, old, cx);
        if self.is_new {
            toast(text, window, cx);
        }
    }
}

impl Render for Naming {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.typed(cx);
        let is_own = !self.is_new && is_same(&name, &self.view.name);
        let is_taken = !is_own && SavedViews::of(self.library, cx).iter().any(|view| is_same(&view.name, &name));
        let hint: Option<SharedString> = is_taken.then(|| t("views.taken").into());
        let cancel =
            PushButton::new("cancel", t("common.cancel")).quiet().on_click(|_, window, cx| window.close_dialog(cx));
        let save = PushButton::new("save-view", if is_taken { t("views.replace") } else { t("common.save") })
            .primary()
            .disabled(name.is_empty())
            .on_click(cx.listener(|naming, _, window, cx| naming.save(window, cx)));
        let theme = theme(cx);
        div()
            .debug_selector(|| "name-view".into())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .line_height(relative(1.5))
                    .child(div().text_color(theme.colors.text_muted).child(t("views.holds")))
                    .child(div().font_weight(FontWeight::MEDIUM).child(describe(&self.view))),
            )
            .child(field(t("views.name"), input(&self.name, cx), hint, cx))
            .child(choices().child(cancel).child(save))
    }
}
