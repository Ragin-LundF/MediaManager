//! Another order for the episodes of a show, with what that does to its files.

use std::cell::Cell;
use std::ops::Range;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Task, UniformListScrollHandle, Window, div, px, relative, uniform_list,
};
use mm_app::{EpisodeChanges, Error, FileEpisodes, Files, NumberedTitle, OrderChoice, WritePreview};
use mm_domain::ids::{LibraryId, ShowId};
use mm_domain::tv::{AlternativeOrder, EpisodeOrder, OrderKind};

use super::super::{code, season_name};
use super::tell;
use crate::app::backend;
use crate::app::commands;
use crate::app::edit_values::provider_name;
use crate::app::i18n::{number, t, tr};
use crate::ui::confirm::{Question, ask};
use crate::ui::scrape::trouble::Trouble;
use crate::ui::theme::theme;
use crate::ui::widgets::choices;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, Segment, segments, select};

const ROW: f32 = 46.;
const MOST_ROWS: usize = 7;
const USUAL: [(EpisodeOrder, &str); 3] = [
    (EpisodeOrder::Aired, "tv.order_aired"),
    (EpisodeOrder::Dvd, "tv.order_dvd"),
    (EpisodeOrder::Absolute, "tv.order_absolute"),
];

enum Look {
    /// It is the order the show has.
    Nothing,
    Looking,
    Ready(EpisodeChanges),
    Failed(Trouble),
}

struct Order {
    library: LibraryId,
    show: ShowId,
    name: String,
    is_matched: bool,
    current: OrderChoice,
    chosen: OrderChoice,
    /// What the source has besides the usual ones; `None` while it is asked.
    offered: Option<Result<Vec<AlternativeOrder>, Trouble>>,
    look: Look,
    /// The changes the user agreed to are not the ones that would be made now.
    has_changed: bool,
    /// Remembers what the source said about the chosen order.
    preview: WritePreview,
    asking: Task<()>,
    looking: Task<()>,
    scroll: UniformListScrollHandle,
    /// Of the dialog itself: Enter confirms, instead of pressing the first button.
    focus: FocusHandle,
}

pub fn open(library: LibraryId, show: ShowId, window: &Window, cx: &mut App) {
    let detail = backend::show(show, cx);
    window
        .spawn(cx, async move |cx| {
            let Ok(Some(detail)) = detail.await else { return };
            let show = detail.show;
            let _ = cx.update(|window, cx| {
                let view = cx.new(|cx| {
                    let current =
                        OrderChoice { order: show.order, alternative: show.alternative.clone(), keeps_episodes: false };
                    let mut order = Order {
                        library,
                        show: show.id,
                        name: show.metadata.title,
                        is_matched: !show.metadata.ids.is_empty(),
                        chosen: current.clone(),
                        current,
                        offered: None,
                        look: Look::Nothing,
                        has_changed: false,
                        preview: WritePreview::default(),
                        asking: Task::ready(()),
                        looking: Task::ready(()),
                        scroll: UniformListScrollHandle::new(),
                        focus: cx.focus_handle(),
                    };
                    order.ask(cx);
                    order
                });
                show_dialog(&view, window, cx);
            });
        })
        .detach();
}

fn show_dialog(view: &Entity<Order>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let (view, title) = (view.clone(), tr("order.title", &[("name", &view.read(cx).name)]));
    let is_first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if is_first.replace(false) {
            view.read(cx).focus.clone().focus(window, cx);
        }
        let (on_enter, on_click, content) = (view.clone(), view.clone(), view.clone());
        let obstacle = view.read(cx).obstacle(cx);
        let buttons = choices()
            .child(PushButton::new("cancel", t("common.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(PushButton::new("use-order", t("order.do")).primary().hint(obstacle).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    save(&on_click, window, cx);
                },
            ));
        dialog
            .w(px(720.))
            .rounded(theme(cx).radius_panel)
            .title(title.clone())
            .footer(buttons)
            .on_ok(move |_, window, cx| {
                let is_free = on_enter.read(cx).obstacle(cx).is_none();
                if is_free {
                    save(&on_enter, window, cx);
                }
                is_free
            })
            .content(move |body: DialogContent, _, _| body.child(content.clone()))
    });
}

/// Does what the dialog shows. When that is not what would happen now, the dialog comes back with the new list.
fn save(view: &Entity<Order>, window: &mut Window, cx: &mut App) {
    let order = view.read(cx);
    let Look::Ready(shown) = &order.look else { return };
    let (show, shown, choice) = (order.show, shown.clone(), order.chosen.clone());
    let work =
        move |files, cx: &mut App| backend::set_episode_order(show, Some(shown.clone()), choice.clone(), files, cx);
    let answer = ask(Question::new(t("order.ask")).can_keep_files(), work, window, cx);
    let view = view.clone();
    window
        .spawn(cx, async move |cx| {
            let Some(answer) = answer.await else { return };
            let _ = cx.update(|window, cx| {
                if !matches!(answer, Err(Error::FilesChanged)) {
                    return tell("order.done", &answer, cx);
                }
                view.update(cx, |view, cx| {
                    view.has_changed = true;
                    // The old one belongs to the dialog that is still closing.
                    view.focus = cx.focus_handle();
                    view.preview = WritePreview::default();
                    view.look(cx);
                });
                show_dialog(&view, window, cx);
            });
        })
        .detach();
}

