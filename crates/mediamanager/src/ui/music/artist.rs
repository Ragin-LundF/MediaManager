//! The page of an artist: who it is, and the albums on a wall below.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ListAlignment, ListState, ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, list, px, relative,
};
use mm_domain::ids::{ArtistId, ItemRef, LibraryId, RootId};
use mm_domain::library::Library;
use mm_domain::music::{Artist, VARIOUS_ARTISTS, is_folder_of};

use super::{
    Details, artwork_button, close_gap, crumb, edit_button, gap_bar, gap_to_close, go, heading, long_text, match_again,
    not_there, open_artwork, open_edit, open_match,
};
use crate::app::actions::{EditTitle, MatchAgain, MoveDown, MoveLeft, MoveRight, MoveUp, Open, Primary, ShowArtwork};
use crate::app::backend::{self, error_text};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::library_look::Looks;
use crate::app::route::Route;
use crate::app::title::{Gap, Title, TitleRow};
use crate::ui::RAIL_WIDTH;
use crate::ui::confirm::bar;
use crate::ui::library::{drive_notice, music_caption};
use crate::ui::movie::library_color;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, icon};
use crate::ui::widgets::media::{Fact, facts, reveal};
use crate::ui::widgets::shelf::{Standing, Wall, board, cover, poster_or_sleeve};

const SIDE: f32 = 32.;
/// Room for the scroll bar.
const RIGHT: f32 = 22.;
const GAP: f32 = 20.;

pub fn artist_page(id: ArtistId, _: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| ArtistPage::new(id, cx));
    Page::new(&view, cx)
}

/// Oldest first.
pub fn albums_of(artist: ArtistId, titles: &[Title]) -> Vec<&Title> {
    let is_own = |title: &&Title| title.is_listed() && title.artist().is_some_and(|(id, _)| id == artist);
    let mut albums: Vec<_> = titles.iter().filter(is_own).collect();
    albums.sort_by(|one, other| {
        let place = |title: &Title| (title.year().is_none(), title.year());
        place(one).cmp(&place(other)).then_with(|| one.name().cmp(other.name()))
    });
    albums
}

struct ArtistPage {
    id: ArtistId,
    details: Details<Box<Artist>>,
    /// The albums that the details belong to; new ones mean that something changed.
    known: Option<Arc<[Title]>>,
    /// Of this artist, oldest first.
    albums: Vec<Title>,
    /// The album that the arrow keys start from.
    cursor: usize,
    shows_all_text: bool,
    wall: Wall,
    /// The head of the page, then the rows of the wall.
    list: ListState,
    focus: FocusHandle,
    albums_focus: FocusHandle,
    loading: Task<()>,
    _data: Subscription,
}

