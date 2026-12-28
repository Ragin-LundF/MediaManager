//! The strip at the right edge that jumps to a letter.

use gpui_kit::base::Button;
use gpui_kit::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::LibraryView;
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;

impl LibraryView {
    /// `None` unless the titles are sorted by name and there is a choice.
    pub(super) fn letters(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.arranged.letters.len() < 2 {
            return None;
        }
        let folders = self.folders().len();
        let theme = theme(cx);
        let letters: Vec<_> = std::iter::once('#')
            .chain('A'..='Z')
            .map(|letter| {
                let position =
                    self.arranged.letters.iter().find(|(known, _)| *known == letter).map(|(_, at)| *at + folders);
                let button = Button::new(SharedString::from(format!("letter-{letter}")))
                    .accessibility_label(tr("library.letter", &[("letter", &letter)]))
                    // The keyboard has the arrow keys and the search.
                    .focusable(false)
                    .disabled(position.is_none())
                    .flex_shrink(1.)
                    .h(px(19.))
                    .w_full()
                    .justify_center()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.colors.text_muted)
                    .child(letter.to_string());
                match position {
                    None => button.opacity(0.4),
                    Some(position) => button
                        .hover(|style| style.bg(theme.colors.hover).text_color(theme.colors.text))
                        .on_click(cx.listener(move |view, _, _, cx| view.jump_to(position, cx))),
                }
            })
            .collect();
        Some(
            div()
                .id("letters")
                .debug_selector(|| "letters".into())
                .role(Role::Navigation)
                .aria_label(t("library.letters"))
                .absolute()
                .right(px(12.))
                .top_0()
                .bottom_0()
                .w(px(18.))
                .flex()
                .flex_col()
                .justify_center()
                .children(letters),
        )
    }

    fn jump_to(&mut self, position: usize, cx: &mut Context<Self>) {
        self.cursor = position;
        self.selection.forget_anchor();
        if let Some(rows) = &self.rows {
            self.scroll.scroll_to_item(rows.row_of(position), ScrollStrategy::Top);
        }
        cx.notify();
    }
}
