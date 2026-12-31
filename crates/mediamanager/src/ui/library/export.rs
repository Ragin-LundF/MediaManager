//! Which titles go into a list for others, and in which format. Where to is asked by the save dialog of the system.

use std::cell::Cell;
use std::sync::Arc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Task, Window, div, px,
};
use mm_domain::ids::ItemRef;

use super::LibraryView;
use crate::app::arrange::{Filter, arrange};
use crate::app::backend::{self, Backend, error_text};
use crate::app::export::{Format, file_name};
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::{LibraryData, Shelf};
use crate::app::title::Title;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, Segment, field, segments};
use crate::ui::widgets::{choices, toast, toast_problem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Selected,
    Shown,
    All,
}

struct Export {
    view: Entity<LibraryView>,
    /// With the number of titles; the first is the narrowest.
    scopes: Vec<(Scope, usize)>,
    scope: Scope,
    format: Format,
    /// Of the dialog itself, so that Enter goes on.
    focus: FocusHandle,
}

pub(super) fn open(view: &Entity<LibraryView>, window: &mut Window, cx: &mut App) {
    let view = view.clone();
    // Deferred: the view may be in use right now.
    window.defer(cx, move |window, cx| {
        if window.has_active_dialog(cx) {
            return;
        }
        let scopes = view.read(cx).scopes(cx);
        let export =
            cx.new(|cx| Export { view, scope: scopes[0].0, scopes, format: Format::Html, focus: cx.focus_handle() });
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                export.read(cx).focus.clone().focus(window, cx);
            }
            let (export, on_enter) = (export.clone(), export.clone());
            dialog
                .w(px(560.))
                .rounded(theme(cx).radius_panel)
                .title(t("export.title"))
                .on_ok(move |_, window, cx| {
                    on_enter.update(cx, |export, cx| export.choose_place(window, cx));
                    false
                })
                .content(move |content: DialogContent, _, _| content.child(export.clone()))
        });
    });
}

impl LibraryView {
    fn scopes(&self, cx: &App) -> Vec<(Scope, usize)> {
        let all = LibraryData::global(cx).shelf(self.library).map_or(0, Shelf::count);
        let selected = (!self.selection.is_empty()).then_some((Scope::Selected, self.selection.len()));
        let fitting = self.arranged.fitting().len();
        // An open folder shows less than all, too.
        let shows_less = !self.filter.is_empty() || self.arranged.level.is_some() && fitting < all;
        let shown = shows_less.then_some((Scope::Shown, fitting));
        selected.into_iter().chain(shown).chain([(Scope::All, all)]).collect()
    }

    /// In the order of the page.
    fn items_of(&self, scope: Scope, cx: &App) -> Task<Vec<ItemRef>> {
        match scope {
            Scope::Selected => Task::ready(self.selected_titles().map(Title::item).collect()),
            Scope::Shown => Task::ready(self.fitting_titles().map(Title::item).collect()),
            Scope::All => {
                let (titles, order) = (Arc::clone(&self.titles), self.order);
                cx.background_spawn(async move {
                    let shown = arrange(&titles, &Filter::default(), order).shown;
                    shown.into_iter().map(|index| titles[index].item()).collect()
                })
            }
        }
    }
}

impl Export {
    fn choose_place(&self, window: &mut Window, cx: &mut Context<Self>) {
        if Backend::app(cx).is_none() {
            return;
        }
        window.close_dialog(cx);
        let view = self.view.read(cx);
        let (library, format) = (view.library, self.format);
        let mut heading = LibraryData::global(cx).library(library).map_or_default(|library| library.name.clone());
        if let Some(name) = view.current_views(cx).next().filter(|_| self.scope == Scope::Shown) {
            heading = format!("{heading} – {}", name.name);
        }
        let items = view.items_of(self.scope, cx);
        let folder = std::env::home_dir().unwrap_or_default();
        let place = cx.prompt_for_new_path(&folder, Some(&file_name(&heading, format)));
        window
            .spawn(cx, async move |cx| {
                // No answer means the same as cancelling.
                let Some(target) = place.await.ok().and_then(Result::ok).flatten() else { return };
                let Ok(done) = cx.update(|_, cx| backend::export(library, items, heading, format, target, cx)) else {
                    return;
                };
                let done = done.await;
                let _ = cx.update(|window, cx| match done {
                    Ok(1) => toast(t("export.done_one"), window, cx),
                    Ok(count) => toast(tr("export.done", &[("n", &number(count))]), window, cx),
                    Err(error) => toast_problem(error_text(&error), window, cx),
                });
            })
            .detach();
    }
}

impl Render for Export {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let scopes = self.scopes.iter().map(|(scope, count)| {
            let key = match scope {
                Scope::Selected => "export.selected",
                Scope::Shown => "export.shown",
                Scope::All => "export.all",
            };
            let (this, scope) = (this.clone(), *scope);
            Segment::new(tr(key, &[("n", &number(*count))]), scope == self.scope, move |_, cx| {
                this.update(cx, |export, cx| {
                    export.scope = scope;
                    cx.notify();
                });
            })
        });
        let scopes = segments("export-scope", t("export.which"), scopes.collect(), cx);
        let formats = Format::ALL.into_iter().map(|format| {
            let label = match format {
                Format::Html => t("export.html"),
                Format::Csv => "CSV",
                Format::Json => "JSON",
            };
            let this = this.clone();
            Segment::new(label, format == self.format, move |_, cx| {
                this.update(cx, |export, cx| {
                    export.format = format;
                    cx.notify();
                });
            })
        });
        let formats = segments("export-format", t("export.format"), formats.collect(), cx);
        let about = match self.format {
            Format::Html => t("export.html_text"),
            Format::Csv => t("export.csv_text"),
            Format::Json => t("export.json_text"),
        };
        let blocked = Backend::app(cx).is_none().then(|| t("command.demo"));
        let cancel =
            PushButton::new("cancel", t("common.cancel")).quiet().on_click(|_, window, cx| window.close_dialog(cx));
        let go_on = PushButton::new("export-place", t("export.choose"))
            .primary()
            .hint(blocked)
            .on_click(cx.listener(|export, _, window, cx| export.choose_place(window, cx)));
        div()
            .debug_selector(|| "export".into())
            .focus_area("export", t("export.title"), &self.focus)
            .flex()
            .flex_col()
            .child(field(t("export.which"), div().flex().child(scopes), None, cx))
            .child(field(t("export.format"), div().flex().child(formats), Some(about.into()), cx))
            .child(choices().mt(px(10.)).child(cancel).child(go_on))
    }
}
