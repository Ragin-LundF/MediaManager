use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use mm_domain::ids::JobId;
use mm_domain::jobs::{JobKind, JobProgress, JobState};
use mm_domain::library::LibraryKind;

use super::harness::start;
use crate::app::demo::{MOVIES, SERIES};
use crate::app::field::Field;
use crate::app::library_data::{Job, LibraryData, Shelf};
use crate::app::library_look::{Layout, Looks, Order};
use crate::app::route::Route;
use crate::ui::jobs::percent;
use crate::ui::shell::Workspace;

#[gpui_kit::test]
fn five_thousand_titles_scroll_and_open_by_keyboard(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    assert!(cx.debug_bounds("titles").is_some());
    for _ in 0..30 {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("right enter");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Movie(_) | Route::Match(..)), "{route:?}");
}

#[gpui_kit::test]
fn posters_and_names_on_the_rail_load_in_the_background(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    let ready = cx.update(|_, cx| crate::ui::images::ready(cx));
    assert!(ready > 20, "{ready}");
}

#[gpui_kit::test]
fn v_goes_through_the_layouts(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/series", cx);
    for expected in [Layout::Shelf, Layout::Table, Layout::Folders, Layout::Posters] {
        cx.simulate_keystrokes("v");
        assert_eq!(cx.update(|_, cx| Looks::of(SERIES, cx).layout), expected);
        assert!(cx.debug_bounds("titles").is_some());
    }
}

#[gpui_kit::test]
fn escape_takes_back_selection_then_filter(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?gap=poster", cx);
    assert!(cx.debug_bounds("counter").is_some(), "a gap has an action");
    cx.simulate_keystrokes("cmd-a escape");
    assert!(cx.debug_bounds("counter").is_some(), "the filter is still there");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("counter").is_none());
}
/// Shown and selected titles.
fn counts(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize) {
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| workspace.library_view(MOVIES).read(cx).counts())
}

fn click(selector: &'static str, modifiers: Modifiers, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not on screen")).center();
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn keys_and_clicks_build_one_selection(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("x");
    assert_eq!(counts(&workspace, cx).1, 1);
    cx.simulate_keystrokes("shift-right shift-right");
    assert_eq!(counts(&workspace, cx).1, 3);
    cx.simulate_keystrokes("shift-left");
    assert_eq!(counts(&workspace, cx).1, 2, "the range shrinks again");

    // The second title is selected; a click takes it out, Shift reaches from it to the fifth.
    click("title-1", Modifiers::command(), cx);
    assert_eq!(counts(&workspace, cx).1, 1);
    click("title-4", Modifiers::shift(), cx);
    assert_eq!(counts(&workspace, cx).1, 5);

    cx.simulate_keystrokes("cmd-a");
    assert_eq!(counts(&workspace, cx), (5214, 5214));
    cx.simulate_keystrokes("escape");
    assert_eq!(counts(&workspace, cx).1, 0);
    assert!(matches!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), Route::Library { .. }));
}

#[gpui_kit::test]
fn a_filter_from_the_popover_shows_as_a_chip_and_drops_hidden_titles_from_the_selection(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("cmd-a f");
    cx.run_until_parked();
    assert!(cx.debug_bounds("filter-values").is_some());
    click("value-Watched(true)", Modifiers::none(), cx);
    let (shown, selected) = counts(&workspace, cx);
    assert!(shown > 0 && shown < 5214, "{shown}");
    assert_eq!(selected, shown, "no action may hit a title nobody sees");
    assert!(cx.debug_bounds("chosen-filters").is_some());

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("filter-values").is_none());
    assert_eq!(counts(&workspace, cx).0, shown, "escape closed only the popover");
    cx.simulate_keystrokes("escape escape");
    assert_eq!(counts(&workspace, cx), (5214, 0));
}

#[gpui_kit::test]
fn a_header_sorts_and_turns_around_for_this_library_only(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?layout=table", cx);
    let order = |library, cx: &mut VisualTestContext| cx.update(|_, cx| Looks::of(library, cx).order);
    click("sort-Year", Modifiers::none(), cx);
    assert_eq!(order(MOVIES, cx), Order { by: Field::Year, reversed: false });
    click("sort-Year", Modifiers::none(), cx);
    assert_eq!(order(MOVIES, cx), Order { by: Field::Year, reversed: true });
    assert_eq!(order(SERIES, cx), Order::default());
}

