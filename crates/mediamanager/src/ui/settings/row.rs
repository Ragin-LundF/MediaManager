//! What every group is built from: rows with a title, an explanation and a control.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, FontWeight, Global, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    ScrollHandle, SharedString, Styled as _, Window, canvas, div, point, px, relative,
};

use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};

/// The row that the search leads to. It lights up, and the window scrolls to it.
pub struct Found {
    pub key: &'static str,
    /// Taken when the row knows where it is.
    pub scroll: Option<ScrollHandle>,
}

impl Global for Found {}

type OnReset = Box<dyn Fn(&mut Window, &mut App)>;

/// A setting. Its title is the text of `key`, by which the search finds it.
#[derive(IntoElement)]
pub struct SettingRow {
    key: &'static str,
    detail: Option<SharedString>,
    problem: Option<SharedString>,
    on_reset: Option<OnReset>,
    control: Option<AnyElement>,
    below: Option<AnyElement>,
}

impl SettingRow {
    pub fn new(key: &'static str) -> Self {
        Self { key, detail: None, problem: None, on_reset: None, control: None, below: None }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Replaces the explanation by what is wrong.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// Marks a value that differs from the shared one, with a way back.
    pub fn own_value(mut self, differs: bool, on_reset: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = differs.then(|| Box::new(on_reset) as OnReset);
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Something wide, on a line of its own.
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let key = self.key;
        let is_found = cx.try_global::<Found>().is_some_and(|found| found.key == key);
        let is_plain = self.detail.is_none() && self.problem.is_none() && self.below.is_none();
        let own = self.on_reset.map(|on_reset| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .text_size(theme.text.small)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.accent_ink)
                .child(t("settings.differs"))
                .child(
                    PushButton::icon(
                        SharedString::from(format!("reset {key}")),
                        "rotate-ccw",
                        t("settings.use_shared"),
                    )
                    .on_click(move |_, window, cx| on_reset(window, cx)),
                )
        });
        let words = div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(t(key))).map(
            |words| match self.problem {
                Some(problem) => words.child(trouble(problem, cx)),
                None => words.children(self.detail.map(|detail| explanation(detail, cx))),
            },
        );
        div()
            .id(key)
            .debug_selector(move || format!("row {key}"))
            .py(px(if is_plain { 5. } else { 11. }))
            .border_b_1()
            .border_color(theme.colors.line)
            .relative()
            .when(is_found, |row| row.bg(theme.colors.selected).child(scroll_here()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .min_h(px(32.))
                    .child(words)
                    .children(own)
                    .children(self.control),
            )
            .children(self.below.map(|below| div().mt(px(8.)).child(below)))
    }
}

/// Brings the row around it into sight, once.
fn scroll_here() -> impl IntoElement {
    canvas(
        |bounds, window, cx| {
            let Some(scroll) = cx.global_mut::<Found>().scroll.take() else { return };
            let (view, offset) = (scroll.bounds(), scroll.offset());
            if bounds.top() < view.top() || bounds.bottom() > view.bottom() {
                // A third of the window above the row shows what it belongs to.
                scroll.set_offset(point(offset.x, offset.y + view.top() + view.size.height / 3. - bounds.top()));
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// Small and muted: explains what stands above.
pub fn explanation(text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = theme(cx);
    div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(text.into())
}

/// What is wrong and what to do about it.
pub fn trouble(text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .debug_selector(|| "problem".into())
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(theme.text.small)
        .text_color(theme.colors.error)
        .child(icon("circle-alert", px(14.)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// Heading of a few rows that belong together.
pub fn section(title: &str, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .mt(px(24.))
        .mb(px(4.))
        .font_family(theme.font_title.clone())
        .font_weight(theme.title_weight)
        .text_size(theme.text.h3 * theme.title_scale)
        .line_height(relative(1.2))
        .child(theme.title_case(title))
}

/// A box that shows what comes of the settings around it.
pub fn result_box(cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .p(px(16.))
        .rounded(theme.radius_panel)
        .border_1()
        .border_color(theme.colors.line_strong)
        .bg(theme.colors.surface_sunken)
}
