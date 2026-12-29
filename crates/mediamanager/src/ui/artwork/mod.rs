//! Choosing images for a movie, set, show, season, episode, album or artist.

mod aside;
mod bar;
mod grid;
mod own_image;
mod page;
mod preview;
mod rows;

use gpui_kit::{App, AppContext as _, Window};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;

use crate::ui::shell::Page;

pub fn page(item: ItemRef, kind: ArtworkKind, window: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| page::ArtworkPage::new(item, kind, window, cx));
    Page::new(&view, cx)
}

fn is_music(item: ItemRef) -> bool {
    matches!(item, ItemRef::Album(_) | ItemRef::Artist(_))
}

/// The text key of a kind of image.
fn kind_name(item: ItemRef, kind: ArtworkKind) -> &'static str {
    match kind {
        ArtworkKind::Poster if matches!(item, ItemRef::Album(_)) => "music.cover",
        ArtworkKind::Poster if matches!(item, ItemRef::Artist(_)) => "music.picture",
        ArtworkKind::Poster => "movie.poster",
        ArtworkKind::Fanart => "movie.backdrop",
        ArtworkKind::Extrafanart => "artwork.extrafanart",
        ArtworkKind::Clearlogo => "movie.logo",
        ArtworkKind::Banner => "artwork.banner",
        ArtworkKind::Landscape => "artwork.landscape",
        ArtworkKind::Thumb => "artwork.thumb",
        ArtworkKind::Clearart => "artwork.clearart",
        ArtworkKind::Disc => "artwork.disc",
        ArtworkKind::Characterart => "artwork.characterart",
        ArtworkKind::Keyart => "artwork.keyart",
        ArtworkKind::Squareart => "artwork.squareart",
    }
}

/// The kind of the candidates that can be taken for `kind`: sources only know one kind of background.
fn offered_as(kind: ArtworkKind) -> ArtworkKind {
    if kind == ArtworkKind::Extrafanart { ArtworkKind::Fanart } else { kind }
}

/// Height of an image of this kind for a width of 1.
fn proportion(item: ItemRef, kind: ArtworkKind) -> f32 {
    match kind {
        ArtworkKind::Poster if is_music(item) => 1.,
        ArtworkKind::Poster | ArtworkKind::Keyart => 1.5,
        ArtworkKind::Disc | ArtworkKind::Squareart => 1.,
        ArtworkKind::Characterart => 1.2,
        ArtworkKind::Clearlogo => 0.4,
        ArtworkKind::Banner => 0.185,
        ArtworkKind::Fanart
        | ArtworkKind::Extrafanart
        | ArtworkKind::Landscape
        | ArtworkKind::Thumb
        | ArtworkKind::Clearart => 0.5625,
    }
}

/// Parts of it are see-through, or it must not be cut.
fn is_cut_out(kind: ArtworkKind) -> bool {
    matches!(kind, ArtworkKind::Clearlogo | ArtworkKind::Clearart | ArtworkKind::Disc | ArtworkKind::Characterart)
}
