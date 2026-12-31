//! What is there more than once: movies, versions and episodes, the copies next to each other. The user decides; nothing
//! is picked.

use std::cmp::Reverse;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window, div, px, relative,
    size,
};
use mm_app::Duplicates;
use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::movies::Movie;
use mm_domain::rows::VideosRow;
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
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::media::{Fact, facts, file_path, open_file, trash_version, version_names, versions};
use crate::ui::widgets::shelf::poster_or_sleeve;
use crate::ui::widgets::{crumb, empty};

const PADDING: f32 = 20.;
const COVER: f32 = 88.;
const GAP: f32 = 16.;
const LEAST_WIDTH: f32 = 300.;
const HEADING: f32 = 44.;
const SECTION: f32 = 56.;
const CARD: f32 = 268.;

pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(DuplicatesPage::new);
    Page::new(&view, cx)
}

enum Row {
    Section {
        name: &'static str,
        count: usize,
        spare: u64,
    },
    /// A title with all its copies.
    Movies(Vec<Movie>),
    /// A title and how many versions it has.
    Versions(VideosRow, usize),
}

/// The sections that have something, each with the titles first whose smaller copies take the most space.
fn rows(found: Duplicates) -> Vec<Row> {
    let bytes = |files: &[MediaFile]| versions(files).iter().flatten().map(|file| file.size).sum::<u64>();
    let of_movies = |copies: &Vec<Movie>| spare(copies.iter().map(|movie| bytes(&videos(&movie.files))));
    let of_versions = |row: VideosRow| {
        let versions = versions(&row.videos);
        let spare = spare(versions.iter().map(|parts| parts.iter().map(|part| part.size).sum()));
        let count = versions.len();
        (spare, Row::Versions(row, count))
    };
    let versions = |rows: Vec<VideosRow>| rows.into_iter().map(of_versions).collect::<Vec<_>>();
    let movies = found.movies.into_iter().map(|copies| (of_movies(&copies), Row::Movies(copies))).collect();
    let sections = [
        (t("duplicates.movies"), movies),
        (t("duplicates.versions"), versions(found.versions)),
        (t("duplicates.episodes"), versions(found.episodes)),
    ];
    let mut rows = Vec::new();
    for (name, mut titles) in sections.into_iter().filter(|(_, titles)| !titles.is_empty()) {
        titles.sort_by_key(|(spare, _)| Reverse(*spare));
        let spare = titles.iter().map(|(spare, _)| spare).sum();
        rows.push(Row::Section { name, count: titles.len(), spare });
        rows.extend(titles.into_iter().map(|(_, row)| row));
    }
    rows
}

/// What all copies but the largest take.
fn spare(sizes: impl Iterator<Item = u64>) -> u64 {
    let (sum, most) = sizes.fold((0, 0), |(sum, most), size| (sum + size, size.max(most)));
    sum - most
}

