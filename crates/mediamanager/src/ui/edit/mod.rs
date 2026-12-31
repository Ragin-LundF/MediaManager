//! The page around a [`Form`]: loads the item, saves it, and asks before changes get lost. The features of movies and
//! TV say which fields there are and how they are saved.

pub mod fields;

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, px, relative,
};
use mm_app::Files;
use mm_domain::ids::LibraryId;
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockedFields;

use crate::app::actions::{Back, Go};
use crate::app::backend::{code_text, error_text};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::logbook::Logbook;
use crate::app::route::Route;
use crate::ui::confirm::{Asked, Question, ask};
use crate::ui::shell::{GoOn, Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::form::{FieldId, Form, FormEvent, Group, Save, Value};
use crate::ui::widgets::{ask_to_save, counter, crumb, empty, toast, toast_problem};

/// `None` when the user does not want to save after all.
pub type Saving = Asked<Saved>;

#[derive(Default)]
pub struct Saved {
    /// Files that could not be written.
    pub problems: Vec<ItemError>,
    /// Where to go now, if not back.
    pub next: Option<Route>,
}

/// Saves one item after the question what happens to its files. `next` tells where to go then, if not back.
pub fn save_item<T: 'static>(
    name: &str,
    save: impl Fn(Files, &mut App) -> Task<mm_app::Result<mm_app::Saved<T>>> + 'static,
    next: impl FnOnce(&T) -> Option<Route> + 'static,
    window: &Window,
    cx: &App,
) -> Saving {
    let title = if name.is_empty() { t("confirm.save_one").to_owned() } else { tr("confirm.save", &[("name", &name)]) };
    let saving = ask(Question::new(title).can_keep_files(), save, window, cx);
    cx.spawn(async move |_| {
        Some(saving.await?.map(|saved| Saved { next: next(&saved.item), problems: saved.problems }))
    })
}

