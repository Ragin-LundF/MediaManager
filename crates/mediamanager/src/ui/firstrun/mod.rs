//! The first start: language and look, media servers, libraries, key. Then the first scan fills the shelf.

mod shelf;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Rems, Render, Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, point, px, relative,
};

use crate::app::actions::{Back, Go, Primary};
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::settings::{
    Added, KeyField, NewLibrary, Scope, ServersPane, TMDB, explanation, language_choice, library_card, mode_choice,
    open_offline_buttons, theme_gallery,
};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::empty;
use crate::ui::widgets::shelf::board;
use shelf::spines;

/// Widest text and controls get.
const WIDTH: f32 = 940.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Look,
    Servers,
    Libraries,
    Key,
}

impl Step {
    const ALL: [Self; 4] = [Self::Look, Self::Servers, Self::Libraries, Self::Key];

    fn name(self) -> &'static str {
        match self {
            Self::Look => t("firstrun.look"),
            Self::Servers => t("settings.servers"),
            Self::Libraries => t("settings.libraries"),
            Self::Key => t("firstrun.key"),
        }
    }

    fn place(self) -> usize {
        self as usize
    }
}

pub fn page(window: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| FirstRun::new(window, cx));
    Page::new(&view, cx)
}

pub struct FirstRun {
    step: Step,
    servers: Entity<ServersPane>,
    new: Entity<NewLibrary>,
    /// Built for its step only, because it reads the keys.
    key: Option<Entity<KeyField>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl Focusable for FirstRun {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FirstRun {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scope = cx.new(|_| Scope::default());
        let new = cx.new(|cx| NewLibrary::new(false, window, cx));
        let subscriptions = [
            cx.observe_global::<LibraryData>(|_, cx| cx.notify()),
            // The primary button waits while a library is being added.
            cx.observe(&new, |_, _, cx| cx.notify()),
            cx.subscribe_in(&new, window, |view, _, _: &Added, window, cx| view.focus.focus(window, cx)),
        ];
        Self {
            step: Step::Look,
            servers: cx.new(|cx| ServersPane::new(scope, false, cx)),
            new,
            key: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn show(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if step == Step::Key && self.key.is_none() {
            let key = cx.new(|cx| KeyField::new(&TMDB, window, cx));
            // Its state decides what the primary button says.
            cx.observe(&key, |_, _, cx| cx.notify()).detach();
            self.key = Some(key);
        }
        self.step = step;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Why the next step has to wait.
    fn obstacle(&self, cx: &App) -> Option<&'static str> {
        if self.step != Step::Libraries {
            None
        } else if self.new.read(cx).is_open() {
            Some(t("firstrun.finish_library"))
        } else if LibraryData::global(cx).libraries().is_empty() {
            Some(t("firstrun.no_library"))
        } else {
            None
        }
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.obstacle(cx).is_some() {
            return;
        }
        match Step::ALL.get(self.step.place() + 1) {
            Some(step) => self.show(*step, window, cx),
            None => fill_the_shelf(window, cx),
        }
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step.place().checked_sub(1) {
            Some(before) => self.show(Step::ALL[before], window, cx),
            None => cx.propagate(),
        }
    }

    fn content(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hero = theme(cx).text.hero;
        let h1 = theme(cx).text.h1;
        match self.step {
            Step::Look => div()
                .child(heading(t("firstrun.title"), t("firstrun.text"), hero, cx))
                .child(
                    div().flex().flex_wrap().gap(px(26.)).mb(px(12.)).child(language_choice(cx)).child(mode_choice(cx)),
                )
                .child(theme_gallery(window, cx))
                .into_any_element(),
            Step::Servers => div()
                .child(heading(t("firstrun.servers_title"), t("firstrun.servers_text"), h1, cx))
                .child(self.servers.clone())
                .into_any_element(),
            Step::Libraries => {
                let libraries = LibraryData::global(cx).libraries().to_vec();
                let cards: Vec<_> = libraries.iter().map(|library| library_card(library, cx)).collect();
                div()
                    .child(heading(t("firstrun.libraries_title"), t("firstrun.libraries_text"), h1, cx))
                    .children(cards)
                    .child(div().mt(px(18.)).child(self.new.clone()))
                    .into_any_element()
            }
            Step::Key => div()
                .child(heading(t("firstrun.key_title"), t("firstrun.key_text"), h1, cx))
                .children(self.key.clone())
                .child(div().mt(px(12.)).child(explanation(t("settings.key_storage"), cx)))
                .into_any_element(),
        }
    }

    fn steps(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let steps = Step::ALL.map(|step| {
            let current = step == self.step;
            div()
                .pb(px(6.))
                .border_b_3()
                .border_color(if current { theme.colors.accent } else { gpui_kit::transparent_black() })
                .text_color(if current { theme.colors.text } else { theme.colors.text_muted })
                .font_weight(if current { FontWeight::BOLD } else { FontWeight::MEDIUM })
                .child(format!("{}. {}", step.place() + 1, step.name()))
        });
        let label = tr("firstrun.step", &[("n", &(self.step.place() + 1)), ("of", &Step::ALL.len())]);
        div().id("steps").role(Role::Group).aria_label(label).flex().gap(px(22.)).mb(px(18.)).children(steps)
    }

    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let next = match self.step {
            Step::Look => tr("firstrun.next", &[("step", &Step::Servers.name())]),
            Step::Servers => tr("firstrun.next", &[("step", &Step::Libraries.name())]),
            Step::Libraries => tr("firstrun.next", &[("step", &Step::Key.name())]),
            Step::Key if self.key.as_ref().is_some_and(|key| key.read(cx).is_set()) => t("firstrun.fill").to_owned(),
            Step::Key => t("firstrun.skip_and_fill").to_owned(),
        };
        let back = (self.step != Step::Look).then(|| {
            PushButton::new("back", t("common.back"))
                .large()
                .on_click(cx.listener(|view, _, window, cx| view.back(window, cx)))
        });
        let next = PushButton::new("next", next)
            .primary()
            .large()
            .hint(self.obstacle(cx))
            .on_click(cx.listener(|view, _, window, cx| view.next(window, cx)));
        let offline = if self.step == Step::Look { open_offline_buttons(cx) } else { Vec::new() };
        div()
            .flex()
            .gap(px(8.))
            .w_full()
            .max_w(px(WIDTH))
            .children(back)
            .children(offline)
            .child(div().flex_1())
            .child(next)
    }
}

/// Reads all libraries and shows the first.
fn fill_the_shelf(window: &mut Window, cx: &mut App) {
    let libraries: Vec<_> = LibraryData::global(cx).libraries().iter().map(|library| library.id).collect();
    let Some(first) = libraries.first().copied() else { return };
    for library in libraries {
        commands::run(Command::Scan(library), window, cx);
    }
    window.dispatch_action(Box::new(Go(Route::library(first))), cx);
}

fn heading(title: &str, text: &'static str, size: Rems, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    div()
        .mb(px(20.))
        .child(
            div()
                .mb(px(10.))
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(size * theme.title_scale)
                .line_height(relative(1.1))
                .child(theme.title_case(title)),
        )
        .child(div().text_size(theme.text.lead).text_color(theme.colors.text_muted).child(text))
}

impl Render for FirstRun {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if commands::read_only(cx).is_some() {
            let nothing = empty(t("offline.empty"), t("offline.empty_text"), false, Vec::new(), cx);
            return div()
                .debug_selector(|| "offline-empty".into())
                .focus_area("offline-empty", t("offline.empty"), &self.focus)
                .size_full()
                .flex()
                .child(nothing);
        }
        let step = self.step;
        let content = self.content(window, cx);
        let centered = || div().flex().flex_none().justify_center().w_full().px(px(32.));
        let body = div()
            .id("body")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pt(px(20.))
            .pb(px(20.))
            .child(centered().child(div().w_full().max_w(px(WIDTH)).child(self.steps(cx)).child(content)));
        // A small window needs the room for the controls.
        let has_shelf = window.viewport_size().height >= px(800.);
        div()
            .debug_selector(|| "first-run".into())
            .focus_area("first-run", t("firstrun.title"), &self.focus)
            .on_action(cx.listener(|view, _: &Primary, window, cx| view.next(window, cx)))
            .on_action(cx.listener(|view, _: &Back, window, cx| view.back(window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .debug_selector(move || format!("step {step:?}"))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(centered().py(px(14.)).child(self.buttons(cx)))
            .when(has_shelf, |page| page.child(centered().child(spines(step.place(), cx))).child(board(cx)))
    }
}