#[gpui_kit::test]
fn letters_show_only_when_sorted_by_title(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?sort=title", cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("letters").is_some());
    cx.update(|_, cx| Looks::change(MOVIES, cx, |look| look.order = Order::default()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("letters").is_none());
}

#[gpui_kit::test]
fn a_right_click_means_the_title_under_the_mouse(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("x");
    let at = cx.debug_bounds("title-3").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    assert_eq!(counts(&workspace, cx).1, 1);
    // The first entry: match.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    let Route::Match(MOVIES, Some(items)) = route else { panic!("{route:?}") };
    assert_eq!(items.len(), 1);
}

#[gpui_kit::test]
fn nothing_pretends_to_start_without_the_app_behind_it(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?gap=nfo", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("counter").is_some());
    assert!(cx.debug_bounds("toast").is_none());
}

#[gpui_kit::test]
fn a_library_says_what_is_wrong(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?state=offline", cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("notice").is_some());
    assert!(cx.debug_bounds("titles").is_some(), "the last known titles stay");
    for state in ["loading", "empty", "error"] {
        cx.update(|_, cx| crate::app::demo::install(false, false, Some(state), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("titles").is_none(), "{state}");
        assert!(cx.debug_bounds("empty").is_some(), "{state}");
    }
}

#[gpui_kit::test]
fn enter_belongs_to_the_focused_button_before_the_page(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/series?gap=ep", cx);
    let copied = |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|item| item.text());
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(copied(cx), None, "the button was meant, not the action for the gap");

    let (_, cx) = start("lib/series?gap=ep", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(copied(cx).is_some());
}

#[gpui_kit::test]
fn videos_without_a_title_have_a_list_of_their_own(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?state=unassigned", cx);
    assert!(cx.debug_bounds("titles").is_some());
    let home = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    click("gap-unassigned", Modifiers::default(), cx);
    assert!(cx.debug_bounds("unassigned").is_some() && cx.debug_bounds("titles").is_none());
    // Nothing happens to titles that are out of sight.
    cx.simulate_keystrokes("down x enter");
    cx.run_until_parked();
    assert_eq!(counts(&workspace, cx).1, 0);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), home);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("unassigned").is_none() && cx.debug_bounds("titles").is_some());
}

#[gpui_kit::test]
fn an_empty_library_shows_how_far_its_first_scan_is(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    let mut show = |state, total| {
        let done = 30;
        cx.update(|_, cx| {
            LibraryData::update(cx, |data| {
                let id = data.libraries()[0].id;
                let kind = JobKind::Scan;
                let progress = JobProgress {
                    id: JobId(1),
                    kind,
                    state,
                    done,
                    total,
                    current: None,
                    error_count: 0,
                    seconds_left: None,
                    is_paused: false,
                };
                let job = Job {
                    progress,
                    library: Some(id),
                    is_quiet: false,
                    folders: Vec::new(),
                    has_news: false,
                    wants_answer: false,
                };
                assert_eq!(percent(&job), total.map(|_| 25), "an unknown amount is not 100 %");
                data.set_shelf(id, Shelf::new(Vec::new()));
                data.set_jobs(vec![job]);
            });
        });
        cx.run_until_parked();
        (cx.debug_bounds("reading").is_some(), cx.debug_bounds("PushButton empty-scan").is_some())
    };
    assert_eq!(show(JobState::Queued, None), (true, false));
    assert_eq!(show(JobState::Running, None), (true, false));
    assert_eq!(show(JobState::Running, Some(120)), (true, false));
    assert_eq!(show(JobState::Done, Some(120)), (false, true));
}

#[gpui_kit::test]
fn a_mixed_library_shows_and_filters_both_kinds(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=table", cx);
    cx.update(|_, cx| {
        LibraryData::update(cx, |data| {
            let mut libraries = data.libraries().to_vec();
            libraries[0].kind = LibraryKind::Mixed;
            data.set_libraries(libraries);
            let of = |id| data.shelf(id).unwrap().titles.iter().take(3).cloned().collect::<Vec<_>>();
            data.set_shelf(MOVIES, Shelf::new([of(MOVIES), of(SERIES)].concat()));
        });
    });
    assert_eq!(counts(&workspace, cx).0, 6);
    for column in ["sort-Runtime", "sort-Seasons", "sort-Size"] {
        assert!(cx.debug_bounds(column).is_some(), "{column}");
    }
    cx.simulate_keystrokes("f");
    click("value-Show", Modifiers::none(), cx);
    assert_eq!(counts(&workspace, cx).0, 3);
}