impl Order {
    /// Why the chosen order cannot be used now.
    fn obstacle(&self, cx: &App) -> Option<&'static str> {
        commands::no_changes(self.library, cx).or(match self.look {
            Look::Ready(_) => None,
            Look::Nothing => Some(t("order.is_current")),
            Look::Looking => Some(t("order.looking")),
            Look::Failed(_) => Some(t("order.failed")),
        })
    }

    /// Asks the source for its orders.
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.offered = None;
        let orders = backend::episode_orders(self.show, cx);
        self.asking = cx.spawn(async move |view, cx| {
            let orders = orders.await;
            let _ = view.update(cx, |view, cx| {
                view.offered = Some(orders.map_err(Trouble::from));
                cx.notify();
            });
        });
        cx.notify();
    }

    fn choose(&mut self, order: EpisodeOrder, alternative: Option<AlternativeOrder>, cx: &mut Context<Self>) {
        self.chosen = OrderChoice { order, alternative, ..self.chosen };
        self.has_changed = false;
        self.preview = WritePreview::default();
        self.look(cx);
    }

    fn keep_episodes(&mut self, keeps: bool, cx: &mut Context<Self>) {
        self.chosen.keeps_episodes = keeps;
        self.has_changed = false;
        self.preview = self.preview.again();
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.is_current(&self.chosen) {
            self.look = Look::Nothing;
            self.looking = Task::ready(());
            return;
        }
        self.look = Look::Looking;
        let changes =
            backend::set_episode_order(self.show, None, self.chosen.clone(), Files::Preview(self.preview.clone()), cx);
        self.looking = cx.spawn(async move |view, cx| {
            let changes = changes.await;
            let _ = view.update(cx, |view, cx| {
                view.look = changes.map_or_else(|error| Look::Failed(error.into()), Look::Ready);
                cx.notify();
            });
        });
    }

    fn is_current(&self, choice: &OrderChoice) -> bool {
        (choice.order, &choice.alternative) == (self.current.order, &self.current.alternative)
    }

    fn orders(&self, cx: &mut Context<Self>) -> Vec<Segment> {
        let view = cx.entity();
        let entry = |label: String, order: EpisodeOrder, alternative: Option<AlternativeOrder>| {
            let is_chosen = (order, &alternative) == (self.chosen.order, &self.chosen.alternative);
            let view = view.clone();
            Segment::new(label, is_chosen, move |_, cx| {
                view.update(cx, |view, cx| view.choose(order, alternative.clone(), cx));
            })
        };
        let mut orders: Vec<Segment> =
            USUAL.iter().map(|(order, name)| entry(t(name).to_owned(), *order, None)).collect();
        let offered = self.offered.iter().flatten().flatten();
        // The current one, also while the source does not answer.
        let current = self.current.alternative.iter().filter(|current| offered.clone().all(|known| known != *current));
        orders.extend(
            current
                .chain(offered.clone())
                .map(|order| entry(order_name(order), EpisodeOrder::Alternative, Some(order.clone()))),
        );
        orders
    }

    fn told(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = theme(cx).colors.text_muted;
        let note = |text: String| div().line_height(relative(1.5)).text_color(muted).child(text);
        let changes = match &self.look {
            Look::Nothing => return note(t("order.is_current").to_owned()).into_any_element(),
            Look::Looking => return note(t("order.looking").to_owned()).into_any_element(),
            Look::Failed(trouble) => return told_trouble(trouble, Self::look, cx).into_any_element(),
            Look::Ready(changes) => changes,
        };
        let count = match changes.files.len() {
            0 => t("order.no_files").to_owned(),
            1 => t("order.one_file").to_owned(),
            count => tr("order.files", &[("n", &number(count))]),
        };
        let rest = (changes.unchanged > 0).then(|| tr("order.unchanged", &[("n", &number(changes.unchanged))]));
        let locked = (changes.locked > 0).then(|| tr("order.locked", &[("n", &number(changes.locked))]));
        let count = rest.into_iter().chain(locked).fold(count, |count, rest| format!("{count} {rest}"));
        let mut after = changes.files.iter().flat_map(|file| &file.after);
        let no_place = after.any(|episode| episode.number.is_none()).then(|| t("order.no_place").to_owned());
        let has_changed = self.has_changed.then(|| {
            let text = div().debug_selector(|| "order-has-changed".into()).text_color(theme(cx).colors.warn);
            text.child(t("order.has_changed"))
        });
        let images = (!changes.seasons_with_images.is_empty()).then(|| {
            let seasons: Vec<_> =
                changes.seasons_with_images.iter().map(|season| season_name(Some(*season), "")).collect();
            tr("order.images", &[("seasons", &seasons.join(", "))])
        });
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let height = px(ROW * changes.files.len().min(MOST_ROWS) as f32);
        let draw = cx.processor(|view: &mut Self, range: Range<usize>, _: &mut Window, cx| {
            let Look::Ready(changes) = &view.look else { return Vec::new() };
            let files = changes.files.get(range).unwrap_or_default();
            files.iter().map(|file| row(file, cx)).collect::<Vec<_>>()
        });
        let list = (!changes.files.is_empty()).then(|| {
            div()
                .debug_selector(|| "order-files".into())
                .relative()
                .overflow_hidden()
                .rounded(theme(cx).radius_control)
                .border_1()
                .border_color(theme(cx).colors.line)
                .child(uniform_list("order-files", changes.files.len(), draw).track_scroll(&self.scroll).h(height))
                .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
        });
        div()
            .debug_selector(|| "order-changes".into())
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(has_changed)
            .child(note(count))
            .children(list)
            .children(no_place.map(note))
            .children(images.map(note))
            .into_any_element()
    }
}

