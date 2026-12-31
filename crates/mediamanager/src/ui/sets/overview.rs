use std::collections::HashMap;

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollStrategy, SharedString, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, div, px, relative, uniform_list,
};
use mm_app::ScrapeOptions;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId};
use mm_domain::movies::{ListedMovie, MovieSet};

use super::slots::{Slot, hole_front, missing_count, missing_text, slots};
use super::{Movies, color, count_text};
use crate::app::actions::{Go, Primary};
use crate::app::backend::{self, error_text};
use crate::app::commands::{self, Command, WithFiles};
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::{Title, fold};
use crate::ui::RAIL_WIDTH;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, focus_ring, gap_label};
use crate::ui::widgets::shelf::{board, poster_or_sleeve};
use crate::ui::widgets::{counter, crumb, empty};

const LEAST_WIDTH: f32 = 430.;
const GAP: f32 = 28.;
const PADDING: f32 = 20.;
const COVER_WIDTH: f32 = 88.;
const COVER_GAP: f32 = 9.;

pub fn page(library: LibraryId, window: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| SetsPage::new(library, window, cx));
    Page::new(&view, cx)
}

struct SetsPage {
    library: LibraryId,
    movies: Movies,
    /// `None` until they are loaded.
    sets: Option<Result<Vec<MovieSet>, SharedString>>,
    lists: HashMap<MovieSetId, Vec<ListedMovie>>,
    only_incomplete: bool,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    loading: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl SetsPage {
    fn new(library: LibraryId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = [
            cx.observe_global::<LibraryData>(|page, cx| {
                if page.movies.update(page.library, cx) {
                    page.load(cx);
                }
                cx.notify();
            }),
            // Back from a set that was changed; one without movies changes no title.
            cx.on_focus(&focus, window, |page, _, cx| page.load(cx)),
        ];
        let mut page = Self {
            library,
            movies: Movies::default(),
            sets: None,
            lists: HashMap::new(),
            only_incomplete: false,
            scroll: UniformListScrollHandle::new(),
            focus,
            loading: Task::ready(()),
            _subscriptions: subscriptions,
        };
        page.movies.update(library, cx);
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (sets, lists) = (backend::movie_sets(cx), backend::set_lists(cx));
        self.loading = cx.spawn(async move |page, cx| {
            let loaded = async { mm_app::Result::Ok((sets.await?, lists.await?)) }.await;
            let _ = page.update(cx, |page, cx| {
                page.sets = Some(match loaded {
                    Ok((sets, lists)) => {
                        page.lists = lists;
                        Ok(page.of_library(sets))
                    }
                    Err(error) => Err(error_text(&error).into()),
                });
                cx.notify();
            });
        });
    }

    /// The sets with movies of this library, and those without any, by name.
    fn of_library(&self, mut sets: Vec<MovieSet>) -> Vec<MovieSet> {
        sets.retain(|set| set.movies.is_empty() || set.movies.iter().any(|id| self.movies.get(*id).is_some()));
        sets.sort_by_cached_key(|set| fold(set.sort_name.as_ref().unwrap_or(&set.name)));
        sets
    }

    fn list_of(&self, set: &MovieSet) -> &[ListedMovie] {
        self.lists.get(&set.id).map_or(&[], Vec::as_slice)
    }

    /// Those the label on the edge picks.
    fn shown<'a>(&self, sets: &'a [MovieSet]) -> Vec<&'a MovieSet> {
        sets.iter().filter(|set| !self.only_incomplete || missing_count(self.list_of(set)) > 0).collect()
    }

    fn strip(&self, sets: &[MovieSet], window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_compact = window.viewport_size().width < px(WIDE);
        let incomplete = sets.iter().filter(|set| missing_count(self.list_of(set)) > 0).count();
        let label = |id: &'static str, count, text, only_incomplete| {
            gap_label(id, count, text, None, self.only_incomplete == only_incomplete, is_compact, cx)
                .debug_selector(|| id.to_owned())
                .on_click(cx.listener(move |page, _, _, cx| page.filter(only_incomplete && !page.only_incomplete, cx)))
        };
        let labels = [
            label("gap-all", sets.len(), t("gap.all"), false),
            label("gap-incomplete", incomplete, t("sets.incomplete"), true),
        ];
        div().flex().flex_none().items_center().h(px(56.)).gap(px(5.)).px(px(16.)).children(labels)
    }

    fn filter(&mut self, only_incomplete: bool, cx: &mut Context<Self>) {
        self.only_incomplete = only_incomplete;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn has_sets(&self) -> bool {
        matches!(&self.sets, Some(Ok(sets)) if !sets.is_empty())
    }

    /// Finds out which movies belong to the sets.
    fn look_up(&self) -> Command {
        let sets = self.sets.iter().flatten().flatten().map(|set| ItemRef::MovieSet(set.id));
        // The lists are for the app only.
        Command::Match(self.library, sets.collect(), ScrapeOptions::for_set_lists(), WithFiles::No)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a handful of columns and covers"
    )]
    fn rows(&self, count: usize, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * PADDING;
        let columns = (((room + GAP) / (LEAST_WIDTH + GAP)) as usize).max(1);
        let width = (room - GAP * (columns - 1) as f32) / columns as f32;
        let covers = ((width - 16. + COVER_GAP) / (COVER_WIDTH + COVER_GAP)) as usize;
        let list = cx.processor(move |page, rows: std::ops::Range<usize>, window: &mut Window, cx| {
            let Some(Ok(sets)) = &page.sets else { return Vec::new() };
            let sets = page.shown(sets);
            let lines = rows.filter_map(|row| sets.chunks(columns).nth(row));
            let lines: Vec<AnyElement> = lines
                .map(|sets| {
                    let cards: Vec<_> = sets.iter().map(|set| page.card(set, covers, width, window, cx)).collect();
                    div().flex().gap(px(GAP)).px(px(PADDING)).pb(px(22.)).children(cards).into_any_element()
                })
                .collect();
            lines
        });
        uniform_list("sets", count.div_ceil(columns), list).track_scroll(&self.scroll).flex_1().pt(px(6.))
    }

    fn card(&self, set: &MovieSet, covers: usize, width: f32, window: &mut Window, cx: &mut App) -> Button {
        let theme = theme(cx);
        let color = color(self.library, cx);
        let list = self.list_of(set);
        let movies: Vec<MovieId> = set.movies.iter().copied().filter(|id| self.movies.get(*id).is_some()).collect();
        let slots = slots(&movies, list, |id| self.movies.get(id).and_then(Title::year));
        // The last place says how many more there are.
        let shown = if slots.len() > covers { covers - 1 } else { slots.len() };
        let more = slots.len() - shown;
        let mut fronts: Vec<AnyElement> = Vec::with_capacity(shown);
        for slot in &slots[..shown] {
            fronts.push(match slot {
                Slot::Hole(hole) => hole_front(hole, px(COVER_WIDTH), cx).into_any_element(),
                Slot::Movie(index) => {
                    let Some(title) = self.movies.get(movies[*index]) else { continue };
                    let front = poster_or_sleeve(title, color, px(COVER_WIDTH), window, cx);
                    front.shadow(theme.shadow_case.clone()).into_any_element()
                }
            });
        }
        let route = Route::Set(self.library, set.id);
        let count = count_text(movies.len());
        let missing = missing_text(missing_count(list));
        let label = [Some(set.name.clone()), Some(count.clone()), missing.clone()];
        Button::new(SharedString::from(format!("set-{}", set.id.0)))
            .debug_selector(|| format!("set-card-{}", set.id.0))
            .accessibility_label(label.into_iter().flatten().collect::<Vec<_>>().join(", "))
            .flex_col()
            .items_start()
            .flex_none()
            .w(px(width))
            .rounded(theme.radius_case)
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(
                div()
                    .flex()
                    .items_end()
                    .w_full()
                    .h(px(COVER_WIDTH * 1.5 + 8.))
                    .px(px(8.))
                    .gap(px(COVER_GAP))
                    .children(fronts)
                    .when(more > 0, |line| {
                        line.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .w(px(COVER_WIDTH))
                                .h(px(COVER_WIDTH * 1.5))
                                .rounded(theme.radius_case)
                                .bg(theme.colors.surface)
                                .text_color(theme.colors.text_muted)
                                .child(format!("+{more}")),
                        )
                    }),
            )
            .child(div().w_full().child(board(cx)))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .w_full()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(theme.font_title.clone())
                            .font_weight(theme.title_weight)
                            .text_size(theme.text.h3 * theme.title_scale)
                            .line_height(relative(1.2))
                            .child(theme.title_case(&set.name)),
                    )
                    .child(div().flex_none().text_color(theme.colors.text_muted).child(count))
                    .children(missing.map(|text| div().flex_none().text_color(theme.colors.warn).child(text))),
            )
            .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx))
    }

    fn new_set(&self, window: &mut Window, cx: &mut Context<Self>) {
        if commands::no_changes(self.library, cx).is_none() {
            window.dispatch_action(Box::new(Go(Route::EditSet(self.library, MovieSetId::NEW))), cx);
        }
    }
}

