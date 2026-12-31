//! The trailers that the sources know of a movie or show.

use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Task, Window, div, px,
};
use mm_app::Files;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::metadata::Trailer;

use super::{Picker, list, muted};
use crate::app::backend::{Backend, error_text};
use crate::app::commands;
use crate::app::i18n::{t, tr};
use crate::ui::confirm::{Question, ask};
use crate::ui::widgets::controls::FocusArea as _;
use crate::ui::widgets::pick_row;

struct Trailers {
    library: LibraryId,
    item: ItemRef,
    name: String,
    /// `None` while they are read.
    list: Option<Result<Vec<Trailer>, String>>,
    picked: usize,
    focus: FocusHandle,
    _loading: Task<()>,
}

pub fn open(library: LibraryId, item: ItemRef, name: &str, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else { return };
    let view = cx.new(|cx: &mut Context<Trailers>| {
        let loading = cx.spawn(async move |view, cx| {
            let list = app.trailers(item).await.map_err(|error| error_text(&error));
            let _ = view.update(cx, |view, cx| {
                view.list = Some(list);
                cx.notify();
            });
        });
        Trailers {
            library,
            item,
            name: name.to_owned(),
            list: None,
            picked: 0,
            focus: cx.focus_handle(),
            _loading: loading,
        }
    });
    super::open(view, tr("trailer.title", &[("name", &name)]), t("trailer.do"), window, cx);
}

impl Trailers {
    fn picked(&self) -> Option<&Trailer> {
        self.list.as_ref()?.as_ref().ok()?.get(self.picked)
    }
}

impl Picker for Trailers {
    fn library(&self) -> LibraryId {
        self.library
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn has_pick(&self) -> bool {
        self.picked().is_some()
    }

    fn take(&self, window: &mut Window, cx: &mut App) {
        let (Some(app), Some(trailer)) = (Backend::app(cx), self.picked().cloned()) else { return };
        let (library, item) = (self.library, self.item);
        let question = Question::new(tr("trailer.ask", &[("name", &self.name)])).button(t("trailer.do"));
        let load = move |files, cx: &mut App| match files {
            Files::Preview(preview) => cx.background_spawn(app.preview_trailer(item, preview)),
            files => {
                app.start_trailer(library, item, trailer.clone(), files);
                Task::ready(Ok(()))
            }
        };
        commands::after(ask(question, load, window, cx), |(), _, _| {}, window, cx);
    }
}

impl Render for Trailers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.list {
            None => muted(t("trailer.loading"), cx).into_any_element(),
            Some(Err(error)) => muted(error.clone(), cx).into_any_element(),
            Some(Ok(trailers)) if trailers.is_empty() => muted(t("error.no_trailer"), cx).into_any_element(),
            Some(Ok(trailers)) => list(trailers.iter().enumerate().map(|(index, trailer)| {
                let name = if trailer.name.is_empty() { t("trailer.no_name") } else { &trailer.name };
                pick_row(("trailer", index), name.to_owned(), muted(trailer.url.clone(), cx), index == self.picked, cx)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.picked = index;
                        cx.notify();
                    }))
            })),
        };
        div()
            .debug_selector(|| "trailers".into())
            .focus_area("trailers", t("settings.trailers"), &self.focus)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(muted(t("trailer.text"), cx))
            .child(content)
    }
}
