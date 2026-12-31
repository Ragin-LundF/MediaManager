use gpui_kit::base::Button;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};

use super::Form;
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, focus_ring, icon, on_demand};

const LABEL_WIDTH: f32 = 116.;

impl Form {
    fn row(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let state = &self.fields[index];
        let field = &state.field;
        let locked = self.locked.as_ref().zip(field.lock).is_some_and(|(locked, lock)| locked.contains(lock));
        let problem = state.problem.clone().or_else(|| self.clears(index, cx));
        let has_problem = problem.is_some();
        let below = match (problem, field.hint) {
            (Some(problem), _) => Some((problem, theme.colors.error)),
            (None, Some(hint)) => Some((SharedString::from(t(hint)), theme.colors.text_muted)),
            _ => None,
        };
        div()
            .debug_selector(|| format!("field-{}", field.id))
            .group(field.id)
            .focus_area(field.id, t(field.label), &state.focus)
            .flex()
            .flex_none()
            .items_start()
            .gap(px(10.))
            .mb(px(9.))
            .child(
                div()
                    .w(px(LABEL_WIDTH))
                    .flex_none()
                    .pt(px(7.))
                    .line_height(relative(1.3))
                    .text_color(theme.colors.text_muted)
                    .child(t(field.label)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(state.editor.control(field, index, locked, &self.reveal, cx))
                    .children(below.map(|(text, color)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(theme.text.small)
                            .text_color(color)
                            .when(has_problem, |line| {
                                line.debug_selector(|| format!("problem-{}", field.id))
                                    .child(icon("circle-alert", px(14.)))
                            })
                            .child(div().flex_1().min_w_0().child(text))
                    })),
            )
            .when(self.locked.is_some(), |row| {
                row.child(match field.lock {
                    Some(_) if locked => self.lock(index, locked, cx),
                    // Open locks would only say twenty times that nothing is locked.
                    Some(_) => on_demand(field.id.into(), &state.focus, window, cx)
                        .flex_none()
                        .child(self.lock(index, locked, cx))
                        .into_any_element(),
                    None => div().w(px(32.)).flex_none().into_any_element(),
                })
            })
            .into_any_element()
    }

    fn lock(&self, index: usize, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let field = &self.fields[index].field;
        let as_a_whole = self.locked.as_ref().is_some_and(|locks| locks.all);
        let tip = match (as_a_whole, locked) {
            (true, _) => t("form.locked_as_a_whole"),
            (_, true) => t("form.locked"),
            _ => t("form.unlocked"),
        };
        Button::new(("lock", index))
            .debug_selector(|| format!("lock-{}", field.id))
            .accessibility_label(format!("{}: {tip}", tr("form.lock_field", &[("name", &t(field.label))])))
            .selected(locked)
            .disabled(as_a_whole)
            .flex_none()
            .size(px(32.))
            .rounded(theme.radius_control)
            .text_color(theme.colors.text_muted)
            .map(|button| {
                if locked {
                    button.bg(theme.colors.accent).text_color(theme.colors.on_accent)
                } else {
                    button.hover(|style| style.bg(theme.colors.hover))
                }
            })
            .when(as_a_whole, |button| button.opacity(0.6))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .child(icon(if locked { "lock" } else { "lock-open" }, px(16.)))
            .on_click(cx.listener(move |form, _, _, cx| form.toggle_lock(index, cx)))
            .into_any_element()
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let mut lines = Vec::new();
        for (title, range) in self.groups.clone() {
            let heading = div()
                .flex_none()
                .mt(px(if lines.is_empty() { 0. } else { 17. }))
                .mb(px(12.))
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h3 * theme.title_scale)
                .line_height(relative(1.2))
                .child(theme.title_case(t(title)));
            lines.push(heading.into_any_element());
            lines.extend(range.map(|index| self.row(index, window, cx)));
        }
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("form")
                    .debug_selector(|| "form".into())
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.reveal.scroll)
                    .pt(px(8.))
                    .pb(px(32.))
                    // Room for the focus ring and the scroll bar.
                    .pl(px(4.))
                    .pr(px(16.))
                    .children(lines),
            )
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.reveal.scroll)))
    }
}
