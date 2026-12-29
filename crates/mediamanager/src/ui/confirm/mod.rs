//! The question before files in media folders change. Everything that writes goes through here: [`ask`] shows what a
//! call would do and then does it, [`ask_plainly`] is for work whose files are not known yet or were shown already.

mod diff;
mod parts;
mod view;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, AppContext as _, AsyncWindowContext, Entity, SharedString, Task, Window};
use mm_app::{Error, Files, Result, WritePreview};

use crate::app::demo;
use crate::app::i18n::{number, t, tr};
use crate::app::settings_model::SettingsModel;
pub use parts::{bar, kind_color, kind_name};
use view::{Confirm, Phase};

/// A preview that is ready within this time comes without a sign of waiting.
const SOON: Duration = Duration::from_millis(300);

const DEMO_TITLES: usize = 400;

/// What came of it. `None` when the user does not want it.
pub type Asked<T> = Task<Option<Result<T>>>;

#[derive(Debug, Clone, Default)]
#[expect(clippy::struct_excessive_bools, reason = "independent switches")]
pub struct Question {
    title: SharedString,
    text: Option<SharedString>,
    button: Option<SharedString>,
    count: usize,
    can_keep_files: bool,
    is_always_asked: bool,
    is_dangerous: bool,
    may_lose_files: bool,
}

impl Question {
    /// The title for one or `count` titles.
    pub fn about_titles(one: &'static str, many: &'static str, count: usize) -> Self {
        Self::new(if count == 1 { t(one).to_owned() } else { tr(many, &[("n", &number(count))]) })
    }

    /// The title says what happens.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Files can go to the trash or be replaced. A list of files says so by itself.
    pub fn may_lose_files(mut self, may_lose: bool) -> Self {
        self.may_lose_files = may_lose;
        self
    }

    /// Names the main button where "Write 3 files" does not say what happens.
    pub fn button(mut self, text: impl Into<SharedString>) -> Self {
        self.button = Some(text.into());
        self
    }

    /// How many items the preview goes through, if that can take a while.
    pub fn of(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// Offers to change the library of the app and leave the files alone.
    pub fn can_keep_files(mut self) -> Self {
        self.can_keep_files = true;
        self
    }

    /// Also when the user does not want to be asked before files change, or when none does.
    pub fn always(mut self) -> Self {
        self.is_always_asked = true;
        self
    }

    /// The files are gone from their folders afterwards.
    pub fn dangerous(mut self) -> Self {
        self.is_dangerous = true;
        self
    }

    fn is_asked(&self, cx: &App) -> bool {
        self.is_always_asked || cx.global::<SettingsModel>().0.ask_before_writing
    }
}

/// What happened while the question was open. The first answer counts.
enum News {
    Previewed(Result<()>),
    Answered(Option<Choice>),
}

#[derive(Clone, Copy)]
enum Choice {
    Write,
    AppOnly,
}

/// Ends the preview when nobody waits for it any more.
struct Wanted(WritePreview);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Runs `work` as a preview, shows what it does to files, and runs it as the user wants. Work that changes no file is
/// done at once. When something changed since the preview, nothing is written and the new preview is shown.
///
/// Dropping the task closes nothing, but nothing happens any more either.
pub fn ask<T: 'static>(
    question: Question,
    work: impl Fn(Files, &mut App) -> Task<Result<T>> + 'static,
    window: &Window,
    cx: &App,
) -> Asked<T> {
    window.spawn(cx, async move |cx| {
        let mut preview = WritePreview::default();
        let mut has_changed = false;
        loop {
            let look = |files, cx: &mut App| {
                let previewed = work(files, cx);
                cx.spawn(async move |_| previewed.await.map(|_| ()))
            };
            let files = match choose_from(&question, &preview, has_changed, look, cx).await? {
                Ok(files) => files,
                Err(error) => return Some(Err(error)),
            };
            // Without a preview there is nothing to compare again: `work` itself says that it does not fit any more.
            let is_shown = matches!(files, Files::Shown(_));
            let done = cx.update(|_, cx| work(files, cx)).ok()?.await;
            if !is_shown || !matches!(done, Err(Error::FilesChanged)) {
                return Some(done);
            }
            preview = preview.again();
            has_changed = true;
        }
    })
}

