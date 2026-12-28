//! What is done stands on the shelf, what is left are holes in it.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, px,
};

use super::flight::note;
use super::page::MatchPage;
use super::queue::Fate;
use crate::app::backend::online::{self, Source};
use crate::ui::widgets::shelf::{small_shelf, small_shelf_window, small_slot, small_spine};

impl MatchPage {
    pub(super) fn shelf(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let height = if window.viewport_size().height <= px(800.) { 76. } else { 100. };
        let log = self.queue.log();
        let flying = self.flight.as_ref().map(|flight| flight.index);
        let slots = small_shelf_window(self.queue.len(), log.len()).map(|place| {
            let done = log.get(place).filter(|index| flying != Some(**index));
            let back = done.and_then(|index| self.case_back(*index, height, window, cx));
            small_slot(back, cx).when(place == log.len(), |slot| slot.child(note(&self.places.slot)))
        });
        let slots = slots.collect();
        small_shelf(slots, height, cx).debug_selector(|| "done-shelf".into()).pt(px(8.))
    }

    /// The back of a title that is done. `None` for a file that stayed without one.
    fn case_back(&self, index: usize, height: f32, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entry = self.queue.entry(index);
        let (name, year, poster) = match &entry.fate {
            Fate::Taken(result) => {
                let poster = result.poster_url.as_ref().map(|url| online::picture(Source::Url(url.clone())));
                (result.title.as_str(), result.year, poster)
            }
            Fate::Matched => (entry.title.name(), entry.title.year(), entry.title.poster()),
            Fate::Open | Fate::Skipped | Fate::Dismissed => return None,
        };
        Some(small_spine(name, year, poster, height, window, cx).into_any_element())
    }
}
