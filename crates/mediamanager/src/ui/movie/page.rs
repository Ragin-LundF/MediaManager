use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    Action as _, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Task, Window, div, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileProblem, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId, MovieId};
use mm_domain::movies::Movie;

use crate::app::actions::{Back, EditTitle, Go, MatchAgain, MoveLeft, MoveRight, Play, Primary, ShowArtwork};
use crate::app::backend::{self, error_text};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::ui::library::LibraryView;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::media::{open_file, versions};
use crate::ui::widgets::{crumb_with, empty, toast_problem};

/// Around the case, in windows with room and in narrow ones.
const PADDING: [f32; 2] = [32., 20.];

/// `library` knows the neighbours of the movie: the order and filter that the user came from.
pub fn page(id: MovieId, library: Option<Entity<LibraryView>>, _: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| MoviePage::new(id, library, cx));
    Page::new(&view, cx)
}

pub(super) struct MoviePage {
    pub(super) id: MovieId,
    library: Option<Entity<LibraryView>>,
    pub(super) details: Details,
    /// Its videos that may be damaged.
    pub(super) problems: HashMap<MediaFileId, FileProblem>,
    /// The titles that the details belong to; new ones mean that something changed.
    known: Option<Arc<[Title]>>,
    /// Which of several versions is shown.
    pub(super) version: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pub(super) plot_scroll: ScrollHandle,
    loading: Task<()>,
    _data: Subscription,
}

pub(super) enum Details {
    Loading,
    Failed(SharedString),
    Ready(Box<Movie>),
}

/// The movie, its library, and its line there.
pub(super) struct Shown {
    pub library: LibraryId,
    pub title: Title,
}

impl MoviePage {
    fn new(id: MovieId, library: Option<Entity<LibraryView>>, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            id,
            library,
            details: Details::Loading,
            problems: HashMap::new(),
            known: None,
            version: 0,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            plot_scroll: ScrollHandle::new(),
            loading: Task::ready(()),
            _data: cx.observe_global::<LibraryData>(Self::data_changed),
        };
        page.data_changed(cx);
        page
    }

    fn data_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let data = LibraryData::global(cx);
        let found = data.find(ItemRef::Movie(self.id)).and_then(|(library, _)| data.shelf(library));
        let titles = found.map(|shelf| Arc::clone(&shelf.titles));
        let is_same = match (&titles, &self.known) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            // Gone, or on the way: the title may arrive later.
            (None, _) => matches!(self.details, Details::Failed(_)),
            _ => false,
        };
        if is_same {
            return;
        }
        self.known = titles;
        let (movie, problems) = (backend::movie(self.id, cx), backend::video_problems(self.item(), cx));
        self.loading = cx.spawn(async move |page, cx| {
            let details = match movie.await {
                Ok(Some(movie)) => Details::Ready(Box::new(movie)),
                Ok(None) => Details::Failed(t("error.gone").into()),
                Err(error) => Details::Failed(error_text(&error).into()),
            };
            let problems = problems.await;
            let _ = page.update(cx, |page, cx| {
                page.details = details;
                page.problems = problems;
                cx.notify();
            });
        });
    }

    pub(super) fn item(&self) -> ItemRef {
        ItemRef::Movie(self.id)
    }

    fn shown(&self, cx: &App) -> Option<Shown> {
        let (library, title) = LibraryData::global(cx).find(self.item())?;
        Some(Shown { library, title: title.clone() })
    }

    pub(super) fn movie(&self) -> Option<&Movie> {
        match &self.details {
            Details::Ready(movie) => Some(movie),
            _ => None,
        }
    }

    /// The videos of the version that is shown.
    pub(super) fn videos(&self) -> Vec<&MediaFile> {
        let mut versions = self.movie().map_or_default(|movie| versions(&movie.files));
        let version = self.version.min(versions.len().saturating_sub(1));
        if versions.is_empty() { Vec::new() } else { versions.swap_remove(version) }
    }

    fn play(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.videos().first() {
            Some(file) => open_file(file, true, window, cx),
            None => toast_problem(t("movie.no_video"), window, cx),
        }
    }

    fn step(&self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let neighbour = self.library.as_ref().and_then(|library| library.read(cx).neighbour(self.item(), steps));
        if let Some(ItemRef::Movie(id)) = neighbour {
            go(Route::Movie(id), window, cx);
        }
    }

    pub(super) fn focus_page(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    pub(super) fn match_route(&self, library: LibraryId) -> Route {
        Route::Match(library, Some([self.item()].into()))
    }

    fn crumb(&self, shown: Option<&Shown>, cx: &App) -> impl IntoElement + use<> {
        let library = shown.and_then(|shown| LibraryData::global(cx).library(shown.library));
        let label = library.map_or(t("common.back").to_owned(), |library| library.name.clone());
        let has_neighbours =
            self.library.as_ref().is_some_and(|library| library.read(cx).neighbour(self.item(), 1).is_some());
        let arrows = [
            ("previous", "chevron-left", "movie.previous", MoveLeft.boxed_clone()),
            ("next", "chevron-right", "movie.next", MoveRight.boxed_clone()),
        ];
        let arrows = arrows.into_iter().map(|(id, icon, label, action)| {
            PushButton::icon(id, icon, t(label))
                .disabled(!has_neighbours)
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
                .into_any_element()
        });
        crumb_with(label, arrows.collect())
    }
}

pub(super) fn go(route: Route, window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Go(route)), cx);
}

impl Focusable for MoviePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MoviePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown(cx);
        let is_wide = window.viewport_size().width >= px(WIDE);
        let content = match (&self.details, &shown) {
            (Details::Failed(text), _) => {
                let back = PushButton::new("leave", t("common.back"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
                let buttons = vec![back.into_any_element()];
                div().flex_1().child(empty(t("movie.not_there"), text, false, buttons, cx)).into_any_element()
            }
            (_, Some(shown)) => div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("movie")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .px(px(PADDING[usize::from(!is_wide)]))
                        .pb(px(32.))
                        .child(self.case(shown, is_wide, window, cx))
                        .children(self.below(is_wide, cx)),
                )
                .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
                .into_any_element(),
            // The titles are still on their way.
            _ => div().flex_1().into_any_element(),
        };
        let bar = shown.as_ref().filter(|_| self.movie().is_some()).and_then(|shown| self.gap_bar(shown, cx));
        div()
            .debug_selector(|| "movie-page".into())
            .focus_area("movie-page", t("movie.title"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme(cx).colors.text)
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.step(-1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.step(1, window, cx)))
            .on_action(cx.listener(|page, _: &EditTitle, window, cx| go(Route::Edit(page.item()), window, cx)))
            .on_action(cx.listener(|page, _: &ShowArtwork, window, cx| {
                go(Route::Artwork(page.item(), ArtworkKind::Poster), window, cx);
            }))
            .on_action(cx.listener(|page, _: &MatchAgain, window, cx| {
                if let Some(shown) = page.shown(cx) {
                    go(page.match_route(shown.library), window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &Play, window, cx| page.play(window, cx)))
            .on_action(cx.listener(|page, _: &Primary, window, cx| {
                // On a button, Enter belongs to the button.
                match page.shown(cx).filter(|_| page.focus.is_focused(window)) {
                    Some(shown) => page.fix_gap(&shown, window, cx),
                    None => cx.propagate(),
                }
            }))
            .child(self.crumb(shown.as_ref(), cx))
            .child(content)
            .children(bar)
    }
}
