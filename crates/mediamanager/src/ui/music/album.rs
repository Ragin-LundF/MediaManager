//! The page of an album: its cover and facts at the left, its tracks at the right.

use std::sync::Arc;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, MouseButton, MouseDownEvent, ParentElement as _,
    Render, Role, ScrollHandle, Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, list, px, relative,
};
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, LibraryId};
use mm_domain::music::{Album, TagProblem, Track};

use super::artist::albums_of;
use super::tags::{self, TagRuns};
use super::tracks::{Beside, Line, Tracks, audio_file, file_name, spoken};
use super::{
    Details, artwork_button, close_gap, crumb, edit_button, gap_bar, gap_to_close, go, heading, long_text, match_again,
    not_there, open_artwork, open_edit, open_match,
};
use crate::app::actions::{EditTitle, MatchAgain, MoveDown, MoveLeft, MoveRight, MoveUp, Primary, ShowArtwork};
use crate::app::backend::{self, error_text};
use crate::app::commands::{self, Command};
use crate::app::edit_values::provider_name;
use crate::app::i18n::{self, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::listing::Listing;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::app::title::{Gap, Title};
use crate::ui::confirm::bar;
use crate::ui::library::{LibraryView, drive_notice, play_time, tag_problem_text};
use crate::ui::movie::library_color;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, icon};
use crate::ui::widgets::media::{Fact, facts, file_path, link, open_file, reveal};
use crate::ui::widgets::shelf::{gap_text, poster_or_sleeve};
use crate::ui::widgets::{Column, ROW_HEIGHT, cell, table_row, toast};

/// Space at the sides of a row, which reaches further than its text.
const ROW_PADDING: f32 = 20.;
const PADDING: f32 = 32.;

/// `library` knows the neighbours of the album: the order and filter that the user came from. When that was the page of
/// `artist`, they are the albums there.
pub fn album_page(
    id: AlbumId,
    library: Option<Entity<LibraryView>>,
    artist: Option<ArtistId>,
    _: &mut Window,
    cx: &mut App,
) -> Page {
    let view = cx.new(|cx| AlbumPage::new(id, library, artist, cx));
    Page::new(&view, cx)
}

struct AlbumPage {
    id: AlbumId,
    library: Option<Entity<LibraryView>>,
    artist: Option<ArtistId>,
    details: Details<Box<(Album, Tracks)>>,
    /// The titles that the details belong to; new ones mean that something changed.
    known: Option<Arc<[Title]>>,
    /// The track that the arrow keys start from.
    cursor: Option<usize>,
    shows_all_text: bool,
    /// The head of the page, then the lines of the tracks.
    list: ListState,
    side_scroll: ScrollHandle,
    focus: FocusHandle,
    tracks_focus: FocusHandle,
    tag_runs: Entity<TagRuns>,
    loading: Task<()>,
    _changes: [Subscription; 2],
}

