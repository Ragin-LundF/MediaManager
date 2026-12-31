//! Asks which of several movies stays when they become one.

use std::cell::Cell;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window, div, px, relative,
};
use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId, MovieId};
use mm_domain::movies::Movie;

use super::{description, videos};
use crate::app::backend;
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::{choices, pick_row, toast_problem};

struct Merge {
    library: LibraryId,
    movies: Vec<Movie>,
    /// Place of the movie that stays.
    kept: usize,
    /// Of the dialog itself: Enter confirms, instead of pressing the first button.
    focus: FocusHandle,
}

/// Loads the movies first.
pub fn open_for(library: LibraryId, items: &[ItemRef], window: &mut Window, cx: &mut App) {
    let movies: Vec<_> = items
        .iter()
        .filter_map(|item| if let ItemRef::Movie(id) = item { Some(backend::movie(*id, cx)) } else { None })
        .collect();
    window
        .spawn(cx, async move |cx| {
            let mut loaded = Vec::new();
            for movie in movies {
                loaded.extend(movie.await.ok().flatten());
            }
            let _ = cx.update(|window, cx| open(library, loaded, window, cx));
        })
        .detach();
}

pub fn open(library: LibraryId, movies: Vec<Movie>, window: &mut Window, cx: &mut App) {
    if movies.len() < 2 || window.has_active_dialog(cx) {
        return;
    }
    if movies.iter().any(|movie| movie.root_id != movies[0].root_id) {
        toast_problem(t("merge.other_folder"), window, cx);
        return;
    }
    let count = movies.len();
    // The one that is matched knows the most.
    let kept = movies.iter().position(|movie| !movie.metadata.ids.is_empty()).unwrap_or(0);
    let view = cx.new(|cx| Merge { library, movies, kept, focus: cx.focus_handle() });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            view.read(cx).focus.clone().focus(window, cx);
        }
        let (on_enter, on_click, content) = (view.clone(), view.clone(), view.clone());
        let blocked = commands::no_changes(library, cx);
        let label = tr("merge.do", &[("n", &count)]);
        let buttons = choices()
            .child(PushButton::new("cancel", t("common.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(PushButton::new("merge", label).primary().hint(blocked).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                start(&on_click, window, cx);
            }));
        dialog
            .w(px(620.))
            .rounded(theme(cx).radius_panel)
            .title(t("merge.title"))
            .footer(buttons)
            .on_ok(move |_, window, cx| {
                if blocked.is_none() {
                    start(&on_enter, window, cx);
                }
                blocked.is_none()
            })
            .content(move |body: DialogContent, _, _| body.child(content.clone()))
    });
}

fn start(view: &Entity<Merge>, window: &mut Window, cx: &mut App) {
    let merge = view.read(cx);
    let kept = merge.movies[merge.kept].id;
    let others: Vec<MovieId> = merge.movies.iter().map(|movie| movie.id).filter(|id| *id != kept).collect();
    commands::run(Command::Merge(merge.library, kept, others), window, cx);
}

impl Render for Merge {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let rows = self.movies.iter().enumerate().map(|(index, movie)| {
            let is_kept = index == self.kept;
            let name = match movie.metadata.year {
                Some(year) => format!("{} ({year})", movie.metadata.title),
                None => movie.metadata.title.clone(),
            };
            let videos = videos(&movie.files);
            let detail = description(&videos.iter().collect::<Vec<&MediaFile>>(), cx);
            pick_row(("keep", index), name, detail, is_kept, cx).on_click(cx.listener(move |merge, _, _, cx| {
                merge.kept = index;
                cx.notify();
            }))
        });
        div()
            .debug_selector(|| "merge-list".into())
            .focus_area("merge-list", t("merge.title"), &self.focus)
            .flex()
            .flex_col()
            .child(
                div().mb(px(14.)).text_color(theme.colors.text_muted).line_height(relative(1.5)).child(t("merge.text")),
            )
            .children(rows)
    }
}
