use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::VirtualListScrollHandle;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, Styled as _, Subscription, Task, Window, div, px,
};
use mm_app::ShowDetail;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, ShowId};
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::{Episode, Season};
use time::{Date, OffsetDateTime};

use super::acts::{Act, Target, more};
use super::seasons::Seasons;
use super::shelf::Lines;
use crate::app::actions::{
    Back, EditTitle, ExtendDown, ExtendLeft, ExtendRight, ExtendUp, Go, MatchAgain, MoveDown, MoveLeft, MoveRight,
    MoveUp, Play, Primary, SelectAll, ShowArtwork, ToggleSelected,
};
use crate::app::backend::{self, error_text};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::ui::library::LibraryView;
use crate::ui::library::selection::Selection;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::media::open_file;
use crate::ui::widgets::{crumb_with, empty, toast};

/// `library` knows the neighbours of the show: the order and filter that the user came from.
pub fn page(id: ShowId, library: Option<Entity<LibraryView>>, _: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| ShowPage::new(id, library, cx));
    Page::new(&view, cx)
}

/// What the panel at the side tells about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Show,
    Season(Option<u32>),
    Episode(EpisodeId),
}

pub struct ShowPage {
    pub(super) id: ShowId,
    library: Option<Entity<LibraryView>>,
    details: Details,
    pub(super) seasons: Seasons,
    /// Episodes in the same file as the one before them.
    joined: HashSet<EpisodeId>,
    pub(super) today: Date,
    pub(super) lines: Option<Rc<Lines>>,
    /// The titles that the details belong to; new ones mean that something changed.
    known: Option<Arc<[Title]>>,
    pub(super) subject: Subject,
    /// The details of the subject, or of the one before it until they arrive.
    episode: Option<Box<Episode>>,
    pub(super) selection: Selection,
    /// The block that the arrow keys start from.
    pub(super) cursor: usize,
    pub(super) focus: FocusHandle,
    pub(super) blocks_focus: FocusHandle,
    pub(super) scroll: VirtualListScrollHandle,
    pub(super) side_scroll: ScrollHandle,
    loading: Task<()>,
    loading_episode: Task<()>,
    _data: Subscription,
}

enum Details {
    Loading,
    Failed(SharedString),
    Ready(Box<ShowDetail>),
}

/// The library of the show, and its line there.
pub struct Shown {
    pub library: LibraryId,
    pub title: Title,
}

