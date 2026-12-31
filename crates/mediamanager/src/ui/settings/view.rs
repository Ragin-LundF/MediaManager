use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::Button;
use gpui_kit::component::TitleBar;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, px, relative,
};

use super::commands::CommandsPane;
use super::connections::ConnectionsPane;
use super::edits::LibraryEdits;
use super::general::{AppearancePane, ShortcutsPane, SystemPane};
use super::groups::{Group, Hit, search};
use super::libraries::{DETAILS, LibrariesPane};
use super::row::{Found, explanation};
use super::rules::{ArtworkPane, RenamingPane, Scope, ServersPane};
use super::sources::SourcesPane;
use super::{Goal, Show};
use crate::app::commands::read_only;
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, icon, input};

/// The backend waits a moment before it saves the settings, see `app/backend/saving.rs`.
const SAVE_TIME: Duration = Duration::from_millis(500);
const NEWS_TIME: Duration = Duration::from_secs(2);
/// How long the row that was searched for stays lit.
const FOUND_TIME: Duration = Duration::from_secs(3);

/// The groups on the left, one of them on the right. Every change counts at once; there is no save button.
pub struct SettingsView {
    group: Group,
    search: Entity<InputState>,
    /// Built when they are first shown: one of them reads the keys.
    panes: HashMap<Group, AnyView>,
    libraries: Option<Entity<LibrariesPane>>,
    scope: Entity<Scope>,
    scroll: ScrollHandle,
    /// Holds the focus while no control has it, so that the keys of the window work.
    focus: FocusHandle,
    shows_saved: bool,
    saved: Option<Task<()>>,
    found: Option<Task<()>>,
    /// Library changes that were announced.
    saved_libraries: usize,
    _subscriptions: [Subscription; 4],
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ui::theme::follow_system(window);
        cx.default_global::<LibraryEdits>();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("settings.search")));
        let subscriptions = [
            cx.observe_global_in::<SettingsModel>(window, |view, window, cx| {
                // Texts that were handed over once do not follow the language by themselves.
                window.set_window_title(t("shell.settings"));
                view.search.update(cx, |input, cx| input.set_placeholder(t("settings.search"), window, cx));
                view.say_saved(SAVE_TIME, cx);
            }),
            cx.observe_global::<LibraryEdits>(|view, cx| {
                let saved = cx.global::<LibraryEdits>().saved;
                if std::mem::replace(&mut view.saved_libraries, saved) != saved {
                    view.say_saved(Duration::ZERO, cx);
                }
                cx.notify();
            }),
            cx.observe_global::<LibraryData>(|_, cx| cx.notify()),
            cx.subscribe_in(&search, window, |view, input, event, window, cx| match event {
                InputEvent::Change => {
                    view.scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(first) = search_hits(&input.read(cx).value(), cx).first() {
                        view.go_to(*first, window, cx);
                    }
                }
                _ => {}
            }),
        ];
        let saved_libraries = cx.global::<LibraryEdits>().saved;
        let first = Group::all(cx)[0];
        let mut view = Self {
            group: first,
            search,
            panes: HashMap::new(),
            libraries: None,
            scope: cx.new(|_| Scope::default()),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            shows_saved: false,
            saved: None,
            found: None,
            saved_libraries,
            _subscriptions: subscriptions,
        };
        view.open_group(first, window, cx);
        view.focus.focus(window, cx);
        view
    }

    pub fn open_group(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        if !Group::all(cx).contains(&group) {
            return;
        }
        if !self.panes.contains_key(&group) {
            let pane = self.build_pane(group, window, cx);
            self.panes.insert(group, pane);
        }
        self.group = group;
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        cx.notify();
    }

    fn build_pane(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let view = cx.weak_entity();
        let show: Show = Rc::new(move |goal, window, cx| {
            let _ = view.update(cx, |view, cx| view.show(goal, window, cx));
        });
        let scope = self.scope.clone();
        match group {
            Group::Libraries => {
                let pane = cx.new(|cx| LibrariesPane::new(show, window, cx));
                self.libraries = Some(pane.clone());
                pane.into()
            }
            Group::Servers => cx.new(|cx| ServersPane::new(scope, true, cx)).into(),
            Group::Sources => cx.new(|cx| SourcesPane::new(show, window, cx)).into(),
            Group::Connections => cx.new(|cx| ConnectionsPane::new(window, cx)).into(),
            Group::Artwork => cx.new(|cx| ArtworkPane::new(scope, window, cx)).into(),
            Group::Renaming => cx.new(|cx| RenamingPane::new(scope, window, cx)).into(),
            Group::Commands => cx.new(|cx| CommandsPane::new(window, cx)).into(),
            Group::Appearance => cx.new(|_| AppearancePane).into(),
            Group::Shortcuts => cx.new(|_| ShortcutsPane).into(),
            Group::System => cx.new(|cx| SystemPane::new(window, cx)).into(),
        }
    }

    pub fn show(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        match goal {
            Goal::Group(group) => self.open_group(group, window, cx),
            Goal::RulesOf(library) => {
                self.open_group(Group::Servers, window, cx);
                self.scope.update(cx, |scope, cx| {
                    scope.0 = Some(library);
                    cx.notify();
                });
            }
        }
    }

    /// Opens the group of a hit, scrolls to its row and lights it up for a moment.
    pub fn go_to(&mut self, Hit { group, row }: Hit, window: &mut Window, cx: &mut Context<Self>) {
        self.open_group(group, window, cx);
        let Some(key) = row else { return };
        if DETAILS.contains(&key) && group == Group::Libraries {
            self.libraries.iter().for_each(|pane| pane.update(cx, |pane, cx| pane.open_first(window, cx)));
        }
        cx.set_global(Found { key, scroll: Some(self.scroll.clone()) });
        self.found = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(FOUND_TIME).await;
            let _ = view.update(cx, |_, cx| {
                cx.set_global(Found { key: "", scroll: None });
                cx.notify();
            });
        }));
    }

    /// Opens the settings of one library.
    #[cfg(test)]
    pub fn open_library(&mut self, id: mm_domain::ids::LibraryId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_group(Group::Libraries, window, cx);
        self.libraries.iter().for_each(|pane| pane.update(cx, |pane, cx| pane.open(id, window, cx)));
    }

    #[cfg(test)]
    pub fn find(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| input.set_value(words.to_owned(), window, cx));
        cx.notify();
    }

    fn say_saved(&mut self, after: Duration, cx: &mut Context<Self>) {
        if read_only(cx).is_some() {
            // It counts until the app ends.
            return;
        }
        self.saved = Some(cx.spawn(async move |view, cx| {
            for (pause, shown) in [(after, true), (NEWS_TIME, false)] {
                cx.background_executor().timer(pause).await;
                let _ = view.update(cx, |view, cx| {
                    view.shows_saved = shown;
                    cx.notify();
                });
            }
        }));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.platform && key.key == "f" {
            self.search.update(cx, |input, cx| input.focus(window, cx));
            cx.stop_propagation();
        } else if key.key == "escape" && !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |input, cx| input.set_value("", window, cx));
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let colors = theme.colors.clone();
        let is_searching = !self.search.read(cx).value().trim().is_empty();
        let groups = Group::all(cx).iter().copied().enumerate().map(|(index, group)| {
            let label = group.text();
            let current = group == self.group && !is_searching;
            let hover = if current { colors.text } else { colors.hover };
            Button::new(("group", index))
                .accessibility_label(label)
                .selected(current)
                .debug_selector(move || format!("group {group:?}"))
                .justify_start()
                .flex_none()
                .h(px(36.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(theme.radius_control)
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .text_size(theme.text.body)
                .font_weight(FontWeight::MEDIUM)
                .bg(if current { colors.text } else { colors.bg })
                .text_color(if current { colors.surface_raised } else { colors.text })
                .hover(move |style| style.bg(hover))
                .focus_visible(|style| style.border_color(colors.focus))
                .child(icon(group.icon(), px(16.)))
                .child(label)
                .on_click(cx.listener(move |view, _, window, cx| view.open_group(group, window, cx)))
        });
        let groups: Vec<_> = groups.collect();
        div()
            .id("groups")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.))
            .w(px(226.))
            .h_full()
            .pt(px(48.))
            .px(px(10.))
            .bg(colors.bg)
            .child(div().mb(px(10.)).child(input(&self.search, cx).aria_label(t("settings.search")).cleanable(true)))
            .children(groups)
    }

    fn hits(query: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let hits = search_hits(query, cx);
        if hits.is_empty() {
            return explanation(tr("settings.nothing_found", &[("q", &query)]), cx)
                .debug_selector(|| "no hits".into())
                .into_any_element();
        }
        let hover = theme.colors.hover;
        let rows = hits.into_iter().enumerate().map(|(index, hit)| {
            let (title, group) = (hit.row.map_or(hit.group.text(), t), hit.group.text());
            Button::new(("hit", index))
                .accessibility_label(format!("{title}, {group}"))
                .debug_selector(move || format!("hit {index}"))
                .justify_start()
                .w_full()
                .min_h(px(48.))
                .px(px(10.))
                .gap(px(12.))
                .border_b_1()
                .border_color(theme.colors.line)
                .hover(move |style| style.bg(hover))
                .focus_visible(|style| style.bg(theme.colors.selected))
                .child(icon(hit.group.icon(), px(16.)))
                .child(div().flex_1().text_left().font_weight(FontWeight::SEMIBOLD).child(title))
                .when(hit.row.is_some(), |button| button.child(explanation(group, cx)))
                .child(icon("chevron-right", px(16.)))
                .on_click(cx.listener(move |view, _, window, cx| view.go_to(hit, window, cx)))
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().children(rows).into_any_element()
    }
}

fn search_hits(query: &str, cx: &App) -> Vec<Hit> {
    let mut hits = if query.trim().is_empty() { Vec::new() } else { search(query) };
    hits.retain(|hit| Group::all(cx).contains(&hit.group));
    hits
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let colors = theme.colors.clone();
        let query = self.search.read(cx).value().trim().to_owned();
        let (title, content) = if query.is_empty() {
            (self.group.text(), self.panes[&self.group].clone().into_any_element())
        } else {
            (t("settings.search_title"), Self::hits(&query, cx))
        };
        let saved = self.shows_saved.then(|| {
            div()
                .debug_selector(|| "saved".into())
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(theme.text.small)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.ok)
                .child(icon("check", px(16.)))
                .child(t("settings.saved"))
        });
        let head = div()
            .flex()
            .items_center()
            .mb(px(14.))
            .child(
                div()
                    .flex_1()
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(theme.text.h1 * theme.title_scale)
                    .line_height(relative(1.15))
                    .child(theme.title_case(title)),
            )
            .children(saved);
        div()
            .debug_selector(|| "settings".into())
            .relative()
            .size_full()
            .flex()
            .font_family(theme.font_ui.clone())
            .text_size(theme.text.body)
            .text_color(colors.text)
            .bg(colors.surface)
            .focus_area("settings", t("shell.settings"), &self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(self.side(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("pane")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .pt(px(28.))
                            .px(px(32.))
                            .pb(px(32.))
                            .child(head)
                            .child(content),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            // On top of both halves; it only moves the window.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .child(TitleBar::new().h(px(28.)).bg(gpui_kit::transparent_black()).border_0()),
            )
    }
}