/// Only the question of [`ask`], for work that is done later. `look` makes the preview.
pub fn choose(
    question: Question,
    look: impl Fn(Files, &mut App) -> Task<Result<()>> + 'static,
    window: &Window,
    cx: &App,
) -> Asked<Files> {
    window.spawn(cx, async move |cx| choose_from(&question, &WritePreview::default(), false, look, cx).await)
}

async fn choose_from(
    question: &Question,
    preview: &WritePreview,
    has_changed: bool,
    look: impl Fn(Files, &mut App) -> Task<Result<()>>,
    cx: &mut AsyncWindowContext,
) -> Option<Result<Files>> {
    if !cx.update(|_, cx| question.is_asked(cx)).ok()? {
        return Some(Ok(Files::Write));
    }
    let _wanted = Wanted(preview.clone());
    let (sender, news) = async_channel::unbounded();
    let looking = cx.update(|_, cx| look(Files::Preview(preview.clone()), cx)).ok()?;
    let previewed = sender.clone();
    let _looking = cx.spawn(async move |_| {
        let _ = previewed.try_send(News::Previewed(looking.await));
    });
    let view = cx.update(|_, cx| {
        let phase = Phase::Looking;
        cx.new(|cx| Confirm::new(question.clone(), Some(preview.clone()), has_changed, phase, cx))
    });
    let dialog = Dialog { view: view.ok()?, sender, is_open: Rc::default() };
    let late = dialog.clone();
    let mut waiting = Some(cx.spawn(async move |cx| {
        cx.background_executor().timer(SOON).await;
        let _ = cx.update(|window, cx| late.open(window, cx));
    }));
    loop {
        match news.recv().await.ok()? {
            News::Previewed(result) => {
                waiting.take();
                let is_done = result.is_err() || (preview.is_empty() && !question.is_always_asked);
                if is_done {
                    cx.update(|window, cx| dialog.close(window, cx)).ok()?;
                    return Some(result.map(|()| Files::Shown(preview.clone())));
                }
                cx.update(|window, cx| {
                    dialog.view.update(cx, Confirm::show);
                    dialog.open(window, cx);
                })
                .ok()?;
            }
            News::Answered(None) => return None,
            News::Answered(Some(Choice::Write)) => return Some(Ok(Files::Shown(preview.clone()))),
            News::Answered(Some(Choice::AppOnly)) => return Some(Ok(Files::AppOnly)),
        }
    }
}

/// Asks without a list of files. `None` when the user does not want it.
pub fn ask_plainly(question: Question, window: &mut Window, cx: &mut App) -> Task<Option<Files>> {
    if !question.is_asked(cx) {
        return Task::ready(Some(Files::Write));
    }
    let (sender, news) = async_channel::unbounded();
    let view = cx.new(|cx| Confirm::new(question, None, false, Phase::Ready, cx));
    Dialog { view, sender, is_open: Rc::default() }.open(window, cx);
    cx.spawn(async move |_| match news.recv().await {
        Ok(News::Answered(Some(Choice::Write))) => Some(Files::Write),
        Ok(News::Answered(Some(Choice::AppOnly))) => Some(Files::AppOnly),
        _ => None,
    })
}

/// The question for many invented titles, for `open=confirm` of the demo.
pub fn open_demo(window: &Window, cx: &App) {
    let question = Question::new(tr("confirm.save_many", &[("n", &number(DEMO_TITLES))])).can_keep_files();
    let look = |files, cx: &mut App| {
        if let Files::Preview(preview) = files {
            demo::confirm::many(demo::MOVIES, DEMO_TITLES, &preview, cx);
        }
        Task::ready(Ok(()))
    };
    choose(question, look, window, cx).detach();
}

#[derive(Clone)]
struct Dialog {
    view: Entity<Confirm>,
    sender: Sender<News>,
    is_open: Rc<Cell<bool>>,
}

impl Dialog {
    fn answer(&self, choice: Option<Choice>) {
        let _ = self.sender.try_send(News::Answered(choice));
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if self.is_open.replace(false) {
            window.close_dialog(cx);
        }
    }

    fn open(&self, window: &mut Window, cx: &mut App) {
        if self.is_open.replace(true) {
            return;
        }
        let this = self.clone();
        let is_first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            // Of the dialog itself: Enter writes, instead of pressing the first button.
            if is_first.replace(false) {
                this.view.read(cx).focus.clone().focus(window, cx);
            }
            view::dress(dialog, &this, cx)
        });
    }
}