impl ArtistPage {
    fn new(id: ArtistId, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            id,
            details: Details::Loading,
            known: None,
            albums: Vec::new(),
            cursor: 0,
            shows_all_text: false,
            wall: Wall::new(0., 0.),
            list: ListState::new(1, ListAlignment::Top, px(400.)),
            focus: cx.focus_handle(),
            albums_focus: cx.focus_handle(),
            loading: Task::ready(()),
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
            // Gone, or on the way: the artist may arrive later.
            (None, _) => matches!(self.details, Details::Failed(_)),
            _ => false,
        };
        if is_same {
            return;
        }
        self.albums = albums_of(self.id, titles.as_deref().unwrap_or_default()).into_iter().cloned().collect();
        self.cursor = self.cursor.min(self.albums.len().saturating_sub(1));
        self.known = titles;
        self.lay_out_again();
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let artist = backend::artist(self.id, cx);
        self.loading = cx.spawn(async move |page, cx| {
            let loaded = artist.await;
            let _ = page.update(cx, |page, cx| {
                page.details = match loaded {
                    // Without albums the database still knows the artist, but the library does not show it.
                    Ok(Some(artist)) if LibraryData::global(cx).find(page.item()).is_some() => {
                        Details::Ready(Box::new(artist))
                    }
                    Ok(_) => Details::Failed(t("error.gone").into()),
                    Err(error) => Details::Failed(error_text(&error).into()),
                };
                page.list.remeasure_items(0..1);
                cx.notify();
            });
        });
    }

    fn item(&self) -> ItemRef {
        ItemRef::Artist(self.id)
    }

    /// The library of the artist, and its line there.
    fn shown(&self, cx: &App) -> Option<(LibraryId, Title)> {
        let (library, title) = LibraryData::global(cx).find(self.item())?;
        Some((library, title.clone()))
    }

    fn rows(&self) -> usize {
        self.albums.len().div_ceil(self.wall.columns)
    }

    fn lay_out_again(&self) {
        let top = self.list.logical_scroll_top();
        self.list.reset(self.rows() + 1);
        self.list.scroll_to(top);
    }

    /// The width of the window and the wanted size of the covers decide how many stand in a row.
    fn lay_out(&mut self, window: &Window, cx: &App) {
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * SIDE - RIGHT;
        let wall = Wall::new(width, cx.global::<Looks>().cover_width);
        if self.wall != wall {
            self.wall = wall;
            self.lay_out_again();
        }
    }

    fn step(&mut self, albums: isize, rows: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.albums.len().checked_sub(1) else { return };
        // The first key press shows where the cursor is.
        if self.albums_focus.is_focused(window) {
            let columns = self.wall.columns.cast_signed();
            let moved = self.cursor.checked_add_signed(albums + rows * columns);
            self.cursor = match moved {
                Some(moved) if moved <= last => moved,
                // The last row is shorter.
                Some(_) if rows > 0 && self.cursor / self.wall.columns < last / self.wall.columns => last,
                _ => self.cursor,
            };
        }
        self.list.scroll_to_reveal_item(self.cursor / self.wall.columns + 1);
        self.albums_focus.focus(window, cx);
        cx.notify();
    }

    fn open(&self, position: usize, window: &mut Window, cx: &mut App) {
        if let Some(ItemRef::Album(id)) = self.albums.get(position).map(Title::item) {
            go(Route::Album(id), window, cx);
        }
    }

    /// The folder of the artist, else those of the albums.
    fn folders(&self, library: &Library) -> Vec<PathBuf> {
        let place = |root, folder: &PathBuf| {
            let root = library.roots.iter().find(|known| known.id == root)?;
            Some(root.path.join(folder))
        };
        let home = if let Details::Ready(artist) = &self.details { artist.home.as_ref() } else { None };
        if let Some((root, folder)) = home {
            return place(*root, folder).into_iter().collect();
        }
        let homes: BTreeSet<_> =
            self.albums.iter().filter_map(|album| place(album.home().root, &album.home().folder)).collect();
        homes.into_iter().collect()
    }

    fn crumb(&self, library: Option<&Library>, cx: &App) -> impl IntoElement + use<> {
        let mut tools: Vec<AnyElement> = Vec::new();
        if let (Details::Ready(artist), Some(library)) = (&self.details, library)
            && artist.home.is_some()
        {
            tools.push(
                show_folders("reveal-artist", t("movie.reveal"), self.folders(library)).quiet().into_any_element(),
            );
        }
        if self.shown(cx).is_some_and(|(_, title)| !title.is_nobody()) {
            tools.push(edit_button(cx));
        }
        if self.has_own_folder() {
            tools.push(artwork_button(cx));
        }
        if self.shown(cx).is_some_and(|(_, title)| !title.has(Gap::Match) && !title.is_nobody()) {
            tools.push(match_again(cx));
        }
        crumb(library.map(|library| library.id), tools, cx)
    }

    /// Whether albums of other artists lie in the folder.
    fn has_others(&self, root: RootId, folder: &Path) -> bool {
        self.known.iter().flat_map(|titles| titles.iter()).any(|album| {
            album.is_listed()
                && album.artist().is_some_and(|(artist, _)| artist != self.id)
                && album.home().root == root
                && album.home().folder.starts_with(folder)
        })
    }

    /// Whether there is a place for files of the artist.
    fn has_own_folder(&self) -> bool {
        let Details::Ready(artist) = &self.details else { return false };
        let is_own = |(root, folder): &(RootId, PathBuf)| {
            is_folder_of(folder, &artist.metadata.name) && !self.has_others(*root, folder)
        };
        artist.home.as_ref().is_some_and(is_own)
    }

    /// Why the app keeps the picture and biography to itself.
    fn no_folder(&self, library: &Library, name: &str, cx: &App) -> Option<impl IntoElement + use<>> {
        let Details::Ready(artist) = &self.details else { return None };
        if name == VARIOUS_ARTISTS {
            return None;
        }
        let text = match artist.home.as_ref().filter(|(_, folder)| is_folder_of(folder, &artist.metadata.name)) {
            None => "music.no_artist_folder",
            Some((root, folder)) if self.has_others(*root, folder) => "music.shared_artist_folder",
            Some(_) => return None,
        };
        let theme = theme(cx);
        Some(
            div()
                .id("no-folder")
                .debug_selector(|| "no-folder".into())
                .role(Role::Status)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .py(px(9.))
                .px(px(20.))
                .bg(theme.colors.warn_soft)
                .line_height(relative(1.4))
                .child(icon("info", px(16.)).flex_none().text_color(theme.colors.warn))
                .child(div().flex_1().min_w_0().child(tr(text, &[("artist", &name)])))
                .child(show_folders("show-folders", t("music.show_folders"), self.folders(library))),
        )
    }

    fn head(&self, title: &Title, library: LibraryId, is_wide: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let head = div().w_full().px(px(SIDE)).pt(px(16.)).pb(px(26.));
        let is_various = title.name() == VARIOUS_ARTISTS;
        let theme = theme(cx);
        let color = library_color(library, cx);
        let picture = (!is_various).then(|| {
            let size = px(if is_wide { 168. } else { 128. });
            poster_or_sleeve(title, color, size, window, cx).shadow(theme.shadow_case.clone())
        });
        let artist = if let Details::Ready(artist) = &self.details { Some(artist) } else { None };
        let data = artist.map(|artist| &artist.metadata);
        let formats: BTreeSet<&str> = self
            .albums
            .iter()
            .filter_map(|album| if let TitleRow::Album(row) = &album.row { Some(&row.formats) } else { None })
            .flatten()
            .map(String::as_str)
            .collect();
        let styles = data.map(|data| if data.styles.is_empty() { &data.genres } else { &data.styles });
        let rows = [
            ("music.formed", data.and_then(|data| data.formed.clone())),
            ("music.disbanded", data.and_then(|data| data.disbanded.clone())),
            ("music.style", styles.filter(|_| !is_various).map(|styles| styles.join(", "))),
            ("music.albums", Some(self.albums.len().to_string())),
            ("music.format", Some(formats.into_iter().collect::<Vec<_>>().join(", "))),
        ];
        let rows: Vec<Fact> = rows
            .into_iter()
            .filter_map(|(name, text)| Some(Fact::new(t(name), text.filter(|text| !text.is_empty())?)))
            .collect();
        let text = match data.and_then(|data| data.biography.as_deref()) {
            Some(biography) => Some(long_text(
                biography,
                self.shows_all_text,
                |page: &mut Self, _, _, cx| {
                    page.shows_all_text = !page.shows_all_text;
                    page.list.remeasure_items(0..1);
                    cx.notify();
                },
                cx,
            )),
            None if title.has(Gap::Match) && !is_various => {
                Some(div().text_color(theme.colors.text_muted).child(t("music.artist_unknown")))
            }
            None => None,
        };
        head.child(
            div().flex().items_start().gap(px(26.)).children(picture).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(heading(title.name(), is_wide, cx))
                    .child(div().mt(px(12.)).child(facts("facts", 92., rows, cx)))
                    .children(text.map(|text| text.mt(px(12.)))),
            ),
        )
    }

    fn row(&self, row: usize, library: LibraryId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let color = library_color(library, cx);
        let width = px(self.wall.cover_width);
        let shows_cursor = self.albums_focus.is_focused(window);
        let (mut covers, mut captions) = (div(), div());
        let start = row * self.wall.columns;
        for (position, title) in self.albums.iter().enumerate().skip(start).take(self.wall.columns) {
            let standing = Standing { selected: false, focused: shows_cursor && self.cursor == position };
            covers = covers.child(
                cover(("album", position), title, color, width, standing, window, cx)
                    .debug_selector(|| format!("album-{position}"))
                    .on_click(cx.listener(move |page, _, window, cx| {
                        page.cursor = position;
                        page.open(position, window, cx);
                    })),
            );
            captions = captions.child(div().flex_none().w(width).child(music_caption(position, title, false, cx)));
        }
        let line = |line: Div| line.flex().gap(px(GAP)).px(px(SIDE));
        div()
            .w_full()
            // Room to rise.
            .pt(px(8.))
            .pb(px(18.))
            .child(line(covers))
            .child(board(cx))
            .child(line(captions))
            .into_any_element()
    }

    fn body(&self, title: &Title, library: LibraryId, is_wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity();
        let title = title.clone();
        let draw = move |index: usize, window: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| match index.checked_sub(1) {
                None => page.head(&title, library, is_wide, window, cx).into_any_element(),
                Some(row) => page.row(row, library, window, cx),
            })
        };
        div()
            .focus_area("artist-albums", t("music.albums"), &self.albums_focus)
            .debug_selector(|| "artist-albums".into())
            .key_context("Titles")
            .relative()
            .flex_1()
            .min_h_0()
            .child(list(self.list.clone(), draw).size_full())
            .child(bar(&self.list))
            .into_any_element()
    }
}