impl Focusable for SetsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SetsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = LibraryData::global(cx).library(self.library).map_or_default(|library| library.name.clone());
        let new = PushButton::new("new-set", t("sets.new"))
            .primary()
            .large()
            .key("⏎")
            .hint(commands::no_changes(self.library, cx))
            .on_click(cx.listener(|page, _, window, cx| page.new_set(window, cx)))
            .into_any_element();
        let sets = self.sets.take();
        let (content, text) = match &sets {
            None => (div().flex_1().into_any_element(), String::new()),
            Some(Err(text)) => (empty(t("sets.not_loaded"), text, false, vec![], cx).into_any_element(), String::new()),
            Some(Ok(sets)) if sets.is_empty() => {
                (empty(t("sets.none"), t("sets.none_text"), true, vec![], cx).into_any_element(), String::new())
            }
            Some(Ok(sets)) => {
                let shown = self.shown(sets);
                let missing: usize = shown.iter().map(|set| missing_count(self.list_of(set))).sum();
                let count = tr("sets.count", &[("n", &number(shown.len()))]);
                let text = match missing {
                    0 => count,
                    1 => format!("{count}, {}", t("sets.lacks_one")),
                    _ => format!("{count}, {}", tr("sets.lacks", &[("n", &number(missing))])),
                };
                let content = if shown.is_empty() {
                    let all = PushButton::new("show-all", t("library.show_all"))
                        .on_click(cx.listener(|page, _, _, cx| page.filter(false, cx)))
                        .into_any_element();
                    empty(t("sets.complete"), t("sets.complete_text"), false, vec![all], cx).into_any_element()
                } else {
                    self.rows(shown.len(), window, cx).into_any_element()
                };
                let strip = self.strip(sets, window, cx);
                (div().flex().flex_col().flex_1().min_h_0().child(strip).child(content).into_any_element(), text)
            }
        };
        self.sets = sets;
        let look_up = self.has_sets().then(|| {
            PushButton::new("look-up", t("sets.look_up"))
                .with_icon("refresh-cw")
                .tip(t("sets.look_up_tip"))
                .hint(commands::no_changes(self.library, cx))
                .on_click(cx.listener(|page, _, window, cx| commands::run(page.look_up(), window, cx)))
                .into_any_element()
        });
        div()
            .debug_selector(|| "sets-page".into())
            .focus_area("sets-page", t("shell.sets"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|page, _: &Primary, window, cx| {
                if page.focus.is_focused(window) {
                    page.new_set(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(crumb(name))
            .child(content)
            .child(counter(&text, look_up.into_iter().chain([new]).collect(), cx))
    }
}
