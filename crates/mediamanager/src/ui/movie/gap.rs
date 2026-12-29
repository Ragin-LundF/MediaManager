//! What the movie lacks, and the one button that closes the gap.

use gpui_kit::{Action as _, Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileProblem, MediaFile};

use super::page::{MoviePage, Shown, go};
use crate::app::actions::Primary;
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::route::Route;
use crate::app::title::Gap;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;
use crate::ui::widgets::media::{open_file, problem_text};

enum Fix {
    Open(Route),
    Run(Command),
    /// Shows a video in the Finder.
    Reveal(MediaFile),
}

impl MoviePage {
    /// The first video that may be damaged.
    fn damaged(&self) -> Option<(&MediaFile, FileProblem)> {
        self.movie()?.files.iter().find_map(|file| Some((file, *self.problems.get(&file.id)?)))
    }

    fn fix(&self, gap: Gap, shown: &Shown) -> Option<Fix> {
        Some(match gap {
            Gap::Damaged => Fix::Reveal(self.damaged()?.0.clone()),
            Gap::Match => Fix::Open(self.match_route(shown.library)),
            Gap::Poster => Fix::Open(Route::Artwork(self.item(), ArtworkKind::Poster)),
            Gap::Backdrop => Fix::Open(Route::Artwork(self.item(), ArtworkKind::Fanart)),
            Gap::Name => Fix::Open(Route::Rename(shown.library, Some([self.item()].into()))),
            Gap::Nfo => Fix::Run(Command::WriteNfo(shown.library, vec![self.item()])),
            Gap::Episodes | Gap::Tags => return None,
        })
    }

    /// `None` when nothing is missing.
    pub(super) fn gap_bar(&self, shown: &Shown, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let gap = shown.title.first_gap()?;
        let hint = match self.fix(gap, shown)? {
            Fix::Open(_) | Fix::Reveal(_) => commands::read_only(cx),
            Fix::Run(command) => commands::obstacle(&command, shown.library, cx),
        };
        let (text, button) = match gap {
            Gap::Damaged => ("movie.fix_damaged", "movie.fix_damaged_do"),
            Gap::Match | Gap::Episodes | Gap::Tags => ("movie.fix_match", "movie.fix_match_do"),
            Gap::Poster => ("movie.fix_poster", "movie.fix_poster_do"),
            Gap::Nfo => ("movie.fix_nfo", "movie.fix_nfo_do"),
            Gap::Name => ("movie.fix_name", "movie.fix_name_do"),
            Gap::Backdrop => ("movie.fix_backdrop", "movie.fix_backdrop_do"),
        };
        let reason = self.damaged().map_or("", |(_, problem)| problem_text(problem));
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
        Some(div().flex_none().child(counter(&tr(text, &[("reason", &reason)]), vec![button.into_any_element()], cx)))
    }

    pub(super) fn fix_gap(&self, shown: &Shown, window: &mut Window, cx: &mut Context<Self>) {
        match shown.title.first_gap().and_then(|gap| self.fix(gap, shown)) {
            Some(Fix::Open(route)) => go(route, window, cx),
            Some(Fix::Reveal(file)) => open_file(&file, false, window, cx),
            Some(Fix::Run(command)) if commands::obstacle(&command, shown.library, cx).is_none() => {
                commands::run(command, window, cx);
            }
            _ => {}
        }
    }
}
