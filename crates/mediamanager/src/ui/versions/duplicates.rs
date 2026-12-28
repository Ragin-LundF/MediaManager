//! Movies that are there more than once, their copies next to each other. The user decides; nothing is picked.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window, div, px, relative,
    size,
};
use mm_domain::files::MediaFile;
use mm_domain::ids::ItemRef;
use mm_domain::movies::Movie;
use mm_domain::streams::VideoStream;

use super::{Quality, merge, videos};
use crate::app::actions::Go;
use crate::app::backend::{self, error_text};
use crate::app::commands::{self, Command};
use crate::app::i18n::{self, number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::ui::RAIL_WIDTH;
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::media::{Fact, facts, file_path, open_file, versions};
use crate::ui::widgets::shelf::poster_or_sleeve;
use crate::ui::widgets::{counter, crumb, empty};

const PADDING: f32 = 20.;
const COVER: f32 = 88.;
const GAP: f32 = 16.;
const LEAST_WIDTH: f32 = 300.;
const HEADING: f32 = 44.;
const CARD: f32 = 268.;

pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(DuplicatesPage::new);
    Page::new(&view, cx)
}

struct DuplicatesPage {
    /// Every title with its copies; `None` until they are compared.
    groups: Option<Result<Rc<Vec<Vec<Movie>>>, SharedString>>,
    /// The titles of all libraries that `groups` belong to.
    known: Vec<Arc<[Title]>>,
    scroll: VirtualListScrollHandle,
    focus: FocusHandle,
    loading: Task<()>,
    _data: Subscription,
}

impl DuplicatesPage {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            groups: None,
            known: Vec::new(),
            scroll: VirtualListScrollHandle::new(),
            focus: cx.focus_handle(),
            loading: Task::ready(()),
            _data: cx.observe_global::<LibraryData>(|page, cx| {
                // Jobs report here as well.
                if shelves(cx).iter().map(Arc::as_ptr).ne(page.known.iter().map(Arc::as_ptr)) {
                    page.load(cx);
                }
                cx.notify();
            }),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.known = shelves(cx);
        let groups = backend::duplicates(cx);
        self.loading = cx.spawn(async move |page, cx| {
            let groups = groups.await;
            let _ = page.update(cx, |page, cx| {
                page.groups = Some(groups.map(Rc::new).map_err(|error| error_text(&error).into()));
                cx.notify();
            });
        });
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a handful of columns and rows"
    )]
    fn list(&self, groups: Rc<Vec<Vec<Movie>>>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * PADDING - COVER - GAP;
        let columns = (((room + GAP) / (LEAST_WIDTH + GAP)) as usize).max(1);
        let width = (room - GAP * (columns - 1) as f32) / columns as f32;
        let height = |copies: &Vec<Movie>| {
            let rows = copies.len().div_ceil(columns) as f32;
            size(px(room), px(HEADING + rows * (CARD + GAP) + GAP))
        };
        let sizes = Rc::new(groups.iter().map(height).collect());
        let list = v_virtual_list(cx.entity(), "duplicates", sizes, move |_, range, window, cx| {
            range.map(|index| group(&groups[index], room, width, window, cx)).collect::<Vec<AnyElement>>()
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list.track_scroll(&self.scroll))
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
            .into_any_element()
    }
}

fn shelves(cx: &App) -> Vec<Arc<[Title]>> {
    let data = LibraryData::global(cx);
    let libraries = data.libraries().iter();
    libraries.filter_map(|library| Some(Arc::clone(&data.shelf(library.id)?.titles))).collect()
}

/// One title: its poster and all copies.
fn group(copies: &[Movie], room: f32, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let theme = theme(cx);
    let Some(first) = copies.first() else { return div().into_any_element() };
    let item = ItemRef::Movie(first.id);
    let shown = LibraryData::global(cx).find(item).map(|(library, title)| (library, title.clone()));
    let cover = shown.map(|(library, title)| {
        let color = LibraryData::global(cx).library(library).map(|library| library.color.clone());
        let color = theme.library_color(color.as_deref().unwrap_or_default());
        poster_or_sleeve(&title, color, px(COVER), window, cx)
    });
    let name = match first.metadata.year {
        Some(year) => format!("{} ({year})", first.metadata.title),
        None => first.metadata.title.clone(),
    };
    // Only copies in the same folder of a library can become one movie.
    let same = copies.iter().find_map(|movie| {
        let same: Vec<Movie> = copies.iter().filter(|other| other.root_id == movie.root_id).cloned().collect();
        (same.len() > 1).then_some(same)
    });
    let merge = same.map(|movies| {
        let library = movies[0].library_id;
        PushButton::new(("merge", id_of(first)), t("duplicates.merge"))
            .hint(commands::no_changes(library, cx))
            .on_click(move |_, window, cx| merge::open(library, movies.clone(), window, cx))
    });
    let heading = div()
        .flex()
        .items_center()
        .h(px(HEADING))
        .gap(px(12.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h3 * theme.title_scale)
                .child(theme.title_case(&name)),
        )
        .child(
            div()
                .flex_1()
                .text_color(theme.colors.text_muted)
                .child(tr("duplicates.copies", &[("n", &number(copies.len()))])),
        )
        .children(merge);
    let cards: Vec<_> = copies.iter().map(|movie| card(movie, width, cx)).collect();
    div()
        .flex()
        .items_start()
        .gap(px(GAP))
        .px(px(PADDING))
        .child(div().flex_none().w(px(COVER)).pt(px(8.)).children(cover))
        .child(
            div().flex_none().w(px(room)).child(heading).child(div().flex().flex_wrap().gap(px(GAP)).children(cards)),
        )
        .into_any_element()
}

