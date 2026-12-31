//! What OpenSubtitles.com has for a video of a movie or episode.

use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Task, Window, div, px,
};
use mm_app::{Error, SubtitleHit};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId};

use super::{Picker, list, muted, subtitle_error};
use crate::app::backend::{self, Backend};
use crate::app::commands;
use crate::app::i18n::{language, number, t, tr};
use crate::ui::confirm::{Question, ask};
use crate::ui::settings::subtitle_language_choices;
use crate::ui::widgets::controls::{FocusArea as _, Segment, select};
use crate::ui::widgets::{pick_row, toast};

struct Subtitles {
    library: LibraryId,
    item: ItemRef,
    name: String,
    /// Empty until they are read.
    videos: Vec<MediaFile>,
    video: usize,
    /// `None` for all languages of the settings.
    language: Option<&'static str>,
    /// `None` while the server is asked.
    hits: Option<Result<Vec<SubtitleHit>, String>>,
    picked: usize,
    /// How many downloads are left, in words.
    quota: Option<String>,
    focus: FocusHandle,
    searching: Task<()>,
    _asking: Task<()>,
}

pub fn open(library: LibraryId, item: ItemRef, name: &str, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else { return };
    let view = cx.new(|cx: &mut Context<Subtitles>| {
        let files = files_of(item, cx);
        let searching = cx.spawn(async move |view, cx| {
            let files = files.await;
            let _ = view.update(cx, |view: &mut Subtitles, cx| match files {
                Ok(files) => {
                    view.videos = files;
                    view.search(cx);
                }
                Err(error) => view.show(Err(error), cx),
            });
        });
        let asking = cx.spawn(async move |view, cx| {
            let quota = app.subtitle_quota().await;
            let _ = view.update(cx, |view: &mut Subtitles, cx| {
                view.quota = Some(quota.map_or_else(
                    |error| subtitle_error(&error),
                    |quota| tr("subtitle.left_of", &[("n", &quota.left), ("all", &quota.per_day)]),
                ));
                cx.notify();
            });
        });
        Subtitles {
            library,
            item,
            name: name.to_owned(),
            videos: Vec::new(),
            video: 0,
            language: None,
            hits: None,
            picked: 0,
            quota: None,
            focus: cx.focus_handle(),
            searching,
            _asking: asking,
        }
    });
    super::open(view, tr("subtitle.title", &[("name", &name)]), t("subtitle.do"), window, cx);
}

/// The videos that are there.
fn files_of(item: ItemRef, cx: &App) -> Task<mm_app::Result<Vec<MediaFile>>> {
    let (movie, episode) = match item {
        ItemRef::Movie(id) => (Some(backend::movie(id, cx)), None),
        ItemRef::Episode(id) => (None, Some(backend::episode(id, cx))),
        _ => (None, None),
    };
    cx.spawn(async move |_| {
        let mut files = Vec::new();
        if let Some(movie) = movie {
            files = movie.await?.ok_or(Error::NotFound)?.files;
        } else if let Some(episode) = episode {
            files = episode.await?.ok_or(Error::NotFound)?.files;
        }
        files.retain(|file| file.role == FileRole::Video && !file.missing);
        Ok(files)
    })
}

impl Subtitles {
    fn search(&mut self, cx: &mut Context<Self>) {
        (self.hits, self.picked) = (None, 0);
        cx.notify();
        let (Some(app), Some(video)) = (Backend::app(cx), self.videos.get(self.video)) else {
            return self.show(Err(Error::NotFound), cx);
        };
        let languages = self.language.map(str::to_owned).into_iter().collect();
        let hits = app.subtitles(self.item, video.id, languages);
        self.searching = cx.spawn(async move |view, cx| {
            let hits = hits.await;
            let _ = view.update(cx, |view, cx| view.show(hits, cx));
        });
    }