type Problems = Vec<(FieldId, &'static str)>;
type OnSave =
    Rc<dyn Fn(Vec<(FieldId, Value)>, Option<LockedFields>, &mut Window, &mut App) -> Result<Saving, Problems>>;
pub type Picture = Rc<dyn Fn(f32, &mut Window, &mut App) -> AnyElement>;

pub struct Setup {
    pub library: LibraryId,
    pub groups: Vec<Group>,
    /// `None` shows no locks.
    pub locked: Option<LockedFields>,
    /// What is edited, drawn beside the form as wide as given.
    pub picture: Picture,
    /// Text keys: for unsaved changes, and after saving.
    pub changed: &'static str,
    pub saved: &'static str,
    /// How many titles are saved.
    pub count: usize,
    /// Gets only what was changed. Names the fields it cannot read, or starts to save.
    pub save: OnSave,
}

/// `label` names the page that `Back` leads to. `load` ends with a text for the user when it fails.
pub fn edit_page(
    label: impl Into<SharedString>,
    load: Task<Result<Setup, SharedString>>,
    window: &mut Window,
    cx: &mut App,
) -> Page {
    let label = label.into();
    let view = cx.new(|cx: &mut Context<EditPage>| EditPage {
        label,
        focus: cx.focus_handle(),
        content: Content::Loading,
        state: State::Idle,
        is_done: false,
        then: None,
        work: cx.spawn_in(window, async move |page, cx| {
            let setup = load.await;
            let _ = page.update_in(cx, |page, window, cx| page.show(setup, window, cx));
        }),
        changes_seen: None,
    });
    let guard = view.downgrade();
    Page::new(&view, cx).guarded(move |go_on, window, cx| {
        guard.update(cx, |page, cx| page.may_leave(go_on, window, cx)).unwrap_or(true)
    })
}

struct EditPage {
    label: SharedString,
    focus: FocusHandle,
    content: Content,
    state: State,
    /// Saved or discarded: nothing holds the user here any more.
    is_done: bool,
    /// Where to go after saving, if not back.
    then: Option<GoOn>,
    work: Task<()>,
    changes_seen: Option<Subscription>,
}

enum Content {
    Loading,
    Failed(SharedString),
    Ready(Entity<Form>, Rc<Setup>),
}

#[derive(PartialEq)]
enum State {
    Idle,
    Saving,
    HasProblems,
    Failed(String),
}

impl EditPage {
    fn show(&mut self, setup: Result<Setup, SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.content = match setup {
            Err(text) => Content::Failed(text),
            Ok(mut setup) => {
                let groups = std::mem::take(&mut setup.groups);
                let form = cx.new(|cx| Form::new(groups, setup.locked.clone(), window, cx));
                self.changes_seen = Some(cx.subscribe(&form, |page, _, _: &FormEvent, cx| {
                    if page.state != State::Saving {
                        page.state = State::Idle;
                    }
                    cx.notify();
                }));
                // Unless the user is somewhere else already.
                if self.focus.is_focused(window) {
                    form.update(cx, |form, cx| form.focus_first(window, cx));
                }
                Content::Ready(form, Rc::new(setup))
            }
        };
        cx.notify();
    }

    fn may_leave(&mut self, go_on: GoOn, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Content::Ready(form, _) = &self.content else { return true };
        if self.is_done || !form.read(cx).is_changed(cx) {
            return true;
        }
        if self.state == State::Saving {
            self.then = Some(go_on);
            return false;
        }
        let page = cx.entity();
        let (saving, discarding) = (page.clone(), page);
        let after_saving = go_on.clone();
        ask_to_save(
            move |window, cx| {
                saving.update(cx, |page, cx| {
                    page.then = Some(after_saving.clone());
                    page.save(window, cx);
                });
            },
            move |window, cx| {
                discarding.update(cx, |page, _| page.is_done = true);
                go_on(window, cx);
            },
            window,
            cx,
        );
        false
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Ready(form, setup) = &self.content else { return };
        let (form, setup) = (form.clone(), Rc::clone(setup));
        let can_save = form.read(cx).is_changed(cx) && self.state != State::Saving;
        if !can_save || commands::no_changes(setup.library, cx).is_some() {
            self.then = None;
            return;
        }
        let (changes, locked) = (form.read(cx).changes(cx), form.read(cx).locked().cloned());
        let saving = match (setup.save)(changes, locked, window, cx) {
            Ok(saving) => {
                form.update(cx, |form, cx| form.set_problems(&[], cx));
                self.state = State::Saving;
                saving
            }
            Err(problems) => {
                form.update(cx, |form, cx| {
                    form.set_problems(&problems, cx);
                    form.focus_problem(window, cx);
                });
                self.state = State::HasProblems;
                self.then = None;
                cx.notify();
                return;
            }
        };
        self.work = cx.spawn_in(window, async move |page, cx| {
            let result = saving.await;
            let _ = page.update_in(cx, |page, window, cx| page.saved(result, setup.saved, window, cx));
        });
        cx.notify();
    }

    fn saved(
        &mut self,
        result: Option<mm_app::Result<Saved>>,
        text: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let then = self.then.take();
        let Some(result) = result else {
            self.state = State::Idle;
            return;
        };
        match result {
            Err(error) => {
                let text = error_text(&error);
                Logbook::note(text.clone(), true, cx);
                self.state = State::Failed(text);
            }
            Ok(Saved { problems, next }) => {
                self.is_done = true;
                match problems.first() {
                    None => toast(t(text), window, cx),
                    Some(first) => {
                        let values: [(&str, &dyn std::fmt::Display); 2] =
                            [("n", &problems.len()), ("cause", &code_text(first.code))];
                        toast_problem(tr("form.saved_without_files", &values), window, cx);
                    }
                }
                // Deferred: both ask this page whether it may go.
                match (then, next) {
                    (Some(go_on), _) => window.defer(cx, move |window, cx| go_on(window, cx)),
                    (None, Some(route)) => window.dispatch_action(Box::new(Go(route)), cx),
                    (None, None) => window.dispatch_action(Box::new(Back), cx),
                }
            }
        }
    }

    fn body(form: &Entity<Form>, setup: &Setup, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let is_wide = window.viewport_size().width >= px(WIDE);
        let width = if is_wide { 260. } else { 160. };
        let locks = setup.locked.is_some().then(|| {
            let all = form.read(cx).locked().is_some_and(|locked| locked.all);
            let form = form.clone();
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(10.))
                .mt(px(18.))
                .child(
                    div()
                        .text_size(theme.text.small)
                        .line_height(relative(1.45))
                        .text_color(theme.colors.text_muted)
                        .child(t("form.about_locks")),
                )
                .child(
                    PushButton::new("lock-all", if all { t("form.unlock_all") } else { t("form.lock_all") })
                        .with_icon(if all { "lock-open" } else { "lock" })
                        .on_click(move |_, _, cx| form.update(cx, |form, cx| form.lock_all(!all, cx))),
                )
        });
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .gap(px(if is_wide { 32. } else { 12. }))
            .px(px(if is_wide { 32. } else { 20. }))
            .child(div().flex_1().min_w_0().max_w(px(736.)).h_full().child(form.clone()))
            .child(
                div()
                    .id("beside-form")
                    .flex_none()
                    // Room for the shadow of the picture.
                    .w(px(width + 24.))
                    .px(px(12.))
                    .h_full()
                    .pt(px(8.))
                    .overflow_y_scroll()
                    .child((setup.picture)(width, window, cx))
                    .children(locks),
            )
            .into_any_element()
    }

    fn bar(&self, form: &Entity<Form>, setup: &Setup, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_changed = form.read(cx).is_changed(cx);
        let text = match &self.state {
            State::Saving => t("form.saving"),
            State::HasProblems => t("form.has_problems"),
            State::Failed(cause) => cause,
            State::Idle if form.read(cx).has_problems() => t("form.has_problems"),
            State::Idle if is_changed => t(setup.changed),
            State::Idle => t("form.unchanged"),
        };
        let cancel = PushButton::new("cancel", t("common.cancel"))
            .quiet()
            .key("esc")
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
        let label = match setup.count {
            1 => t("common.save").to_owned(),
            count => tr("form.save_titles", &[("n", &number(count))]),
        };
        let save = PushButton::new("save", label)
            .primary()
            .large()
            .key("⌘S")
            .disabled(!is_changed || self.state == State::Saving)
            .hint(commands::no_changes(setup.library, cx))
            .on_click(cx.listener(|page, _, window, cx| page.save(window, cx)));
        counter(text, vec![cancel.into_any_element(), save.into_any_element()], cx)
    }
}

impl Focusable for EditPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EditPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.content {
            // Over within a blink; a text would only flicker.
            Content::Loading => None,
            Content::Failed(text) => Some(div().flex_1().child(empty(t("form.unreadable"), text, false, vec![], cx))),
            Content::Ready(form, setup) => {
                let (form, setup) = (form.clone(), Rc::clone(setup));
                let body = Self::body(&form, &setup, window, cx);
                let bar = self.bar(&form, &setup, cx);
                Some(div().flex().flex_col().flex_1().min_h_0().child(body).child(bar))
            }
        };
        div()
            .key_context("EditPage")
            .focus_area("edit-page", self.label.clone(), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|page, _: &Save, window, cx| page.save(window, cx)))
            .child(crumb(self.label.clone()))
            .map(|page| page.children(content))
    }
}