impl AlbumPage {
    fn new(
        id: AlbumId,
        library: Option<Entity<LibraryView>>,
        artist: Option<ArtistId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut page = Self {
            id,
            library,
            artist,
            details: Details::Loading,
            known: None,
            cursor: None,
            shows_all_text: false,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            side_scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            tracks_focus: cx.focus_handle(),
            tag_runs: cx.new(|cx| TagRuns::new(Some(id), cx)),
            loading: Task::ready(()),
            _changes: [
                cx.observe_global::<LibraryData>(Self::data_changed),
                // They may allow to write tags.
                cx.observe_global::<SettingsModel>(|_, cx| cx.notify()),
            ],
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
            // Gone, or on the way: the album may arrive later.
            (None, _) => matches!(self.details, Details::Failed(_)),
            _ => false,
        };
        if !is_same {
            self.known = titles;
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let album = backend::album(self.id, cx);
        self.loading = cx.spawn(async move |page, cx| {
            let loaded = album.await;
            let _ = page.update(cx, |page, cx| {
                page.show(loaded, cx);
                cx.notify();
            });
        });
    }

    fn show(&mut self, loaded: mm_app::Result<Option<(Album, Vec<Track>)>>, cx: &App) {
        let shown = self.shown(cx);
        self.details = match (loaded, shown) {
            (Ok(Some((album, tracks))), Some((_, title))) => {
                let tracks = Tracks::new(&album, title.artist().map_or("", |(_, name)| name), tracks);
                self.cursor = self.cursor.filter(|cursor| *cursor < tracks.list.len());
                // The scroll place stays as far as the lines are the same.
                let lines = tracks.lines.len() + 1;
                if self.list.item_count() == lines {
                    self.list.remeasure();
                } else {
                    self.list.reset(lines);
                }
                Details::Ready(Box::new((album, tracks)))
            }
            (Ok(_), _) => Details::Failed(t("error.gone").into()),
            (Err(error), _) => Details::Failed(error_text(&error).into()),
        };
    }

    fn item(&self) -> ItemRef {
        ItemRef::Album(self.id)
    }

    /// The library of the album, and its line there.
    fn shown(&self, cx: &App) -> Option<(LibraryId, Title)> {
        let (library, title) = LibraryData::global(cx).find(self.item())?;
        Some((library, title.clone()))
    }

    /// After the last comes the first.
    fn neighbour(&self, steps: isize, cx: &App) -> Option<ItemRef> {
        let library = self.library.as_ref()?.read(cx);
        let of_artist = self.artist.zip(self.known.as_ref()).map(|(artist, titles)| albums_of(artist, titles));
        let Some(albums) = of_artist else { return library.neighbour(self.item(), steps) };
        // The search leads from here to albums of others.
        let Some(position) = albums.iter().position(|album| album.item() == self.item()) else {
            return library.neighbour(self.item(), steps);
        };
        let next = (position + albums.len()).checked_add_signed(steps)? % albums.len();
        (next != position).then(|| albums[next].item())
    }

    fn step_album(&self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ItemRef::Album(id)) = self.neighbour(steps, cx) {
            go(Route::Album(id), window, cx);
        }
    }

    fn step_track(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Details::Ready(ready) = &self.details else { return };
        let Some(last) = ready.1.list.len().checked_sub(1) else { return };
        let cursor = match self.cursor {
            // The first key press shows where the cursor is.
            Some(cursor) if self.tracks_focus.is_focused(window) => cursor.saturating_add_signed(steps).min(last),
            Some(cursor) => cursor,
            None => 0,
        };
        self.cursor = Some(cursor);
        if let Some(line) = ready.1.line_of(cursor) {
            // The line above comes along: the name of the disc would cover the track.
            self.list.scroll_to_reveal_item(line);
            self.list.scroll_to_reveal_item(line + 1);
        }
        self.tracks_focus.focus(window, cx);
        cx.notify();
    }

    fn crumb(&self, library: Option<LibraryId>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut tools: Vec<AnyElement> = Vec::new();
        if let (Details::Ready(ready), Some(library)) = (&self.details, library) {
            let folder = folder_of(library, &ready.0, cx);
            let show = PushButton::new("reveal-album", t("movie.reveal"))
                .quiet()
                .with_icon("folder-open")
                .on_click(move |_, window, cx| reveal(&folder, window, cx));
            tools.push(show.into_any_element());
        }
        if matches!(self.details, Details::Ready(_)) {
            tools.extend([edit_button(cx), artwork_button(cx)]);
        }
        if self.shown(cx).is_some_and(|(_, title)| !title.has(Gap::Match)) {
            tools.push(match_again(cx));
        }
        let has_neighbours = self.neighbour(1, cx).is_some();
        for (id, icon, label, steps) in
            [("previous", "chevron-left", "music.previous", -1), ("next", "chevron-right", "music.next", 1)]
        {
            let step = PushButton::icon(id, icon, t(label))
                .disabled(!has_neighbours)
                .on_click(cx.listener(move |page, _, window, cx| page.step_album(steps, window, cx)));
            tools.push(step.into_any_element());
        }
        crumb(library, tools, cx)
    }