    fn show(&mut self, hits: mm_app::Result<Vec<SubtitleHit>>, cx: &mut Context<Self>) {
        self.hits = Some(hits.map_err(|error| subtitle_error(&error)));
        cx.notify();
    }

    fn picked(&self) -> Option<&SubtitleHit> {
        self.hits.as_ref()?.as_ref().ok()?.get(self.picked)
    }

    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let choose = move |language: Option<&'static str>, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.language = language;
                view.search(cx);
            });
        };
        let wanted = {
            let choose = choose.clone();
            Segment::new(t("subtitle.wanted"), self.language.is_none(), move |_, cx| choose(None, cx))
        };
        let others =
            subtitle_language_choices(self.language.unwrap_or_default(), move |code, cx| choose(Some(code), cx));
        let languages = std::iter::once(wanted).chain(others).collect();
        let videos = (self.videos.len() > 1).then(|| {
            let choices = self.videos.iter().enumerate().map(|(index, video)| {
                let view = cx.entity();
                let name = video.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                Segment::new(name, index == self.video, move |_, cx| {
                    view.update(cx, |view, cx| {
                        view.video = index;
                        view.search(cx);
                    });
                })
            });
            select("subtitle-video", t("subtitle.video"), choices.collect(), cx)
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(select("subtitle-language", t("subtitle.language"), languages, cx))
            .children(videos)
    }
}

/// What helps to choose.
fn description(hit: &SubtitleHit) -> String {
    let marks = [
        (hit.fits_file, "subtitle.fits"),
        (hit.is_sdh, "subtitle.sdh"),
        (hit.is_forced, "subtitle.forced"),
        (hit.is_machine_made, "subtitle.machine"),
        (hit.is_trusted, "subtitle.trusted"),
    ];
    let marks = marks.into_iter().filter(|(is_so, _)| *is_so).map(|(_, key)| t(key).to_owned());
    let downloads = number(usize::try_from(hit.downloads).unwrap_or(usize::MAX));
    let parts = std::iter::once(language(&hit.language)).chain(marks);
    parts.chain([tr("subtitle.downloads", &[("n", &downloads)])]).collect::<Vec<_>>().join(" · ")
}

impl Picker for Subtitles {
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
        let (Some(app), Some(hit)) = (Backend::app(cx), self.picked().cloned()) else { return };
        let Some(video) = self.videos.get(self.video).map(|video| video.id) else { return };
        let item = self.item;
        let question = Question::new(tr("subtitle.ask", &[("name", &self.name)])).button(t("subtitle.do"));
        let save = move |files, cx: &mut App| cx.background_spawn(app.set_subtitle(item, video, hit.clone(), files));
        let say = |left: Option<u32>, window: &mut Window, cx: &mut App| {
            let text = left.map_or_else(|| t("subtitle.saved_only").into(), |n| tr("subtitle.saved", &[("n", &n)]));
            toast(text, window, cx);
        };
        commands::after(ask(question, save, window, cx), say, window, cx);
    }
}

impl Render for Subtitles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.hits {
            None => muted(t("subtitle.loading"), cx).into_any_element(),
            Some(Err(error)) => muted(error.clone(), cx).into_any_element(),
            Some(Ok(hits)) if hits.is_empty() => muted(t("subtitle.none"), cx).into_any_element(),
            Some(Ok(hits)) => list(hits.iter().enumerate().map(|(index, hit)| {
                pick_row(
                    ("subtitle", index),
                    hit.release.clone(),
                    muted(description(hit), cx),
                    index == self.picked,
                    cx,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.picked = index;
                    cx.notify();
                }))
            })),
        };
        div()
            .debug_selector(|| "subtitles".into())
            .focus_area("subtitles", t("settings.subtitles"), &self.focus)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(self.filters(cx))
            .child(content)
            .child(muted(self.quota.clone().unwrap_or_default(), cx).debug_selector(|| "subtitle-quota".into()))
    }
}
