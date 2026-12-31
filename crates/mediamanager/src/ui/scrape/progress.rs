//! What each source does while the user waits, or what it had when nothing was found.

use gpui_kit::{App, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px};
use mm_app::SearchStep;
use mm_domain::metadata::Provider;

use crate::app::edit_values::provider_name;
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;

#[derive(Default)]
pub(super) struct Progress {
    /// In the order in which they were asked. The last one is the current one.
    sources: Vec<(Provider, SearchStep)>,
    is_pausing: bool,
    /// The titles are known, their pictures are not.
    loads_pictures: bool,
}

impl Progress {
    pub(super) fn add(&mut self, step: SearchStep) {
        self.is_pausing = step == SearchStep::Pausing;
        match step {
            SearchStep::Pausing | SearchStep::Resumed | SearchStep::Results(_) => {}
            SearchStep::Pictures => self.loads_pictures = true,
            SearchStep::Searching(provider) => {
                // One source can be asked by id and then by name.
                self.sources.retain(|(known, _)| *known != provider);
                self.sources.push((provider.clone(), SearchStep::Searching(provider)));
            }
            step => {
                if let Some((_, current)) = self.sources.last_mut() {
                    *current = step;
                }
            }
        }
    }

    fn lines(&self) -> Vec<String> {
        let last = self.sources.len().saturating_sub(1);
        let line = |(index, (provider, step)): (usize, &(Provider, SearchStep))| {
            let is_pausing = self.is_pausing && index == last && !self.loads_pictures;
            let text = match step {
                _ if is_pausing => t("match.step_pausing").to_owned(),
                SearchStep::Comparing(1) => t("match.step_comparing_one").to_owned(),
                SearchStep::Comparing(count) => tr("match.step_comparing", &[("n", count)]),
                SearchStep::Found(0) => t("match.step_nothing").to_owned(),
                SearchStep::Found(1) => t("match.step_found_one").to_owned(),
                SearchStep::Found(count) => tr("match.step_found", &[("n", count)]),
                SearchStep::Failed => t("match.step_failed").to_owned(),
                _ => t("match.step_searching").to_owned(),
            };
            format!("{}: {text}", provider_name(provider))
        };
        let pictures = self.loads_pictures.then(|| t("match.step_pictures").to_owned());
        self.sources.iter().enumerate().map(line).chain(pictures).collect()
    }

    pub(super) fn draw(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = theme(cx);
        div()
            .debug_selector(|| "match-progress".into())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .text_size(theme.text.small)
            .text_color(theme.colors.text_muted)
            .children(self.lines().into_iter().map(|line| div().child(line)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_source_has_one_line_with_its_last_step() {
        let mut progress = Progress::default();
        let mut after = |steps: &[SearchStep]| {
            steps.iter().cloned().for_each(|step| progress.add(step));
            progress.lines()
        };
        let main = SearchStep::Searching(Provider::MusicBrainz);
        assert_eq!(after(&[main.clone(), main]), ["MusicBrainz: searching…"]);
        let comparing = "MusicBrainz: 2 possible results, comparing their tracks…";
        assert_eq!(after(&[SearchStep::Comparing(2)]), [comparing]);
        assert_eq!(after(&[SearchStep::Pausing]), ["MusicBrainz: overloaded, trying again…"]);
        assert_eq!(after(&[SearchStep::Resumed]), [comparing]);
        let next = [SearchStep::Found(0), SearchStep::Searching(Provider::Discogs)];
        assert_eq!(after(&next), ["MusicBrainz: nothing found", "Discogs: searching…"]);
        let end = [SearchStep::Found(1), SearchStep::Pictures, SearchStep::Pausing];
        assert_eq!(
            after(&end),
            ["MusicBrainz: nothing found", "Discogs: finished, 1 possible result", "Loading pictures…"]
        );
    }
}