    /// The cover, and what is known of the album.
    fn side(
        &self,
        library: LibraryId,
        title: &Title,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Details::Ready(ready) = &self.details else { return div().into_any_element() };
        let (album, tracks) = &**ready;
        let width = px(if is_wide { 272. } else { 240. });
        let color = library_color(library, cx);
        let cover = poster_or_sleeve(title, color, width, window, cx).shadow(theme(cx).shadow_case.clone());
        let data = &album.metadata;
        let discs = if album.tag_problems.contains(&TagProblem::DiscUnknown) {
            "?".to_owned()
        } else {
            tracks.discs.len().to_string()
        };
        let folder = folder_of(library, album, cx);
        let known = data.ids.first().map(|id| provider_name(&id.provider).to_owned());
        let rows = [
            ("sort.year", data.year.map(|year| year.to_string())),
            ("facet.genre", Some(data.genres.join(", "))),
            ("music.label", Some(data.labels.join(", "))),
            ("music.format", Some(tracks.format())),
            ("music.length", Some(play_time(tracks.seconds()))),
            ("music.discs_tracks", Some(format!("{discs} / {}", tracks.list.len()))),
            ("library.bytes", Some(i18n::size(tracks.size()))),
        ];
        let mut rows: Vec<Fact> = rows
            .into_iter()
            .filter_map(|(name, text)| Some(Fact::new(t(name), text.filter(|text| !text.is_empty())?)))
            .collect();
        rows.push(
            Fact::links(t("music.folder"))
                .link(album.folder.display().to_string(), move |window, cx| reveal(&folder, window, cx)),
        );
        let is_unknown = title.has(Gap::Match).then(|| gap_text(Gap::Match, Listing::Albums).to_owned());
        rows.extend(is_unknown.or(known).map(|text| Fact::new(t("music.match"), text)));
        let content = div()
            .id("album-side")
            .debug_selector(|| "album-side".into())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .pl(px(PADDING))
            .pb(px(PADDING))
            .child(
                div()
                    .w(width)
                    .child(cover)
                    .child(div().mt(px(18.)).child(facts("facts", 92., rows, cx)))
                    .child(self.tag_runs.clone()),
            );
        div()
            .relative()
            .flex_none()
            .h_full()
            .w(width + px(PADDING + 14.))
            .child(content)
            .child(bar(&self.side_scroll))
            .into_any_element()
    }