fn card(movie: &Movie, width: f32, cx: &App) -> Div {
    let theme = theme(cx);
    let videos = videos(&movie.files);
    let versions = versions(&videos);
    // The best one speaks for the movie; the others show on its page.
    let best = versions.iter().max_by_key(|parts| {
        let video = parts[0].info.as_ref().and_then(|info| info.video.as_ref());
        video.map(VideoStream::resolution)
    });
    let quality = Quality::of(best.map_or(&[], Vec::as_slice));
    let library = LibraryData::global(cx).library(movie.library_id);
    let color = library.map(|library| theme.library_color(&library.color));
    let name = library.map_or_default(|library| library.name.clone());
    let count = (versions.len() > 1).then(|| tr("versions.count", &[("n", &versions.len())]));
    let main: Option<MediaFile> = best.and_then(|parts| parts.first()).map(|file| (*file).clone());
    let path = main.as_ref().and_then(|file| file_path(file, cx)).map_or_default(|path| path.display().to_string());
    let or_none = |text: Option<String>| text.unwrap_or_else(|| "–".to_owned());
    let rows = vec![
        Fact::new(t("library.resolution"), or_none(quality.resolution.map(str::to_owned))),
        Fact::new("HDR", or_none(quality.hdr)),
        Fact::new(t("facet.codec"), or_none(quality.codec)),
        Fact::new(t("versions.languages"), or_none(quality.languages)),
        Fact::new(t("library.bytes"), i18n::size(videos.iter().map(|file| file.size).sum())),
    ];
    let trash = Command::Trash(movie.library_id, vec![ItemRef::Movie(movie.id)]);
    let obstacle = commands::obstacle(&trash, movie.library_id, cx);
    let (id, route) = (id_of(movie), Route::Movie(movie.id));
    div()
        .debug_selector(|| format!("copy-{id}"))
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .h(px(CARD))
        .p(px(12.))
        .gap(px(8.))
        .overflow_hidden()
        .rounded(theme.radius_panel)
        .border_1()
        .border_color(theme.colors.line)
        .bg(theme.colors.surface)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .children(color.map(|color| div().flex_none().w(px(6.)).h(px(16.)).bg(color)))
                .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
                .children(count.map(|text| div().flex_none().text_color(theme.colors.text_muted).child(text))),
        )
        .child(facts("copy", 84., rows, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .text_size(theme.text.small)
                .line_height(relative(1.4))
                .line_clamp(3)
                .text_color(theme.colors.text_muted)
                // It may break after a slash.
                .child(path.replace('/', "/\u{200b}")),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .child(
                    PushButton::new(("open", id), t("duplicates.open"))
                        .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx)),
                )
                .children(main.map(|file| {
                    PushButton::icon(("folder", id), "folder-open", t("movie.reveal"))
                        .on_click(move |_, window, cx| open_file(&file, false, window, cx))
                }))
                .child(div().flex_1())
                .child(
                    PushButton::icon(("trash", id), "trash", t("movie.trash"))
                        .hint(obstacle)
                        .on_click(move |_, window, cx| commands::run(trash.clone(), window, cx)),
                ),
        )
}

fn id_of(movie: &Movie) -> u64 {
    movie.id.0.unsigned_abs()
}

impl Focusable for DuplicatesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DuplicatesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (content, count) = match &self.groups {
            None => (div().flex_1().into_any_element(), 0),
            Some(Err(text)) => (empty(t("duplicates.not_loaded"), text, false, vec![], cx).into_any_element(), 0),
            Some(Ok(groups)) if groups.is_empty() => {
                (empty(t("duplicates.none"), t("duplicates.none_text"), false, vec![], cx).into_any_element(), 0)
            }
            Some(Ok(groups)) => (self.list(Rc::clone(groups), window, cx), groups.len()),
        };
        let text = match count {
            0 => None,
            1 => Some(t("duplicates.count_one").to_owned()),
            count => Some(tr("duplicates.count", &[("n", &number(count))])),
        };
        div()
            .debug_selector(|| "duplicates-page".into())
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(crumb(t("common.back")))
            .child(content)
            .children(text.map(|text| counter(&text, Vec::new(), cx)))
    }
}
