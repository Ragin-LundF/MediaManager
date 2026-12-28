//! While a rename runs: a shelf that fills title by title.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    Window, div, px,
};
use mm_domain::ids::{ItemRef, JobId, LibraryId};

use super::page::{Preview, RenamePage};
use crate::app::backend::Backend;
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::Title;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;
use crate::ui::widgets::shelf::{small_shelf, small_shelf_window, small_slot, small_spine};

/// The place of a title on the shelf.
pub struct Slot {
    name: String,
    /// `None` for what is not in the lists.
    title: Option<Title>,
    /// What the job renames of it: a show has many.
    items: Vec<ItemRef>,
}

/// The titles that the button renames, in the order of the job.
pub(super) fn slots(preview: &Preview, library: LibraryId, cx: &App) -> Rc<[Slot]> {
    let shelf = LibraryData::global(cx).shelf(library);
    let known: HashMap<ItemRef, &Title> =
        shelf.into_iter().flat_map(|shelf| shelf.titles.iter()).map(|title| (title.item(), title)).collect();
    let titles = preview.titles.iter().enumerate().filter(|(index, _)| !preview.left_out.contains(index));
    let slots = titles.filter_map(|(_, change)| {
        let running: Vec<(usize, ItemRef)> = change.running(&preview.plan).collect();
        let first = running.first()?.0;
        let items = running.into_iter().map(|(_, item)| item).collect();
        Some((first, Slot { name: change.name.clone(), title: known.get(&change.item).copied().cloned(), items }))
    });
    let mut slots: Vec<(usize, Slot)> = slots.collect();
    slots.sort_by_key(|(first, _)| *first);
    slots.into_iter().map(|(_, slot)| slot).collect()
}

/// Whether each title the job is through with has its new name. `done` counts items, with the failed ones.
fn fates(slots: &[Slot], done: usize, failed: &HashSet<ItemRef>) -> Vec<bool> {
    let mut done = done.saturating_sub(failed.len());
    let mut fates = Vec::new();
    for slot in slots {
        let good = slot.items.iter().filter(|item| !failed.contains(item)).count();
        if good > done {
            break;
        }
        done -= good;
        // The job names failures at its start too, long before it gets to the title.
        if done == 0 && good == 0 {
            break;
        }
        fates.push(good == slot.items.len());
    }
    fates
}

/// The shelf, and the way to stop the job.
pub(super) fn running(
    job: JobId,
    slots: &[Slot],
    window: &mut Window,
    cx: &mut Context<RenamePage>,
) -> Vec<AnyElement> {
    let progress = LibraryData::global(cx).jobs().iter().find(|known| known.progress.id == job);
    let done = progress.map_or(0, |known| known.progress.done as usize);
    let current = progress.and_then(|known| known.progress.current.clone()).unwrap_or_default();
    let errors = Backend::app(cx).map_or_default(|app| app.job_errors(job));
    let failed: HashSet<ItemRef> = errors.iter().filter_map(|error| error.item).collect();
    let fates = fates(slots, done, &failed);
    let height = if window.viewport_size().height <= px(800.) { 120. } else { 190. };
    let places = small_shelf_window(slots.len(), fates.len()).map(|place| {
        let slot = &slots[place];
        let back = fates.get(place).is_some_and(|is_renamed| *is_renamed).then(|| {
            let title = slot.title.as_ref();
            let (year, poster) = (title.and_then(Title::year), title.and_then(Title::poster));
            small_spine(&slot.name, year, poster, height, window, cx).into_any_element()
        });
        small_slot(back, cx)
    });
    let places = places.collect();
    let shelf = small_shelf(places, height, cx);
    let theme = theme(cx);
    let counted = tr("rename.progress", &[("a", &number(fates.len())), ("b", &number(slots.len()))]);
    let body = div()
        .debug_selector(|| "rename-running".into())
        .flex()
        .flex_col()
        .flex_1()
        .justify_center()
        .gap(px(6.))
        .child(
            div()
                .px(px(20.))
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h2 * theme.title_scale)
                .child(theme.title_case(&counted)),
        )
        .child(
            div()
                .px(px(20.))
                .h(px(24.))
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.text_muted)
                .child(current),
        )
        .child(shelf.mt(px(14.)));
    let stop = PushButton::new("stop-rename", t("activity.stop"))
        .large()
        .on_click(move |_, _, cx| commands::cancel_job(job, cx));
    vec![body.into_any_element(), counter(t("rename.running"), vec![stop.into_any_element()], cx).into_any_element()]
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::MovieId;

    use super::*;

    #[test]
    fn titles_stand_once_all_their_items_are_done_and_failed_ones_stay_holes() {
        let item = |id| ItemRef::Movie(MovieId(id));
        let slot = |items: &[i64]| Slot {
            name: String::new(),
            title: None,
            items: items.iter().map(|id| item(*id)).collect(),
        };
        let slots = [slot(&[1, 2]), slot(&[3]), slot(&[4])];
        assert_eq!(fates(&slots, 1, &HashSet::new()), [false; 0]);
        assert_eq!(fates(&slots, 3, &HashSet::new()), [true, true]);
        let failed = HashSet::from([item(3)]);
        assert_eq!(fates(&slots, 1, &failed), [false; 0], "refused at the start");
        assert_eq!(fates(&slots, 4, &failed), [true, false, true]);
    }
}
