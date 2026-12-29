use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div,
};
use mm_app::{Files, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::LibraryKind;
use mm_domain::rows::AttentionFlag;
use mm_domain::scraped::SearchResult;

use super::answers::{Answer, Found};
use super::flight::{Flight, Places, note};
use super::queue::{Fate, Queue};
use super::saving::{Saving, ask_to_undo};
use super::trouble::Trouble;
use super::{FocusSearch, LeaveSearch, MatchAll, NoTitle, Skip, Take, UndoLast, options};
use crate::app::actions::{Back, CloseWindow, MoveLeft, MoveRight, Play, Primary, Quit};
use crate::app::backend::online::{self, Source};
use crate::app::backend::{self, Backend, FileFacts, error_text};
use crate::app::commands::{self, Command, WithFiles};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::{Gap, Title};
use crate::ui::confirm::{Question, choose};
use crate::ui::settings;
use crate::ui::widgets::media::open_file;
use crate::ui::widgets::toast_problem;

pub struct MatchPage {
    pub(super) library: LibraryId,
    wanted: Option<Arc<[ItemRef]>>,
    /// What the queue was made of or compared with last. `None` until the library is loaded.
    pub(super) titles: Option<Vec<Arc<[Title]>>>,
    pub(super) queue: Queue,
    pub(super) found: HashMap<usize, Found>,
    pub(super) facts: HashMap<usize, FileFacts>,
    /// The suggestion that Enter takes, and the one under the mouse.
    pub(super) chosen: usize,
    pub(super) hovered: Option<usize>,
    pub(super) search: Entity<InputState>,
    pub(super) saving: Saving,
    pub(super) options: ScrapeOptions,
    /// A question about files is open, or about to be.
    is_asking: bool,
    pub(super) places: Places,
    pub(super) flight: Option<Flight>,
    pub(super) flights: usize,
    focus: FocusHandle,
    _subscriptions: [Subscription; 5],
}

impl MatchPage {
    pub fn new(
        library: LibraryId,
        wanted: Option<Arc<[ItemRef]>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("match.search_for")));
        let subscriptions = [
            cx.observe_global_in::<LibraryData>(window, Self::data_changed),
            cx.subscribe_in(&search, window, |page, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    page.search(window, cx);
                }
            }),
            // Back from the settings, or online again.
            cx.observe_window_activation(window, |page, window, cx| {
                if window.is_window_active() && matches!(page.trouble(), Some(Trouble::Key | Trouble::Offline)) {
                    page.ask_again(cx);
                }
            }),
            cx.on_release(Self::let_go),
            cx.on_app_quit(|page, cx| {
                page.flush(cx);
                std::future::ready(())
            }),
        ];
        let mut page = Self {
            library,
            wanted,
            titles: None,
            queue: Queue::default(),
            found: HashMap::new(),
            facts: HashMap::new(),
            chosen: 0,
            hovered: None,
            search,
            saving: Saving::new(window),
            options: ScrapeOptions::default(),
            is_asking: false,
            places: Places::default(),
            flight: None,
            flights: 0,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.data_changed(window, cx);
        page
    }

    fn data_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let data = LibraryData::global(cx);
        let Some(main) = data.shelf(self.library) else { return };
        // The albums first: they tell who their artists are.
        let shelves = std::iter::once(main).chain(data.artists(self.library));
        let titles: Vec<_> = shelves.map(|shelf| Arc::clone(&shelf.titles)).collect();
        let is_same = |old: &Vec<Arc<[Title]>>| old.iter().zip(&titles).all(|(old, new)| Arc::ptr_eq(old, new));
        match self.titles.replace(titles.clone()) {
            None => self.fill(&titles, window, cx),
            Some(old) if old.len() != titles.len() || !is_same(&old) => self.compare(&titles, window, cx),
            Some(_) => {}
        }
    }

    fn fill(&mut self, titles: &[Arc<[Title]>], window: &mut Window, cx: &mut Context<Self>) {
        let titles = titles.iter().flat_map(|titles| titles.iter()).filter(|title| !title.is_nobody());
        self.queue = match &self.wanted {
            None => Queue::new(titles.filter(|title| title.has(Gap::Match)).cloned()),
            Some(wanted) => {
                let known: HashMap<ItemRef, &Title> = titles.map(|title| (title.item(), title)).collect();
                Queue::new(wanted.iter().filter_map(|item| known.get(item).copied().cloned()))
            }
        };
        self.prefetch(cx);
        self.name_search(window, cx);
        // What nobody has tried yet mostly needs no questions.
        let is_untried = |title: &Title| !title.attention().contains(&AttentionFlag::NeedsReview);
        let has_untried = self.queue.open().any(|entry| is_untried(&entry.title));
        if self.queue.len() > 1 && has_untried && self.obstacle(cx).is_none() && Backend::app(cx).is_some() {
            self.open_options(window, cx);
        }
    }

    /// Titles that a job matched meanwhile need no decision.
    fn compare(&mut self, titles: &[Arc<[Title]>], window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.queue.entries().filter(|(_, entry)| entry.was_unknown && entry.fate == Fate::Open);
        let waiting: HashMap<ItemRef, usize> = entries.map(|(index, entry)| (entry.title.item(), index)).collect();
        for title in titles.iter().flat_map(|titles| titles.iter()).filter(|title| !title.has(Gap::Match)) {
            let Some(index) = waiting.get(&title.item()) else { continue };
            let is_shown = self.queue.current() == Some(*index);
            if is_shown && !matches!(self.answer(), Some(Answer::Ready(_))) {
                self.queue.leave_matched(title.clone());
                self.next(window, cx);
            } else {
                self.queue.matched(*index, Some(title.clone()));
            }
        }
    }

    /// Opened for one title: afterwards it leads back there.
    pub(super) fn is_single(&self) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| wanted.len() == 1)
    }

    pub(super) fn is_music(&self, cx: &App) -> bool {
        LibraryData::global(cx).library(self.library).is_some_and(|library| library.kind == LibraryKind::Music)
    }

    /// The first text for an album, the second for an artist, else the last.
    pub(super) fn text_of<'a>(&self, [album, artist, other]: [&'a str; 3]) -> &'a str {
        match self.queue.current().map(|index| self.queue.entry(index).title.item()) {
            Some(ItemRef::Album(_)) => album,
            Some(ItemRef::Artist(_)) => artist,
            _ => other,
        }
    }

    /// Whether the current file is one.
    pub(super) fn is_show(&self) -> bool {
        self.queue.current().is_some_and(|index| self.queue.entry(index).title.item().is_of_show())
    }

    pub(super) fn has_movies(&self) -> bool {
        self.queue.entries().any(|(_, entry)| !entry.title.item().is_of_show())
    }

    /// Why nothing can be saved now. The demo only pretends.
    pub(super) fn obstacle(&self, cx: &App) -> Option<&'static str> {
        Backend::app(cx).and_then(|_| commands::no_changes(self.library, cx))
    }

    /// Shows the current file after it changed.
    pub(super) fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_single() && self.queue.current().is_none() {
            window.dispatch_action(Box::new(Back), cx);
        }
        self.chosen = 0;
        self.hovered = None;
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.name_search(window, cx);
        self.prefetch(cx);
        self.focus_page(window, cx);
        cx.notify();
    }

    /// Says in the search field what can be searched for.
    fn name_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        let text = t(self.text_of(["match.search_album", "match.search_artist", "match.search_for"]));
        self.search.update(cx, |input, cx| input.set_placeholder(text, window, cx));
    }

    pub(super) fn focus_page(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    pub(super) fn take(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = self.results().get(place).cloned() else { return };
        if let Some(reason) = self.obstacle(cx) {
            toast_problem(reason, window, cx);
            return;
        }
        let Some(index) = self.queue.current() else { return };
        // Music changes in the app only.
        if self.is_music(cx) || !commands::asks_before_writing(cx) {
            let files = if self.is_music(cx) { Files::AppOnly } else { Files::Write };
            self.taken(index, place, result, files, window, cx);
            return;
        }
        // Its last decision is still being taken back; the preview would show a state that is gone in a moment.
        if self.saving.is_busy(index) || self.is_asking {
            return;
        }
        self.is_asking = true;
        let (item, id, options) = (self.queue.entry(index).title.item(), result.id.clone(), self.options.clone());
        let question = Question::new(tr("confirm.match", &[("name", &result.title)])).can_keep_files();
        let look = move |files, cx: &mut App| backend::preview_match(item, id.clone(), options.clone(), files, cx);
        let answer = choose(question, look, window, cx);
        cx.spawn_in(window, async move |page, cx| {
            let answer = answer.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.is_asking = false;
                match answer {
                    Some(Err(error)) => toast_problem(error_text(&error), window, cx),
                    Some(Ok(files)) if page.queue.current() == Some(index) => {
                        page.taken(index, place, result, files, window, cx);
                    }
                    // Not wanted, or a job matched it meanwhile.
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Goes on to the next file; this one is saved in a moment.
    fn taken(
        &mut self,
        index: usize,
        place: usize,
        result: SearchResult,
        files: Files,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picture = result.poster_url.as_ref().map(|url| online::picture(Source::Url(url.clone())));
        self.queue.decide(Fate::Taken(Box::new(result)));
        self.take_off(index, place, picture, cx);
        self.saving.allow(index, files);
        self.hold(index, cx);
        self.next(window, cx);
    }

    pub(super) fn skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.queue.decide(Fate::Skipped);
        self.next(window, cx);
    }

    pub(super) fn no_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Audio files are always music.
        if self.is_music(cx) {
            return;
        }
        if let Some(index) = self.queue.decide(Fate::Dismissed) {
            self.hold(index, cx);
        }
        self.next(window, cx);
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.queue.last_decided() else { return };
        if !commands::asks_before_writing(cx) {
            self.undo_now(Files::Write, window, cx);
            return;
        }
        // Until it is saved nothing has happened.
        if self.is_music(cx) || self.saving.holds(index) || !self.saving.is_match(index) {
            self.undo_now(Files::AppOnly, window, cx);
            return;
        }
        if self.saving.is_busy(index) {
            self.saving.undo_afterwards(index);
            return;
        }
        if std::mem::replace(&mut self.is_asking, true) {
            return;
        }
        let title = &self.queue.entry(index).title;
        let answer = ask_to_undo(title.item(), title.name(), window, cx);
        cx.spawn_in(window, async move |page, cx| {
            let answer = answer.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.is_asking = false;
                match answer {
                    Some(Ok(files)) if page.queue.last_decided() == Some(index) => page.undo_now(files, window, cx),
                    Some(Err(error)) => toast_problem(error_text(&error), window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn undo_now(&mut self, files: Files, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, fate)) = self.queue.undo() else { return };
        self.flight = None;
        if !self.saving.release(index) && fate != Fate::Skipped {
            self.saving.allow(index, files);
            self.save(index, cx);
        }
        self.next(window, cx);
    }

    fn primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On a button, Enter belongs to the button.
        if !self.focus.is_focused(window) {
            cx.propagate();
        } else if self.queue.current().is_none() {
            window.dispatch_action(Box::new(Back), cx);
        } else {
            match self.trouble() {
                Some(Trouble::Key) => settings::open(cx),
                Some(_) => self.ask_again(cx),
                None => self.take(self.chosen, window, cx),
            }
        }
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        // First back to the suggestions, then away.
        let current = self.queue.current();
        match current.filter(|index| self.found.get(index).is_some_and(|found| found.is_own_search)) {
            Some(index) => {
                self.found.remove(&index);
                self.chosen = 0;
                self.prefetch(cx);
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    fn choose(&mut self, step: isize, cx: &mut Context<Self>) {
        let last = self.results().len().saturating_sub(1);
        self.chosen = self.chosen.saturating_add_signed(step).min(last);
        self.hovered = None;
        cx.notify();
    }

    fn play(&self, window: &mut Window, cx: &mut Context<Self>) {
        let video = self.queue.current().and_then(|index| self.facts.get(&index)?.video.as_ref());
        match video {
            Some(video) => open_file(video, true, window, cx),
            None => toast_problem(t("movie.no_video"), window, cx),
        }
    }

    pub(super) fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.open().next().is_some() {
            let page = cx.entity();
            window.defer(cx, move |window, cx| options::open(&page, window, cx));
        }
    }

    /// Lets a job match everything that is open.
    pub(super) fn match_all(
        &mut self,
        options: ScrapeOptions,
        with_files: WithFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush(cx);
        let items = self.queue.open().map(|entry| entry.title.item()).collect();
        commands::run(Command::Match(self.library, items, options.clone(), with_files), window, cx);
        self.options = options;
        // Titles that have a match only get fresh data: nothing to decide.
        let known: Vec<(usize, Title)> = self
            .queue
            .entries()
            .filter(|(_, entry)| !entry.was_unknown && entry.fate == Fate::Open)
            .map(|(index, entry)| (index, entry.title.clone()))
            .collect();
        for (index, title) in known {
            if self.queue.current() == Some(index) {
                self.queue.leave_matched(title);
            } else {
                self.queue.matched(index, None);
            }
        }
        self.next(window, cx);
    }
}

impl Focusable for MatchPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MatchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.queue.current().is_some();
        let content = if is_open { self.desk(window, cx).into_any_element() } else { self.done(cx).into_any_element() };
        let current = self.queue.current();
        div()
            .debug_selector(move || current.map_or("match-done".into(), |index| format!("match-at-{index}")))
            .key_context("Match")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|page, action: &Take, window, cx| page.take(action.0, window, cx)))
            .on_action(cx.listener(|page, _: &Skip, window, cx| page.skip(window, cx)))
            .on_action(cx.listener(|page, _: &NoTitle, window, cx| page.no_title(window, cx)))
            .on_action(cx.listener(|page, _: &UndoLast, window, cx| page.undo(window, cx)))
            .on_action(cx.listener(|page, _: &MatchAll, window, cx| page.open_options(window, cx)))
            .on_action(cx.listener(|page, _: &Play, window, cx| page.play(window, cx)))
            .on_action(cx.listener(|page, _: &Primary, window, cx| page.primary(window, cx)))
            .on_action(cx.listener(|page, _: &Back, _, cx| page.back(cx)))
            .on_action(cx.listener(|page, _: &MoveLeft, _, cx| page.choose(-1, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, _, cx| page.choose(1, cx)))
            .on_action(cx.listener(|page, _: &FocusSearch, window, cx| {
                page.search.update(cx, |input, cx| input.focus(window, cx));
            }))
            .on_action(cx.listener(|page, _: &LeaveSearch, window, cx| page.focus_page(window, cx)))
            .on_action(cx.listener(|page, action: &Quit, window, cx| page.leave_by(action, window, cx)))
            .on_action(cx.listener(|page, action: &CloseWindow, window, cx| page.leave_by(action, window, cx)))
            .child(note(&self.places.page))
            .child(self.crumb(cx))
            .child(content)
            .children((self.queue.len() > 1).then(|| self.shelf(window, cx)))
            .children(is_open.then(|| self.bar(cx)))
            .children(self.flying(window, cx))
    }
}
