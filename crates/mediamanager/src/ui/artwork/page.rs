use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::VirtualListScrollHandle;
use gpui_kit::{
    AnyElement, App, Context, ExternalPaths, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollStrategy, Styled as _, Subscription, Window, div, px,
};
use mm_app::ImageChoice;
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::files::FileRole;
use mm_domain::ids::ItemRef;
use mm_domain::rows::ImageRef;

use super::rows::Rows;
use super::{is_music, kind_name, offered_as, own_image};
use crate::app::actions::{Back, Go, MoveDown, MoveLeft, MoveRight, MoveUp, Primary, ToggleSelected};
use crate::app::backend::online::{self, Source};
use crate::app::backend::{self, Owner, error_text};
use crate::app::commands;
use crate::app::i18n::{t, tr};
use crate::app::route::Route;
use crate::ui::confirm::{Asked, Question, ask};
use crate::ui::scrape::trouble::Trouble;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, Segment, segments, select};
use crate::ui::widgets::media::image_of;
use crate::ui::widgets::{crumb_with, empty, toast, toast_problem};

/// Kinds beside each other; the rarer ones are in a menu.
const MOST_SEGMENTS: usize = 7;
/// As in `mm-app`.
const ENDINGS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

pub struct ArtworkPage {
    pub(super) item: ItemRef,
    pub(super) kind: ArtworkKind,
    /// `None` until it is loaded.
    pub(super) owner: Option<Owner>,
    answer: Answer,
    /// Place in [`Rows::images`].
    pub(super) chosen: usize,
    /// Takes the place of `chosen`.
    pub(super) own: Option<Source>,
    pub(super) shows_preview: bool,
    /// For the current kind and this number of columns.
    rows: Option<(usize, Rc<Rows>)>,
    pub(super) scroll: VirtualListScrollHandle,
    pub(super) is_saving: bool,
    focus: FocusHandle,
    _back_in_window: Subscription,
}

enum Answer {
    Waiting,
    Ready(Vec<ArtworkCandidate>),
    Failed(Trouble),
}

impl ArtworkPage {
    pub fn new(item: ItemRef, kind: ArtworkKind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Back from the settings, or online again.
        let back_in_window = cx.observe_window_activation(window, |page, window, cx| {
            if window.is_window_active() && matches!(page.answer, Answer::Failed(Trouble::Key | Trouble::Offline)) {
                page.ask_again(cx);
            }
        });
        let mut page = Self {
            item,
            kind,
            owner: None,
            answer: Answer::Waiting,
            chosen: 0,
            own: None,
            shows_preview: false,
            rows: None,
            scroll: VirtualListScrollHandle::new(),
            is_saving: false,
            focus: cx.focus_handle(),
            _back_in_window: back_in_window,
        };
        page.load_owner(cx);
        page.load_candidates(cx);
        page
    }