    fn main(&self, title: &Title, is_wide: bool, cx: &mut Context<Self>) -> Div {
        let page = cx.entity();
        let title = title.clone();
        let draw = move |index: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| match index.checked_sub(1) {
                None => page.head(&title, is_wide, cx),
                Some(line) => page.line(line, &title, cx),
            })
        };
        let page = cx.entity();
        let menu = move |menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| page.read(cx).menu(menu, cx);
        div().relative().flex_1().min_w_0().h_full().child(
            div()
                .focus_area("tracks", t("music.tracks"), &self.tracks_focus)
                .debug_selector(|| "tracks".into())
                // A track under the pointer chooses itself after this; elsewhere there is no menu.
                .capture_any_mouse_down(cx.listener(|page, event: &MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Right {
                        page.cursor = None;
                        cx.notify();
                    }
                }))
                .size_full()
                .child(list(self.list.clone(), draw).size_full())
                .children(self.disc_above(cx))
                .child(bar(&self.list))
                .context_menu(menu),
        )
    }

    /// Title, artist, text and notes above the tracks.
    fn head(&self, title: &Title, is_wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let Details::Ready(ready) = &self.details else { return div().into_any_element() };
        let (album, tracks) = &**ready;
        let theme = theme(cx);
        let artist = title.artist().map(|(id, name)| {
            let on_click = move |window: &mut Window, cx: &mut App| go(Route::Artist(id), window, cx);
            div().flex().mt(px(8.)).font_weight(FontWeight::SEMIBOLD).child(link(
                "artist-link".into(),
                &name.to_owned().into(),
                Box::new(on_click),
                cx,
            ))
        });
        let text = match &album.metadata.review {
            Some(review) => Some(long_text(
                review,
                self.shows_all_text,
                |page: &mut Self, _, _, cx| {
                    page.shows_all_text = !page.shows_all_text;
                    page.list.remeasure_items(0..1);
                    cx.notify();
                },
                cx,
            )),
            None if title.has(Gap::Match) => {
                Some(div().max_w(px(720.)).text_color(theme.colors.text_muted).child(t("music.album_unknown")))
            }
            None => None,
        };
        div()
            .w_full()
            .px(px(ROW_PADDING))
            .pb(px(18.))
            .child(heading(title.name(), is_wide, cx))
            .children(artist)
            .children(text.map(|text| text.mt(px(12.))))
            .children(self.note(album, tracks, cx))
            .into_any_element()
    }

    /// What the tags lack, and what to do about it.
    fn note(&self, album: &Album, tracks: &Tracks, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if album.tag_problems.is_empty() {
            return None;
        }
        let theme = theme(cx);
        let paragraphs = album.tag_problems.iter().map(|problem| {
            div()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tag_problem_text(*problem)))
                .child(problem_text(*problem, tracks))
        });
        // A tag editor does not mend a damaged file.
        let is_curable = album.tag_problems.iter().any(|problem| *problem != TagProblem::Unreadable);
        let cure = is_curable.then(|| {
            if tags::is_allowed(cx) {
                t("tags.may_write").to_owned()
            } else {
                format!("{} {}", t("music.read_only"), t("music.use_tag_editor"))
            }
        });
        let write = tags::write_button("write-tags-now", album.library_id, album.id, cx).filter(|_| is_curable);
        let paths: Vec<String> = tracks
            .list
            .iter()
            .filter_map(audio_file)
            .map(|file| file_path(file, cx).unwrap_or_else(|| file.path.clone()).display().to_string())
            .collect();
        let copy = PushButton::new("copy-files", t("music.copy_files"))
            .with_icon("copy")
            .on_click(move |_, window, cx| copy(paths.join("\n"), window, cx));
        let scan = Command::ScanTitles(album.library_id, vec![self.item()]);
        let again = PushButton::new("scan-again", t("music.scan_again"))
            .with_icon("refresh-cw")
            .hint(commands::obstacle(&scan, album.library_id, cx))
            .on_click(move |_, window, cx| commands::run(scan.clone(), window, cx));
        Some(
            div()
                .id("tag-note")
                .debug_selector(|| "tag-note".into())
                .role(Role::Status)
                .flex()
                .gap(px(12.))
                .mt(px(18.))
                .max_w(px(760.))
                .p(px(14.))
                .rounded(theme.radius_control)
                .bg(theme.colors.warn_soft)
                .line_height(relative(1.45))
                .child(div().flex_none().pt(px(2.)).child(icon("tags", px(16.)).text_color(theme.colors.warn)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(10.))
                        .children(paragraphs)
                        .children(cure.map(|cure| div().child(cure)))
                        .child(div().flex().flex_wrap().gap(px(8.)).children(write).child(copy).child(again)),
                ),
        )
    }

    fn line(&self, index: usize, title: &Title, cx: &Context<Self>) -> AnyElement {
        let Details::Ready(ready) = &self.details else { return div().into_any_element() };
        let (album, tracks) = &**ready;
        match tracks.lines.get(index) {
            Some(Line::Disc(disc)) => disc_header(*disc, &tracks.discs[*disc].text(), cx).into_any_element(),
            Some(Line::Track(track)) => self.track(*track, album, tracks, title, cx),
            None => div().into_any_element(),
        }
    }

    fn track(&self, index: usize, album: &Album, tracks: &Tracks, title: &Title, cx: &Context<Self>) -> AnyElement {
        let track = &tracks.list[index];
        let theme = theme(cx);
        let muted = theme.colors.text_muted;
        let artist = title.artist().map_or("", |(_, name)| name);
        let is_missing = audio_file(track).is_none_or(|file| file.missing);
        let trouble =
            if is_missing { Some(t("media.missing")) } else { track.audio.is_none().then(|| t("music.unreadable")) };
        let beside = match tracks.beside {
            Beside::Nothing => None,
            Beside::Artist => Some(track.tags.artist.clone().unwrap_or_default()),
            Beside::File => Some(file_name(track, album).display().to_string()),
        };
        let length = track.audio.as_ref().map_or_else(|| "–".to_owned(), |audio| play_time(audio.duration_seconds));
        let number = track.number.map(|number| number.to_string());
        let file = beside.clone().filter(|_| tracks.beside == Beside::File);
        table_row(("track", index), self.cursor == Some(index), cx)
            .debug_selector(|| format!("track-{index}"))
            .aria_label(spoken(track, artist, file))
            .on_mouse_down(MouseButton::Left, cx.listener(move |page, _, window, cx| page.choose(index, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |page, _, window, cx| page.choose(index, window, cx)))
            .child(cell(Column::Fixed(36.)).justify_end().text_color(muted).children(number))
            .child(
                cell(Column::Flexible(160., 1.6))
                    .gap(px(10.))
                    .child(div().min_w_0().truncate().child(track.title.clone()))
                    .children(trouble.map(|trouble| {
                        let tip = if is_missing { trouble } else { t("music.unreadable_text") };
                        div()
                            .id("trouble")
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(5.))
                            .text_color(theme.colors.error)
                            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                            .child(icon("circle-alert", px(14.)))
                            .child(trouble)
                    })),
            )
            .children(beside.map(|text| {
                cell(Column::Flexible(120., 1.)).text_color(muted).child(div().min_w_0().truncate().child(text))
            }))
            .child(cell(Column::Fixed(56.)).justify_end().text_color(muted).child(length))
            .into_any_element()
    }

    fn choose(&mut self, track: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = Some(track);
        self.tracks_focus.focus(window, cx);
        cx.notify();
    }

    /// The name of the disc whose tracks are on screen, once its own line is scrolled away.
    fn disc_above(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let Details::Ready(ready) = &self.details else { return None };
        let tracks = &ready.1;
        let top = self.list.logical_scroll_top();
        let first = top.item_ix.checked_sub(1).filter(|line| *line < tracks.lines.len())?;
        let line = tracks.disc_line(first)?;
        let Line::Disc(disc) = tracks.lines[line] else { return None };
        (line < first || top.offset_in_item > px(0.)).then(|| {
            div().debug_selector(|| "disc-above".into()).absolute().top_0().left_0().w_full().child(disc_header(
                tracks.discs.len() + disc,
                &tracks.discs[disc].text(),
                cx,
            ))
        })
    }

    fn menu(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let Details::Ready(ready) = &self.details else { return menu };
        let track = self.cursor.and_then(|cursor| ready.1.list.get(cursor));
        let Some(file) = track.and_then(audio_file).cloned() else { return menu };
        let path = file_path(&file, cx).unwrap_or_else(|| file.path.clone()).display().to_string();
        let show = PopupMenuItem::new(t("movie.reveal"))
            .icon(icon("folder-open", px(16.)))
            .on_click(move |_, window, cx| open_file(&file, false, window, cx));
        let copy_path = PopupMenuItem::new(t("music.copy_path"))
            .icon(icon("copy", px(16.)))
            .on_click(move |_, window, cx| copy(path.clone(), window, cx));
        let write = track.filter(|_| tags::is_allowed(cx)).map(|track| {
            let (library, route) = (ready.0.library_id, tags::route(self.id, Some([track.id].into())));
            PopupMenuItem::new(t("tags.write_track"))
                .icon(icon("tags", px(16.)))
                .disabled(commands::no_changes(library, cx).is_some())
                .on_click(move |_, window, cx| go(route.clone(), window, cx))
        });
        menu.item(show).item(copy_path).when_some(write, PopupMenu::item)
    }
}

