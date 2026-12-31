//! Albums and artists.

mod album;
mod artist;
mod edit;
mod tags;
mod tracks;

pub use album::album_page;
pub use artist::artist_page;
pub use edit::edit_page;
pub use tags::{TagRuns, tags_page};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
    px, relative,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};

use crate::app::actions::{Back, EditTitle, Go, MatchAgain, ShowArtwork};
use crate::app::commands::{self, Command};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::{Gap, Title};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{copyable, counter, crumb_with, empty};

/// What a page loads for itself.
enum Details<T> {
    Loading,
    Failed(SharedString),
    Ready(T),
}

fn go(route: Route, window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Go(route)), cx);
}

fn edit_button(cx: &App) -> AnyElement {
    PushButton::new("edit", t("bulk.edit"))
        .quiet()
        .with_icon("pencil")
        .key("E")
        .hint(commands::read_only(cx))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(EditTitle), cx))
        .into_any_element()
}

fn artwork_button(cx: &App) -> AnyElement {
    PushButton::new("artwork", t("field.artwork"))
        .quiet()
        .with_icon("image")
        .key("A")
        .hint(commands::read_only(cx))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowArtwork), cx))
        .into_any_element()
}

fn open_artwork(title: &Title, window: &mut Window, cx: &mut App) {
    go(Route::Artwork(title.item(), ArtworkKind::Poster), window, cx);
}

fn open_edit(title: &Title, window: &mut Window, cx: &mut App) {
    if !title.is_nobody() {
        go(Route::Edit(title.item()), window, cx);
    }
}

/// Finds out again which album or artist it is.
fn match_again(cx: &App) -> AnyElement {
    PushButton::new("match", t("movie.match_again"))
        .quiet()
        .with_icon("refresh-cw")
        .key("M")
        .hint(commands::read_only(cx))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(MatchAgain), cx))
        .into_any_element()
}

fn open_match(library: LibraryId, title: &Title, window: &mut Window, cx: &mut App) {
    if !title.is_nobody() {
        go(Route::Match(library, Some([title.item()].into())), window, cx);
    }
}

/// The gap that the page offers to close: the first, as each needs the ones before.
fn gap_to_close(title: &Title) -> Option<Gap> {
    [Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name].into_iter().find(|gap| title.has(*gap))
}

fn write_nfo(library: LibraryId, title: &Title) -> Command {
    Command::WriteNfo(library, vec![title.item()])
}

fn gap_bar(library: LibraryId, title: &Title, cx: &App) -> Option<impl IntoElement + use<>> {
    let is_artist = matches!(title.item(), ItemRef::Artist(_));
    let gap = gap_to_close(title)?;
    let (text, button) = match gap {
        Gap::Nfo => ("movie.fix_nfo", "movie.fix_nfo_do"),
        Gap::Name if is_artist => ("music.fix_name_artist", "movie.fix_name_do"),
        Gap::Name => ("music.fix_name", "movie.fix_name_do"),
        Gap::Poster if is_artist => ("music.fix_picture_artist", "music.choose_picture"),
        Gap::Poster => ("music.fix_cover_album", "music.choose_cover"),
        _ if is_artist => ("music.fix_match_artist", "music.match_artist"),
        _ => ("music.fix_match_album", "music.match_album"),
    };
    let hint = match gap {
        Gap::Nfo => commands::obstacle(&write_nfo(library, title), library, cx),
        _ => commands::read_only(cx),
    };
    let title = title.clone();
    let button = PushButton::new("primary", t(button))
        .primary()
        .large()
        .key("⏎")
        .hint(hint)
        .on_click(move |_, window, cx| close_gap(library, &title, window, cx));
    Some(counter(t(text), vec![button.into_any_element()], cx))
}

fn close_gap(library: LibraryId, title: &Title, window: &mut Window, cx: &mut App) {
    match gap_to_close(title) {
        Some(Gap::Nfo) => {
            let command = write_nfo(library, title);
            if commands::obstacle(&command, library, cx).is_none() {
                commands::run(command, window, cx);
            }
        }
        Some(Gap::Poster) => open_artwork(title, window, cx),
        Some(Gap::Name) => go(Route::Rename(library, Some([title.item()].into())), window, cx),
        Some(_) => open_match(library, title, window, cx),
        None => {}
    }
}

fn crumb(library: Option<LibraryId>, tools: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    let name = library.map(|library| LibraryData::global(cx).name_of(library).to_owned());
    crumb_with(name.unwrap_or_else(|| t("common.back").to_owned()), tools)
}

/// Instead of a page whose item is gone or cannot be read.
fn not_there(text: &str, cx: &App) -> AnyElement {
    let back =
        PushButton::new("leave", t("common.back")).on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
    let buttons = vec![back.into_any_element()];
    div().flex_1().child(empty(t("music.not_there"), text, false, buttons, cx)).into_any_element()
}

fn heading(name: &str, is_wide: bool, cx: &App) -> Div {
    let theme = theme(cx);
    let text = div()
        .font_family(theme.font_title.clone())
        .font_weight(theme.title_weight)
        .text_size(if is_wide { theme.text.h1 } else { theme.text.h2 } * theme.title_scale)
        .line_height(relative(1.1))
        .line_clamp(2)
        .text_ellipsis()
        .child(theme.title_case(name));
    copyable("copy-title", text, name.to_owned())
}

/// Three lines of a text, with a button that shows the rest.
fn long_text<V: 'static>(
    text: &str,
    is_open: bool,
    on_toggle: impl Fn(&mut V, &ClickEvent, &mut Window, &mut Context<V>) + 'static,
    cx: &Context<V>,
) -> Div {
    // shortcut: counts letters instead of lines, so the button may be there for a text that just fits; measure the text
    // if that disturbs.
    const THREE_LINES: usize = 210;
    let theme = theme(cx);
    let is_long = text.chars().count() > THREE_LINES;
    let more = PushButton::new("more-text", t(if is_open { "music.less" } else { "movie.more" }))
        .quiet()
        .with_icon(if is_open { "chevron-up" } else { "chevron-down" })
        .on_click(cx.listener(on_toggle));
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(4.))
        .max_w(px(720.))
        .child(
            div()
                .w_full()
                .text_size(theme.text.lead)
                .line_height(relative(1.5))
                .when(is_long && !is_open, |text| text.line_clamp(3).text_ellipsis())
                .child(text.to_owned()),
        )
        // In line with the text.
        .children(is_long.then(|| div().ml(px(-12.)).child(more)))
}