struct DuplicatesPage {
    /// `None` until they are compared.
    groups: Option<Result<Rc<Vec<Row>>, SharedString>>,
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
                if LibraryData::global(cx).all_titles().iter().map(Arc::as_ptr).ne(page.known.iter().map(Arc::as_ptr)) {
                    page.load(cx);
                }
                cx.notify();
            }),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.known = LibraryData::global(cx).all_titles();
        let groups = backend::duplicates(cx);
        self.loading = cx.spawn(async move |page, cx| {
            let groups = groups.await;
            let _ = page.update(cx, |page, cx| {
                page.groups = Some(groups.map(|found| Rc::new(rows(found))).map_err(|error| error_text(&error).into()));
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
    fn list(&self, groups: Rc<Vec<Row>>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * PADDING - COVER - GAP;
        let columns = (((room + GAP) / (LEAST_WIDTH + GAP)) as usize).max(1);
        let width = (room - GAP * (columns - 1) as f32) / columns as f32;
        let height = |row: &Row| {
            let cards = match row {
                Row::Section { .. } => return size(px(room), px(SECTION)),
                Row::Movies(copies) => copies.len(),
                Row::Versions(_, count) => *count,
            };
            let rows = cards.div_ceil(columns) as f32;
            size(px(room), px(HEADING + rows * (CARD + GAP) + GAP))
        };
        let sizes = Rc::new(groups.iter().map(height).collect());
        let list = v_virtual_list(cx.entity(), "duplicates", sizes, move |_, range, window, cx| {
            let draw = |index: usize| match &groups[index] {
                Row::Section { name, count, spare } => section(name, *count, *spare, cx),
                Row::Movies(copies) => movies(copies, room, width, window, cx),
                Row::Versions(row, _) => versions_of(row, room, width, window, cx),
            };
            range.map(draw).collect::<Vec<AnyElement>>()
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

fn section(name: &str, count: usize, spare: u64, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let note = tr("duplicates.spare", &[("n", &number(count)), ("size", &i18n::size(spare))]);
    div()
        .debug_selector(|| format!("section-{name}"))
        .flex()
        .items_end()
        .h(px(SECTION))
        .px(px(PADDING))
        .pb(px(8.))
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h2 * theme.title_scale)
                .line_height(relative(1.1))
                .child(theme.title_case(name)),
        )
        .child(div().text_color(theme.colors.text_muted).child(note))
        .into_any_element()
}

/// Copies of one movie.
fn movies(copies: &[Movie], room: f32, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(first) = copies.first() else { return div().into_any_element() };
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
    let count = tr("duplicates.copies", &[("n", &number(copies.len()))]);
    let cards = copies.iter().map(|movie| movie_card(movie, width, cx)).collect();
    group(ItemRef::Movie(first.id), &name, count, merge, cards, room, window, cx)
}

/// The versions of one movie or episode.
fn versions_of(row: &VideosRow, room: f32, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let versions = versions(&row.videos);
    let route = match row.page {
        ItemRef::Movie(id) => Some(Route::Movie(id)),
        ItemRef::Show(id) => Some(Route::Show(id)),
        _ => None,
    };
    let id = row.videos.first().map_or_default(|video| video.id.0.unsigned_abs());
    let open = route.map(|route| {
        PushButton::new(("open-versions", id), t("duplicates.open"))
            .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx))
    });
    let count = tr("versions.count", &[("n", &versions.len())]);
    let names = version_names(&versions);
    let cards = versions.iter().zip(names).map(|(parts, name)| version_card(row, parts, name, width, cx)).collect();
    group(row.page, &row.name, count, open, cards, room, window, cx)
}

/// One title: its poster, name and all copies.
#[expect(clippy::too_many_arguments, reason = "the parts of one picture")]
fn group(
    shown: ItemRef,
    name: &str,
    count: String,
    button: Option<PushButton>,
    cards: Vec<Div>,
    room: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = theme(cx);
    let shown = LibraryData::global(cx).find(shown).map(|(library, title)| (library, title.clone()));
    let cover = shown.map(|(library, title)| {
        let color = LibraryData::global(cx).library(library).map(|library| library.color.clone());
        let color = theme.library_color(color.as_deref().unwrap_or_default());
        poster_or_sleeve(&title, color, px(COVER), window, cx)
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
                .child(theme.title_case(name)),
        )
        .child(div().flex_1().text_color(theme.colors.text_muted).child(count))
        .children(button);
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

fn movie_card(movie: &Movie, width: f32, cx: &App) -> Div {
    let videos = videos(&movie.files);
    let versions = versions(&videos);
    // The best one speaks for the movie; the others show on its page.
    let best = versions.iter().max_by_key(|parts| {
        let video = parts[0].info.as_ref().and_then(|info| info.video.as_ref());
        video.map(VideoStream::resolution)
    });
    let best = best.map_or(&[][..], Vec::as_slice);
    let quality = Quality { size: videos.iter().map(|file| file.size).sum(), ..Quality::of(best) };
    let name = LibraryData::global(cx).library(movie.library_id).map_or_default(|library| library.name.clone());
    let count = (versions.len() > 1).then(|| tr("versions.count", &[("n", &versions.len())]));
    let trash = Command::Trash(movie.library_id, vec![ItemRef::Movie(movie.id)]);
    let obstacle = commands::obstacle(&trash, movie.library_id, cx);
    let (id, route) = (id_of(movie), Route::Movie(movie.id));
    let open = PushButton::new(("open", id), t("duplicates.open"))
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx));
    let trash = PushButton::icon(("trash", id), "trash", t("movie.trash"))
        .hint(obstacle)
        .on_click(move |_, window, cx| commands::run(trash.clone(), window, cx));
    let buttons = Buttons { left: Some(open), right: trash };
    card(movie.library_id, name, count, quality, best.first().copied(), buttons, width, cx)
        .debug_selector(|| format!("copy-{id}"))
}

fn version_card(row: &VideosRow, parts: &[&MediaFile], name: String, width: f32, cx: &App) -> Div {
    let Some(video) = parts.first() else { return div() };
    let count = (parts.len() > 1).then(|| tr("versions.parts", &[("n", &parts.len())]));
    let id = video.id.0.unsigned_abs();
    let file = video.path.file_name().unwrap_or(video.path.as_os_str()).to_string_lossy();
    let trash = PushButton::new(("trash-version", id), t("movie.trash"))
        .with_icon("trash")
        .spoken(tr("versions.trash_named", &[("name", &file)]));
    let trash = trash_version(trash, row.library_id, row.item, video, cx);
    let buttons = Buttons { left: None, right: trash };
    card(row.library_id, name, count, Quality::of(parts), Some(video), buttons, width, cx)
        .debug_selector(|| format!("version-{id}"))
}

struct Buttons {
    left: Option<PushButton>,
    right: PushButton,
}

/// One copy: what tells it from the others, and where it is.
#[expect(clippy::too_many_arguments, reason = "the parts of one picture")]
fn card(
    library: LibraryId,
    name: String,
    count: Option<String>,
    quality: Quality,
    main: Option<&MediaFile>,
    buttons: Buttons,
    width: f32,
    cx: &App,
) -> Div {
    let theme = theme(cx);
    let color = LibraryData::global(cx).library(library).map(|library| theme.library_color(&library.color));
    let path = main.and_then(|file| file_path(file, cx)).map_or_default(|path| path.display().to_string());
    let or_none = |text: Option<String>| text.unwrap_or_else(|| "–".to_owned());
    let rows = vec![
        Fact::new(t("library.resolution"), or_none(quality.resolution.map(str::to_owned))),
        Fact::new("HDR", or_none(quality.hdr)),
        Fact::new(t("facet.codec"), or_none(quality.codec)),
        Fact::new(t("versions.languages"), or_none(quality.languages)),
        Fact::new(t("library.bytes"), i18n::size(quality.size)),
    ];
    let folder = main.cloned().map(|file| {
        PushButton::icon(("folder", file.id.0.unsigned_abs()), "folder-open", t("movie.reveal"))
            .on_click(move |_, window, cx| open_file(&file, false, window, cx))
    });
    div()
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
                .children(buttons.left)
                .children(folder)
                .child(div().flex_1())
                .child(buttons.right),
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
        let content = match &self.groups {
            None => div().flex_1().into_any_element(),
            Some(Err(text)) => empty(t("duplicates.not_loaded"), text, false, vec![], cx).into_any_element(),
            Some(Ok(groups)) if groups.is_empty() => {
                empty(t("duplicates.none"), t("duplicates.none_text"), false, vec![], cx).into_any_element()
            }
            Some(Ok(groups)) => self.list(Rc::clone(groups), window, cx),
        };
        div()
            .debug_selector(|| "duplicates-page".into())
            .focus_area("duplicates-page", t("palette.duplicates"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(crumb(t("common.back")))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::files::FileRole;
    use mm_domain::ids::{MediaFileId, MovieId, RootId, Timestamp};

    use super::*;

    #[test]
    fn what_saves_the_most_comes_first() {
        let video = |size: u64, part| MediaFile {
            id: MediaFileId(1),
            root_id: RootId(1),
            path: size.to_string().into(),
            role: FileRole::Video,
            size,
            modified: Timestamp(0),
            part,
            version: None,
            missing: false,
            info: None,
        };
        let row = |name: &str, videos| {
            let item = ItemRef::Movie(MovieId(1));
            VideosRow { library_id: LibraryId(1), item, page: item, name: name.to_owned(), videos }
        };
        let few = row("few", vec![video(900, None), video(10, None)]);
        // The two parts are the larger version, together.
        let many = row("many", vec![video(60, Some(1)), video(70, Some(2)), video(100, None)]);
        let rows = rows(Duplicates { versions: vec![few, many], ..Duplicates::default() });
        let shown: Vec<String> = rows
            .iter()
            .map(|row| match row {
                Row::Section { count, spare, .. } => format!("{count}: {spare}"),
                Row::Versions(row, count) => format!("{} ({count})", row.name),
                Row::Movies(_) => String::new(),
            })
            .collect();
        assert_eq!(shown, ["2: 110", "many (2)", "few (2)"]);
    }
}