fn folder_of(library: LibraryId, album: &Album, cx: &App) -> std::path::PathBuf {
    let library = LibraryData::global(cx).library(library);
    let root = library.and_then(|library| library.roots.iter().find(|root| root.id == album.root_id));
    root.map_or_else(|| album.folder.clone(), |root| root.path.join(&album.folder))
}

fn copy(text: String, window: &mut Window, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    toast(t("common.copied"), window, cx);
}

fn problem_text(problem: TagProblem, tracks: &Tracks) -> String {
    match problem {
        TagProblem::DiscUnknown => {
            let times: Vec<_> =
                tracks.twins().into_iter().filter(|(disc, ..)| disc.is_none()).map(|twin| twin.2).collect();
            let key = match times.len() {
                0 => {
                    let unknown = tracks.list.iter().filter(|track| track.disc.is_none()).count();
                    return tr("music.note_disc_some", &[("n", &unknown)]);
                }
                1 => "music.note_disc_one",
                _ => "music.note_disc",
            };
            tr(key, &[("n", &times.len()), ("k", &times.iter().max().copied().unwrap_or_default())])
        }
        TagProblem::SameNumber => {
            let twins = tracks.twins();
            let known: Vec<_> = twins
                .iter()
                .filter_map(|(disc, number, count)| Some((*disc)?).map(|disc| (disc, number, count)))
                .collect();
            match known[..] {
                [(disc, number, count)] => tr("music.note_twin", &[("n", number), ("disc", &disc), ("k", count)]),
                _ => tr("music.note_twins", &[("n", &known.len())]),
            }
        }
        TagProblem::DiscNotInTags => t("music.note_disc_folder").to_owned(),
        TagProblem::TrackNumber => t("music.note_number").to_owned(),
        TagProblem::AlbumName => t("music.note_album").to_owned(),
        TagProblem::AlbumArtist => t("music.note_album_artist").to_owned(),
        TagProblem::SeveralAlbums => t("music.note_several").to_owned(),
        TagProblem::Unreadable => t("music.unreadable_text").to_owned(),
    }
}

