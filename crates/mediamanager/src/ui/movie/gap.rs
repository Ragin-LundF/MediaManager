//! What the movie lacks, and the one button that closes the gap.

use gpui_kit::{Action as _, Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use mm_domain::artwork::ArtworkKind;

use super::page::{MoviePage, Shown, go};
use crate::app::actions::Primary;
use crate::app::commands::{self, Command};
use crate::app::i18n::t;
use crate::app::route::Route;
use crate::app::title::Gap;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;

enum Fix {
    Open(Route),
    Run(Command),
}

impl MoviePage {
    fn fix(&self, gap: Gap, shown: &Shown) -> Option<Fix> {
        Some(match gap {
            Gap::Match => Fix::Open(self.match_route(shown.library)),
            Gap::Poster => Fix::Open(Route::Artwork(self.item(), ArtworkKind::Poster)),
            Gap::Backdrop => Fix::Open(Route::Artwork(self.item(), ArtworkKind::Fanart)),
            Gap::Name => Fix::Open(Route::Rename(shown.library, Some([self.item()].into()))),
            Gap::Nfo => Fix::Run(Command::WriteNfo(shown.library, vec![self.item()])),
            Gap::Episodes => return None,
        })
    }

    /// `None` when nothing is missing.
    pub(super) fn gap_bar(&self, shown: &Shown, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let gap = shown.title.first_gap()?;
        let hint = match self.fix(gap, shown)? {
            Fix::Open(_) => commands::read_only(cx),
            Fix::Run(command) => commands::obstacle(&command, shown.library, cx),
        };
        let (text, button) = match gap {
            Gap::Match | Gap::Episodes => ("movie.fix_match", "movie.fix_match_do"),
            Gap::Poster => ("movie.fix_poster", "movie.fix_poster_do"),
            Gap::Nfo => ("movie.fix_nfo", "movie.fix_nfo_do"),
            Gap::Name => ("movie.fix_name", "movie.fix_name_do"),
            Gap::Backdrop => ("movie.fix_backdrop", "movie.fix_backdrop_do"),
        };
        let button = PushButton::new("primary", t(button))
            .primary()
            .large()
            .key("⏎")
            .hint(hint)
            // Not as an action: the button may have the focus itself.
            .on_click(cx.listener(|page, _, window, cx| {
                page.focus_page(window, cx);
                window.dispatch_action(Primary.boxed_clone(), cx);
            }));
        Some(div().flex_none().child(counter(t(text), vec![button.into_any_element()], cx)))
    }

    pub(super) fn fix_gap(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Self>) {
        match shown.title.first_gap().and_then(|gap| self.fix(gap, shown)) {
            Some(Fix::Open(route)) => go(route, window, cx),
            Some(Fix::Run(command)) if commands::obstacle(&command, shown.library, cx).is_none() => {
                commands::run(command, window, cx);
            }
            _ => {}
        }
    }
}
