//! What can be done with the selected titles, or about the gap that is shown.

use gpui_kit::{Context, IntoElement, ParentElement as _, div};

use super::LibraryView;
use crate::app::actions::{Back, Primary};
use crate::app::i18n::{number, t, tr};
use crate::app::title::Gap;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;

impl LibraryView {
    /// Nothing selected and no gap: no bar.
    pub(super) fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let primary = |label: String| {
            PushButton::new("primary", label)
                .primary()
                .large()
                .key("⏎")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Primary), cx))
                .into_any_element()
        };
        if !self.selected.is_empty() {
            let text = match self.selected.len() {
                1 => t("library.selected_one").to_owned(),
                count => tr("library.selected", &[("n", &number(count))]),
            };
            let clear = PushButton::new("clear", t("library.clear"))
                .quiet()
                .key("esc")
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx))
                .into_any_element();
            return Some(div().child(counter(&text, vec![clear, primary(t("library.match").to_owned())], cx)));
        }
        let gap = self.filter.gap.filter(|_| !self.shown.is_empty())?;
        let count = self.shown.len();
        let text = tr(fix_keys(gap).0, &[("n", &number(count))]);
        Some(div().child(counter(&text, vec![primary(fix_button(gap, count))], cx)))
    }
}

pub(super) fn fix_button(gap: Gap, count: usize) -> String {
    tr(fix_keys(gap).1, &[("n", &number(count))])
}

fn fix_keys(gap: Gap) -> (&'static str, &'static str) {
    match gap {
        Gap::Match => ("fix.match", "fix.match_do"),
        Gap::Poster => ("fix.poster", "fix.poster_do"),
        Gap::Nfo => ("fix.nfo", "fix.nfo_do"),
        Gap::Name => ("fix.name", "fix.name_do"),
        Gap::Backdrop => ("fix.backdrop", "fix.backdrop_do"),
        Gap::Episodes => ("fix.episodes", "fix.episodes_do"),
    }
}