fn disc_header(id: usize, text: &str, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    div()
        .id(("disc", id))
        .role(Role::Heading)
        .aria_label(text.to_owned())
        .flex()
        .items_center()
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(ROW_PADDING))
        .bg(theme.colors.bg)
        .border_b_1()
        .border_color(theme.colors.line_strong)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_owned())
}

impl Focusable for AlbumPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AlbumPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown(cx);
        let is_wide = window.viewport_size().width >= px(WIDE);
        let library = shown.as_ref().map(|(library, _)| *library);
        let content = match (&self.details, &shown) {
            (Details::Failed(text), _) => not_there(text, cx),
            (Details::Ready(_), Some((library, title))) => div()
                .flex()
                .flex_1()
                .min_h_0()
                .pt(px(8.))
                .child(self.side(*library, title, is_wide, window, cx))
                .child(self.main(title, is_wide, cx))
                .into_any_element(),
            // Still on the way.
            _ => div().flex_1().into_any_element(),
        };
        div()
            .debug_selector(|| "album-page".into())
            .focus_area("album-page", t("music.album"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme(cx).colors.text)
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.step_album(-1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.step_album(1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.step_track(-1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.step_track(1, window, cx)))
            .on_action(cx.listener(|page, _: &EditTitle, window, cx| {
                if let Some((_, title)) = page.shown(cx) {
                    open_edit(&title, window, cx);
                }
            }))
            .on_action(cx.listener(|page, _: &ShowArtwork, window, cx| {
                if let Some((_, title)) = page.shown(cx) {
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
                Some((library, title))
                    if gap_to_close(&title).is_some()
                        && (page.focus.is_focused(window) || page.tracks_focus.is_focused(window)) =>
                {
                    close_gap(library, &title, window, cx);
                }
                _ => cx.propagate(),
            }))
            .children(library.and_then(|library| drive_notice(library, cx)))
            .child(self.crumb(library, cx))
            .child(content)
            .children(shown.as_ref().and_then(|(library, title)| gap_bar(*library, title, cx)))
    }
}