fn told_trouble(trouble: &Trouble, again: fn(&mut Order, &mut Context<Order>), cx: &mut Context<Order>) -> Div {
    let view = cx.entity();
    let (title, text) = trouble.texts();
    div()
        .debug_selector(|| "order-trouble".into())
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .child(div().text_color(theme(cx).colors.warn).child(title))
        .child(div().line_height(relative(1.5)).child(text))
        .child(trouble.way_out(move |_, cx| view.update(cx, again)))
}

/// "S01E01 Pilot → S01E03 The Storm", and the file below.
fn row(file: &FileEpisodes, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let text = |episodes: &[NumberedTitle]| {
        let texts = episodes.iter().map(|episode| format!("{} {}", code(episode.number), episode.title));
        texts.collect::<Vec<_>>().join(", ")
    };
    let has_no_number = file.after.iter().any(|episode| episode.number.is_none());
    let half = || div().flex_1().min_w_0().truncate();
    let name = file.video.file_name().unwrap_or_default().to_string_lossy().into_owned();
    div()
        .flex()
        .flex_col()
        .justify_center()
        .w_full()
        .h(px(ROW))
        .px(px(10.))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(half().text_color(theme.colors.text_muted).child(text(&file.before)))
                .child("→")
                .child(half().child(text(&file.after)).text_color(if has_no_number {
                    theme.colors.warn
                } else {
                    theme.colors.text
                })),
        )
        .child(div().truncate().text_size(theme.text.small).text_color(theme.colors.text_muted).child(name))
        .into_any_element()
}

/// "Blu-ray Order (TMDB, DVD)"
fn order_name(order: &AlternativeOrder) -> String {
    let kind = t(match order.kind {
        OrderKind::Aired => "order.kind_aired",
        OrderKind::Absolute => "order.kind_absolute",
        OrderKind::Dvd => "order.kind_dvd",
        OrderKind::Digital => "order.kind_digital",
        OrderKind::StoryArc => "order.kind_story",
        OrderKind::Production => "order.kind_production",
        OrderKind::Tv => "order.kind_tv",
        OrderKind::Alternate => "order.kind_alternate",
        OrderKind::Regional => "order.kind_regional",
    });
    format!("{} ({}, {kind})", order.name, provider_name(&order.provider))
}

impl Render for Order {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme(cx).colors.text_muted;
        let orders = self.orders(cx);
        // A test must not choose before the list is complete.
        let place = if self.offered.is_some() { "order-choice" } else { "order-asking" };
        let view = cx.entity();
        let mode = |label: &'static str, keeps: bool| {
            let view = view.clone();
            Segment::new(t(label), self.chosen.keeps_episodes == keeps, move |_, cx| {
                view.update(cx, |view, cx| view.keep_episodes(keeps, cx));
            })
        };
        let modes = vec![mode("order.by_name", false), mode("order.by_episode", true)];
        let source = match &self.offered {
            _ if !self.is_matched => Some(div().text_color(muted).child(t("order.no_match"))),
            None => Some(div().text_color(muted).child(t("order.asking"))),
            Some(Err(trouble)) => Some(told_trouble(trouble, Self::ask, cx)),
            Some(Ok(orders)) => orders.is_empty().then(|| div().text_color(muted).child(t("order.no_others"))),
        };
        let hint = if self.chosen.keeps_episodes { "order.by_episode_text" } else { "order.by_name_text" };
        div()
            .debug_selector(|| "order".into())
            .focus_area("order", t("order.do"), &self.focus)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().text_color(muted).line_height(relative(1.5)).child(t("order.text")))
            .child(div().flex().child(div().debug_selector(move || place.into()).child(select(
                "order-choice",
                t("tv.order"),
                orders,
                cx,
            ))))
            .children(source)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(6.))
                    .child(segments("order-mode", t("order.mode"), modes, cx))
                    .child(div().text_color(muted).line_height(relative(1.5)).child(t(hint))),
            )
            .child(self.told(cx))
    }
}