impl ShowPage {
    fn new(id: ShowId, library: Option<Entity<LibraryView>>, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            id,
            library,
            details: Details::Loading,
            seasons: Seasons::default(),
            joined: HashSet::new(),
            today: OffsetDateTime::now_utc().date(),
            lines: None,
            known: None,
            subject: Subject::Show,
            episode: None,
            selection: Selection::default(),
            cursor: 0,
            focus: cx.focus_handle(),
            blocks_focus: cx.focus_handle(),
            scroll: VirtualListScrollHandle::new(),
            side_scroll: ScrollHandle::new(),
            loading: Task::ready(()),
            loading_episode: Task::ready(()),
            _data: cx.observe_global::<LibraryData>(Self::data_changed),
        };
        page.data_changed(cx);
        page
    }

    fn data_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let data = LibraryData::global(cx);
        let found = data.find(self.item()).and_then(|(library, _)| data.shelf(library));
        let titles = found.map(|shelf| Arc::clone(&shelf.titles));
        let is_same = match (&titles, &self.known) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            // Gone, or on the way: the title may arrive later.
            (None, _) => matches!(self.details, Details::Failed(_)),
            _ => false,
        };
        if !is_same {
            self.known = titles;
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (show, episodes) = (backend::show(self.id, cx), backend::episodes(self.id, cx));
        self.loading = cx.spawn(async move |page, cx| {
            let loaded = async { Ok((show.await?, episodes.await?)) }.await;
            let rows = match loaded {
                Ok((Some(show), rows)) => {
                    let _ = page.update(cx, |page, cx| {
                        page.details = Details::Ready(Box::new(show));
                        page.show_episodes(rows.clone(), cx);
                    });
                    rows
                }
                Ok((None, _)) => return Self::fail(&page, t("error.gone").to_owned(), cx),
                Err(error) => return Self::fail(&page, error_text(&error), cx),
            };
            // Takes longer in a show without images, so the shelf does not wait for it.
            let Ok(joined) = page.update(cx, |_, cx| backend::joined_episodes(&rows, cx)) else { return };
            match joined.await {
                Ok(joined) => {
                    let _ = page.update(cx, |page, cx| {
                        let joined: HashSet<EpisodeId> = joined.into_iter().collect();
                        if page.joined != joined {
                            page.joined = joined;
                            page.show_episodes(rows, cx);
                        }
                    });
                }
                Err(error) => tracing::warn!(%error, "files with several episodes not found"),
            }
        });
    }

    fn fail(page: &gpui_kit::WeakEntity<Self>, text: String, cx: &mut gpui_kit::AsyncApp) {
        let _ = page.update(cx, |page, cx| {
            page.details = Details::Failed(text.into());
            cx.notify();
        });
    }

    fn show_episodes(&mut self, rows: Vec<EpisodeRow>, cx: &mut Context<Self>) {
        self.seasons = Seasons::new(rows, &self.joined, self.today);
        self.lines = None;
        let blocks = 0..self.seasons.blocks.len();
        let mut selection = std::mem::take(&mut self.selection);
        selection.keep(blocks.clone().filter_map(|block| self.item_at(block)));
        self.selection = selection;
        self.cursor = self.cursor.min(blocks.end.saturating_sub(1));
        match self.subject {
            Subject::Episode(id) => match self.seasons.block_of(id) {
                Some(block) => {
                    self.cursor = block;
                    self.load_episode(id, cx);
                }
                None => self.subject = Subject::Show,
            },
            Subject::Season(number) if self.seasons.season(number).is_none() => self.subject = Subject::Show,
            _ => {}
        }
        cx.notify();
    }

    fn load_episode(&mut self, id: EpisodeId, cx: &mut Context<Self>) {
        let episode = backend::episode(id, cx);
        self.loading_episode = cx.spawn(async move |page, cx| {
            let episode = episode.await.inspect_err(|error| tracing::warn!(%error, "episode not loaded"));
            let _ = page.update(cx, |page, cx| {
                page.episode = episode.ok().flatten().map(Box::new);
                cx.notify();
            });
        });
    }

    pub(super) fn tell_about(&mut self, subject: Subject, cx: &mut Context<Self>) {
        if self.subject == subject {
            return;
        }
        self.subject = subject;
        self.side_scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        if let Subject::Episode(id) = subject {
            self.load_episode(id, cx);
        }
        cx.notify();
    }

    pub(super) fn item(&self) -> ItemRef {
        ItemRef::Show(self.id)
    }

    pub(super) fn shown(&self, cx: &App) -> Option<Shown> {
        let (library, title) = LibraryData::global(cx).find(self.item())?;
        Some(Shown { library, title: title.clone() })
    }

    pub(super) fn detail(&self) -> Option<&ShowDetail> {
        if let Details::Ready(detail) = &self.details { Some(detail) } else { None }
    }

    pub(super) fn season_detail(&self, number: Option<u32>) -> Option<&Season> {
        self.detail()?.seasons.iter().find(|season| Some(season.number) == number)
    }

    /// `None` until it is loaded.
    pub(super) fn episode(&self, id: EpisodeId) -> Option<&Episode> {
        self.episode.as_deref().filter(|episode| episode.id == id)
    }

    /// The item that the panel tells about. A season that only its episodes know has none.
    fn subject_item(&self) -> Option<ItemRef> {
        match self.subject {
            Subject::Show => Some(self.item()),
            Subject::Season(number) => self.season_detail(number).map(|season| ItemRef::Season(season.id)),
            Subject::Episode(id) => Some(ItemRef::Episode(id)),
        }
    }

    pub(super) fn target(&self, library: LibraryId, items: Vec<ItemRef>, name: impl Into<String>) -> Target {
        Target { library, items, name: name.into(), focus: self.focus.clone() }
    }

    /// The episode of the panel, else the next one to watch.
    pub(super) fn play(&self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = match self.subject {
            Subject::Episode(id) => Some(id),
            _ => self.seasons.next_to_watch().map(|row| row.id),
        };
        let Some(id) = chosen else { return toast(t("movie.no_video"), window, cx) };
        let episode = backend::episode(id, cx);
        cx.spawn_in(window, async move |page, cx| {
            let episode = episode.await.ok().flatten();
            let _ = page.update_in(cx, |_, window, cx| {
                let files = episode.map_or_default(|episode| episode.files);
                match files.iter().find(|file| file.role == mm_domain::files::FileRole::Video) {
                    Some(file) => open_file(file, true, window, cx),
                    None => toast(t("movie.no_video"), window, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn step_show(&self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let neighbour = self.library.as_ref().and_then(|library| library.read(cx).neighbour(self.item(), steps));
        if let Some(ItemRef::Show(id)) = neighbour {
            go(Route::Show(id), window, cx);
        }
    }

    fn artwork(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.subject_item() else { return };
        let kind = if matches!(item, ItemRef::Episode(_)) { ArtworkKind::Thumb } else { ArtworkKind::Poster };
        go(Route::Artwork(item, kind), window, cx);
    }

    fn crumb(&self, shown: Option<&Shown>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = shown.and_then(|shown| LibraryData::global(cx).library(shown.library));
        let label = library.map_or(t("common.back").to_owned(), |library| library.name.clone());
        let has_neighbours =
            self.library.as_ref().is_some_and(|library| library.read(cx).neighbour(self.item(), 1).is_some());
        let mut tools: Vec<AnyElement> = Vec::new();
        if let Some(shown) = shown {
            let item = self.item();
            let button = |id: &'static str, act: Act, text: &'static str, route: Route| {
                PushButton::new(id, t(text))
                    .quiet()
                    .with_icon(act.icon())
                    .on_click(move |_, window, cx| go(route.clone(), window, cx))
                    .into_any_element()
            };
            tools.push(button("edit-show", Act::Edit, "bulk.edit", Route::Edit(item)));
            let artwork = Route::Artwork(item, ArtworkKind::Poster);
            tools.push(button("artwork-show", Act::Artwork, "field.artwork", artwork));
            let rename = Route::Rename(shown.library, Some([item].into()));
            tools.push(button("rename-show", Act::Rename, "bulk.rename", rename));
            let is_locked = self.detail().is_some_and(|detail| detail.show.locked.all);
            let acts = vec![
                Act::Match,
                Act::watch(!shown.title.is_watched()),
                Act::lock(!is_locked),
                Act::Nfo,
                Act::Artwork,
                Act::Remove,
                Act::Trash,
            ];
            let target = self.target(shown.library, vec![item], shown.title.name());
            tools.push(more("more-show", acts, target, cx).into_any_element());
        }
        for (id, icon, label, steps) in
            [("previous", "chevron-left", "tv.previous", -1), ("next", "chevron-right", "tv.next", 1)]
        {
            let step = PushButton::icon(id, icon, t(label))
                .disabled(!has_neighbours)
                .on_click(cx.listener(move |page, _, window, cx| page.step_show(steps, window, cx)));
            tools.push(step.into_any_element());
        }
        crumb_with(label, tools)
    }
}

pub fn go(route: Route, window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Go(route)), cx);
}

impl Focusable for ShowPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShowPage {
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
            (Details::Ready(_), Some(shown)) => div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(self.shelf(is_wide, window, cx))
                .child(self.side(shown, is_wide, window, cx))
                .into_any_element(),
            // Still on the way.
            _ => div().flex_1().into_any_element(),
        };
        let bar = shown.as_ref().filter(|_| self.detail().is_some()).and_then(|shown| self.bar(shown, window, cx));
        div()
            .debug_selector(|| "show-page".into())
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme(cx).colors.text)
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.move_by(-1, 0, false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.move_by(1, 0, false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.move_by(0, -1, false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.move_by(0, 1, false, window, cx)))
            .on_action(cx.listener(|page, _: &ExtendLeft, window, cx| page.move_by(-1, 0, true, window, cx)))
            .on_action(cx.listener(|page, _: &ExtendRight, window, cx| page.move_by(1, 0, true, window, cx)))
            .on_action(cx.listener(|page, _: &ExtendUp, window, cx| page.move_by(0, -1, true, window, cx)))
            .on_action(cx.listener(|page, _: &ExtendDown, window, cx| page.move_by(0, 1, true, window, cx)))
            .on_action(cx.listener(|page, _: &ToggleSelected, window, cx| page.toggle_cursor(window, cx)))
            .on_action(cx.listener(|page, _: &SelectAll, _, cx| page.select_all(cx)))
            .on_action(cx.listener(|page, _: &Back, window, cx| page.back(window, cx)))
            .on_action(cx.listener(|page, _: &Primary, window, cx| page.primary(window, cx)))
            .on_action(cx.listener(|page, _: &EditTitle, window, cx| {
                if let Some(item) = page.subject_item() {
                    go(Route::Edit(item), window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &ShowArtwork, window, cx| page.artwork(window, cx)))
            .on_action(cx.listener(|page, _: &MatchAgain, window, cx| {
                if let Some(shown) = page.shown(cx) {
                    go(Route::Match(shown.library, Some([page.item()].into())), window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &Play, window, cx| page.play(window, cx)))
            .child(self.crumb(shown.as_ref(), cx))
            .child(content)
            .children(bar)
    }
}