    fn load_owner(&mut self, cx: &mut Context<Self>) {
        let owner = backend::artwork_owner(self.item, cx);
        cx.spawn(async move |page, cx| {
            let owner = owner.await;
            let _ = page.update(cx, |page, cx| {
                match owner {
                    Ok(owner) => page.owner = Some(owner),
                    Err(error) => page.answer = Answer::Failed(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_candidates(&mut self, cx: &mut Context<Self>) {
        let candidates = backend::artwork_candidates(self.item, cx);
        cx.spawn(async move |page, cx| {
            let candidates = candidates.await;
            let _ = page.update(cx, |page, cx| {
                page.rows = None;
                match candidates {
                    Ok(candidates) => page.answer = Answer::Ready(candidates),
                    Err(error) => page.answer = Answer::Failed(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_again(&mut self, cx: &mut Context<Self>) {
        online::try_again();
        self.answer = Answer::Waiting;
        self.load_owner(cx);
        self.load_candidates(cx);
        cx.notify();
    }

    pub(super) fn candidates(&self) -> &[ArtworkCandidate] {
        match &self.answer {
            Answer::Ready(candidates) => candidates,
            _ => &[],
        }
    }

    pub(super) fn rows(&mut self, columns: usize) -> Rc<Rows> {
        if let Some((_, rows)) = self.rows.as_ref().filter(|(known, _)| *known == columns) {
            return Rc::clone(rows);
        }
        let rows = Rc::new(Rows::new(self.candidates(), offered_as(self.kind), columns));
        self.rows = Some((columns, Rc::clone(&rows)));
        rows
    }

    /// The candidate at a place in [`Rows::images`].
    pub(super) fn candidate(&self, image: usize) -> Option<&ArtworkCandidate> {
        self.candidates().get(*self.rows.as_ref()?.1.images.get(image)?)
    }

    /// The candidate that would be saved.
    pub(super) fn chosen_candidate(&self) -> Option<&ArtworkCandidate> {
        self.own.is_none().then(|| self.candidate(self.chosen)).flatten()
    }

    /// The picture that would be saved, in full size.
    pub(super) fn chosen_picture(&self) -> Option<ImageRef> {
        let source = self.own.clone().or_else(|| Some(Source::Url(self.chosen_candidate()?.url.clone())))?;
        Some(online::picture(source))
    }

    /// What the title has of this kind now. Only of extra backgrounds there can be several, each once even if servers
    /// need copies under other names.
    pub(super) fn current(&self) -> Vec<ImageRef> {
        let Some(owner) = &self.owner else { return Vec::new() };
        if self.kind != ArtworkKind::Extrafanart {
            return image_of(&owner.files, self.kind).into_iter().collect();
        }
        let mut seen = HashSet::new();
        let files = owner.files.iter().filter(|file| file.role == FileRole::Artwork(self.kind) && !file.missing);
        let files = files.filter(|file| seen.insert((file.size, copy_name(&file.path))));
        files.map(|file| ImageRef { file_id: file.id, modified: file.modified }).collect()
    }

    /// Why nothing can be saved now.
    pub(super) fn obstacle(&self, cx: &App) -> Option<&'static str> {
        commands::no_changes(self.owner.as_ref()?.library, cx)
    }

    fn show_kind(&mut self, kind: ArtworkKind, window: &mut Window, cx: &mut Context<Self>) {
        (self.kind, self.chosen, self.own, self.rows) = (kind, 0, None, None);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn choose(&mut self, image: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = image;
        self.own = None;
        if let Some(row) = self.rows.as_ref().and_then(|(_, rows)| rows.row_of(image)) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.rows.as_ref().and_then(|(_, rows)| rows.images.len().checked_sub(1)) else { return };
        self.choose(self.chosen.saturating_add_signed(step).min(last), window, cx);
    }

    fn step_row(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(image) = self.rows.as_ref().and_then(|(_, rows)| rows.beside(self.chosen, down)) {
            self.choose(image, window, cx);
        }
    }

    pub(super) fn use_own(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.own = Some(source);
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let is_image = |path: &&std::path::PathBuf| {
            let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            ENDINGS.contains(&ending.as_str())
        };
        match paths.paths().iter().find(is_image) {
            Some(path) => self.use_own(Source::File(path.clone()), window, cx),
            None => toast_problem(t("artwork.no_image"), window, cx),
        }
    }

    pub(super) fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.shows_preview = !self.shows_preview && self.chosen_picture().is_some();
        cx.notify();
    }

    fn primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On a button, Enter belongs to the button.
        if self.focus.is_focused(window) && !self.keeps_current(cx) { self.save(window, cx) } else { cx.propagate() }
    }

    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.own.clone().map(|source| match source {
            Source::Url(url) => ImageChoice::Url(url),
            Source::File(path) => ImageChoice::File(path),
        });
        let image = own.or_else(|| Some(ImageChoice::Url(self.chosen_candidate()?.url.clone())));
        let Some(image) = image.filter(|_| !self.is_saving) else { return };
        if let Some(reason) = self.obstacle(cx) {
            toast_problem(reason, window, cx);
            return;
        }
        let (item, kind) = (self.item, self.kind);
        let question = Question::new(tr("confirm.image", &[("kind", &t(kind_name(self.item, kind)))]));
        let save = move |files, cx: &mut App| backend::set_artwork(item, kind, image.clone(), files, cx);
        let saved = ask(question, save, window, cx);
        // There can be more than one, so the next one can be chosen at once.
        self.finish(saved, "artwork.saved", kind != ArtworkKind::Extrafanart, window, cx);
    }

    pub(super) fn ask_to_remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (item, kind) = (self.item, self.kind);
        let [title, text, button] = if self.current().len() > 1 {
            ["artwork.remove_all_title", "artwork.remove_all_text", "artwork.remove_all"]
        } else {
            ["artwork.remove_title", "artwork.remove_text", "artwork.remove"]
        };
        let question = Question::new(tr(title, &[("kind", &t(kind_name(self.item, kind)))]))
            .about(t(text))
            .button(t(button))
            .always();
        let remove = move |files, cx: &mut App| backend::remove_artwork(item, kind, files, cx);
        let removed = ask(question, remove, window, cx);
        self.finish(removed, "artwork.removed", false, window, cx);
    }

    fn finish(
        &mut self,
        work: Asked<()>,
        done: &'static str,
        then_leaves: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_saving = true;
        cx.notify();
        let kind = t(kind_name(self.item, self.kind));
        cx.spawn_in(window, async move |page, cx| {
            let result = work.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.is_saving = false;
                cx.notify();
                let Some(result) = result else { return };
                match result {
                    Err(error) => {
                        toast_problem(tr("artwork.not_saved", &[("cause", &error_text(&error))]), window, cx);
                        return;
                    }
                    Ok(()) => toast(tr(done, &[("kind", &kind)]), window, cx),
                }
                if then_leaves {
                    page.shows_preview = false;
                    window.dispatch_action(Box::new(Back), cx);
                } else {
                    page.own = None;
                    page.load_owner(cx);
                }
            });
        })
        .detach();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.shows_preview {
            self.toggle_preview(cx);
        } else {
            cx.propagate();
        }
    }

    /// Those that are read, exist, or were asked for.
    fn kinds(&self) -> Vec<ArtworkKind> {
        let Some(owner) = &self.owner else { return vec![self.kind] };
        let mut kinds = owner.kinds.clone();
        let existing = owner.files.iter().filter_map(|file| match file.role {
            FileRole::Artwork(kind) => Some(kind),
            _ => None,
        });
        for kind in existing.chain([self.kind]) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        kinds
    }

    fn crumb(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = cx.entity();
        let mut choices: Vec<Segment> = self
            .kinds()
            .into_iter()
            .map(|kind| {
                let page = page.clone();
                Segment::new(t(kind_name(self.item, kind)), kind == self.kind, move |window, cx| {
                    page.update(cx, |page, cx| page.show_kind(kind, window, cx));
                })
            })
            .collect();
        let is_narrow = window.viewport_size().width < px(1180.);
        let most = if is_narrow { MOST_SEGMENTS - 3 } else { MOST_SEGMENTS };
        let rare = if choices.len() > most { choices.split_off(most - 1) } else { Vec::new() };
        let more = (!rare.is_empty()).then(|| select("more-kinds", t("artwork.more"), rare, cx).into_any_element());
        let kinds = segments("kinds", t("artwork.kind"), choices, cx).into_any_element();
        let own = PushButton::new("own-image", t("artwork.own"))
            .with_icon("image-up")
            .on_click(cx.listener(|_, _, window, cx| own_image::open(&cx.entity(), window, cx)));
        let name = self.owner.as_ref().map_or_else(|| t("common.back").to_owned(), |owner| owner.name.clone());
        crumb_with(name, [kinds].into_iter().chain(more).chain([own.into_any_element()]).collect())
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let kind = offered_as(self.kind);
        match &self.answer {
            Answer::Waiting => empty(t("artwork.waiting"), "", false, Vec::new(), cx).into_any_element(),
            Answer::Failed(trouble) => {
                let (title, text) = trouble.texts_for(is_music(self.item));
                let page = cx.weak_entity();
                let library = self.owner.as_ref().map(|owner| owner.library);
                let way_out = match (trouble, self.item, library) {
                    (
                        Trouble::NoMatch,
                        item @ (ItemRef::Movie(_) | ItemRef::Show(_) | ItemRef::Album(_) | ItemRef::Artist(_)),
                        Some(library),
                    ) => {
                        let route = Route::Match(library, Some([item].into()));
                        let button = PushButton::new("match", t("artwork.match")).with_icon("search").large();
                        let go = move |window: &mut Window, cx: &mut App| {
                            window.dispatch_action(Box::new(Go(route.clone())), cx);
                        };
                        Some(button.on_click(move |_, window, cx| go(window, cx)).into_any_element())
                    }
                    (Trouble::NoMatch, ..) => None,
                    _ => Some(trouble.way_out(move |_, cx| {
                        let _ = page.update(cx, Self::ask_again);
                    })),
                };
                empty(title, &text, false, way_out.into_iter().collect(), cx).into_any_element()
            }
            Answer::Ready(candidates) if !candidates.iter().any(|candidate| candidate.kind == kind) => {
                empty(t("artwork.nothing"), t("artwork.nothing_text"), false, Vec::new(), cx).into_any_element()
            }
            Answer::Ready(_) => self.grid(window, cx).into_any_element(),
        }
    }
}

impl Focusable for ArtworkPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ArtworkPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = theme(cx).colors.selected;
        let content = self.content(window, cx);
        let (kind, chosen) = (self.kind, self.own.is_none().then_some(self.chosen));
        div()
            .debug_selector(move || chosen.map_or("artwork-own".into(), |chosen| format!("artwork-{kind:?}-{chosen}")))
            .focus_area("artwork-page", t(kind_name(self.item, kind)), &self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.step(-1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.step(1, window, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.step_row(false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.step_row(true, window, cx)))
            .on_action(cx.listener(|page, _: &ToggleSelected, _, cx| page.toggle_preview(cx)))
            .on_action(cx.listener(|page, _: &Primary, window, cx| page.primary(window, cx)))
            .on_action(cx.listener(|page, _: &Back, _, cx| page.back(cx)))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover))
            .on_drop(cx.listener(|page, paths: &ExternalPaths, window, cx| page.dropped(paths, window, cx)))
            .child(self.crumb(window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex().flex_col().flex_1().min_w_0().h_full().child(content))
                    .child(self.aside(window, cx)),
            )
            .child(self.bar(cx))
            .children(self.preview(window, cx))
    }
}

/// The same for copies of an extra background under the names of several servers: their number.
fn copy_name(path: &Path) -> &str {
    let name = path.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    let number = &name[name.trim_end_matches(|character: char| character.is_ascii_digit()).len()..];
    if number.is_empty() { name } else { number }
}