/// A click opens the folders in the Finder.
fn show_folders(id: &'static str, label: &'static str, folders: Vec<PathBuf>) -> PushButton {
    // shortcut: at most ten windows; list the folders if somebody misses the others.
    const MOST: usize = 10;
    PushButton::new(id, label).with_icon("folder-open").on_click(move |_, window, cx| {
        for folder in folders.iter().take(MOST) {
            reveal(folder, window, cx);
        }
    })
}

impl Focusable for ArtistPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ArtistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.lay_out(window, cx);
        let shown = self.shown(cx);
        let library = shown.as_ref().and_then(|(library, _)| LibraryData::global(cx).library(*library)).cloned();
        let is_wide = window.viewport_size().width >= px(WIDE);
        let content = match (&self.details, &shown) {
            (Details::Failed(text), _) => not_there(text, cx),
            (Details::Ready(_), Some((library, title))) => self.body(title, *library, is_wide, cx),
            // Still on the way.
            _ => div().flex_1().into_any_element(),
        };
        let note = library.as_ref().zip(shown.as_ref());
        let note = note.and_then(|(library, (_, title))| self.no_folder(library, title.name(), cx));
        div()
            .debug_selector(|| "artist-page".into())
            .focus_area("artist-page", t("music.artist"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme(cx).colors.text)
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.step(-1, 0, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.step(1, 0, window, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.step(0, -1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.step(0, 1, window, cx)))
            .on_action(cx.listener(|page, _: &Open, window, cx| page.open(page.cursor, window, cx)))
            .on_action(cx.listener(|page, _: &EditTitle, window, cx| {
                if let Some((_, title)) = page.shown(cx) {
                    open_edit(&title, window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &ShowArtwork, window, cx| {
                if let Some((_, title)) = page.shown(cx).filter(|_| page.has_own_folder()) {
                    open_artwork(&title, window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &MatchAgain, window, cx| {
                if let Some((library, title)) = page.shown(cx) {
                    open_match(library, &title, window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &Primary, window, cx| match page.shown(cx) {
                // On a button, Enter belongs to the button.
                Some((library, title)) if gap_to_close(&title).is_some() && page.focus.is_focused(window) => {
                    close_gap(library, &title, window, cx);
                }
                _ => cx.propagate(),
            }))
            .children(library.as_ref().and_then(|library| drive_notice(library.id, cx)))
            .child(self.crumb(library.as_ref(), cx))
            .children(note)
            .child(content)
            .children(shown.as_ref().and_then(|(library, title)| gap_bar(*library, title, cx)))
    }
}
