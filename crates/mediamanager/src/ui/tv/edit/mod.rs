//! Editing a show, a season or an episode.

mod episode;
mod season;
mod show;

use std::rc::Rc;

use gpui_kit::{
    App, IntoElement as _, ObjectFit, ParentElement as _, SharedString, Styled as _, StyledImage as _, Task, Window,
    div, img, px,
};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::rows::ImageRef;

use super::{library_color, writes_nfo};
use crate::app::backend::{self, error_text};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::ui::edit::{Picture, Setup, edit_page};
use crate::ui::images;
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::shelf::poster_or_sleeve;

/// `item` is a show, a season or an episode.
pub fn page(item: ItemRef, window: &mut Window, cx: &mut App) -> Page {
    let failed = |error: mm_app::Error| SharedString::from(error_text(&error));
    let gone = || SharedString::from(t("error.gone"));
    let load: Task<Result<Setup, SharedString>> = match item {
        ItemRef::Show(id) => {
            let detail = backend::show(id, cx);
            cx.spawn(async move |cx| {
                let detail = detail.await.map_err(failed)?.ok_or_else(gone)?;
                Ok(cx.update(|cx| show::setup(detail.show, cx)))
            })
        }
        ItemRef::Season(id) => {
            let detail = backend::show_of_season(id, cx);
            cx.spawn(async move |cx| {
                let detail = detail.await.map_err(failed)?.ok_or_else(gone)?;
                let season = detail.seasons.into_iter().find(|season| season.id == id).ok_or_else(gone)?;
                Ok(cx.update(|cx| season::setup(season, detail.show.library_id, cx)))
            })
        }
        ItemRef::Episode(id) => {
            let episode = backend::episode(id, cx);
            cx.spawn(async move |cx| {
                let episode = episode.await.map_err(failed)?.ok_or_else(gone)?;
                cx.update(|cx| {
                    let show = LibraryData::global(cx).find(ItemRef::Show(episode.show_id));
                    let library = show.map(|(library, _)| library).ok_or_else(gone)?;
                    Ok(episode::setup(episode, library, cx))
                })
            })
        }
        ItemRef::Movie(_) | ItemRef::MovieSet(_) => Task::ready(Err(gone())),
    };
    edit_page(label(item, cx), load, window, cx)
}

/// The page that the user came from. The show of a season or an episode is not known yet.
fn label(item: ItemRef, cx: &App) -> String {
    let found = LibraryData::global(cx).find(item);
    found.map_or(t("common.back").to_owned(), |(_, title)| title.name().to_owned())
}

fn changed_text(library: LibraryId, cx: &App) -> &'static str {
    if writes_nfo(library, cx) { "form.changed_nfo" } else { "form.changed" }
}

/// The poster of the show, unless there is an own image; `ratio` is its height by its width.
fn picture(image: Option<ImageRef>, ratio: f32, show: ShowId) -> Picture {
    Rc::new(move |width, window, cx| {
        let theme = theme(cx);
        let shadow = theme.shadow_case.clone();
        let width = px(width);
        if let Some(image) = image {
            let picture = images::cover(image, width, window, cx);
            return div()
                .w(width)
                .h(width * ratio)
                .rounded(theme.radius_case)
                .bg(theme.colors.sleeve)
                .shadow(shadow)
                .children(picture.map(|it| img(it).size_full().rounded(theme.radius_case).object_fit(ObjectFit::Cover)))
                .into_any_element();
        }
        let found = LibraryData::global(cx).find(ItemRef::Show(show)).map(|(id, title)| (id, title.clone()));
        let Some((library, title)) = found else { return div().into_any_element() };
        let color = library_color(library, cx);
        poster_or_sleeve(&title, color, width, window, cx).shadow(shadow).into_any_element()
    })
}
