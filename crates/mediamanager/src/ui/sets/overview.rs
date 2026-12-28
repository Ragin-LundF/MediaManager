use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, UniformListScrollHandle, Window, div,
    px, relative, uniform_list,
};
use mm_domain::ids::{LibraryId, MovieSetId};
use mm_domain::movies::MovieSet;

use super::{Movies, color, count_text};
use crate::app::actions::{Go, Primary};
use crate::app::backend::{self, error_text};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::{Title, fold};
use crate::ui::RAIL_WIDTH;
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, focus_ring};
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
        let sets = backend::movie_sets(cx);
        self.loading = cx.spawn(async move |page, cx| {
            let sets = sets.await;
            let _ = page.update(cx, |page, cx| {
                page.sets = Some(match sets {
                    Ok(sets) => Ok(page.of_library(sets)),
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

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a handful of columns and covers"
    )]
    fn rows(&self, sets: &[MovieSet], window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * PADDING;
        let columns = (((room + GAP) / (LEAST_WIDTH + GAP)) as usize).max(1);
        let width = (room - GAP * (columns - 1) as f32) / columns as f32;
        let covers = ((width - 16. + COVER_GAP) / (COVER_WIDTH + COVER_GAP)) as usize;
        let list = cx.processor(move |page, rows: std::ops::Range<usize>, window: &mut Window, cx| {
            let Some(Ok(sets)) = &page.sets else { return Vec::new() };
            let lines = rows.filter_map(|row| sets.chunks(columns).nth(row));
            let lines: Vec<AnyElement> = lines
                .map(|sets| {
                    let cards: Vec<_> = sets.iter().map(|set| page.card(set, covers, width, window, cx)).collect();
                    div().flex().gap(px(GAP)).px(px(PADDING)).pb(px(22.)).children(cards).into_any_element()
                })
                .collect();
            lines
        });
        uniform_list("sets", sets.len().div_ceil(columns), list).track_scroll(&self.scroll).flex_1().pt(px(6.))
    }

    fn card(&self, set: &MovieSet, covers: usize, width: f32, window: &mut Window, cx: &mut App) -> Button {
        let theme = theme(cx);
        let color = color(self.library, cx);
        let titles: Vec<&Title> = set.movies.iter().filter_map(|id| self.movies.get(*id)).collect();
        // The last place says how many more there are.
        let shown = if titles.len() > covers { covers - 1 } else { titles.len() };
        let more = titles.len() - shown;
        let fronts: Vec<_> = titles[..shown]
            .iter()
            .map(|title| poster_or_sleeve(title, color, px(COVER_WIDTH), window, cx).shadow(theme.shadow_case.clone()))
            .collect();
        let route = Route::Set(self.library, set.id);
        let count = count_text(titles.len());
        Button::new(SharedString::from(format!("set-{}", set.id.0)))
            .accessibility_label(format!("{}, {count}", set.name))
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
                    .child(div().flex_none().text_color(theme.colors.text_muted).child(count)),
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
                let count = tr("sets.count", &[("n", &number(sets.len()))]);
                (self.rows(sets, window, cx).into_any_element(), count)
            }
        };
        self.sets = sets;
        div()
            .debug_selector(|| "sets-page".into())
            .track_focus(&self.focus)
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
            .child(counter(&text, vec![new], cx))
    }
}
