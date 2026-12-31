//! Other numbers for some files of a show.

use std::cell::Cell;
use std::collections::HashMap;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_app::Error;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, ShowId};
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::EpisodeNumber;

use super::super::code;
use super::{range, read_range, tell};
use crate::app::backend::{self, error_text};
use crate::app::commands;
use crate::app::edit_values::Problem;
use crate::app::i18n::t;
use crate::ui::confirm::{Question, ask};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, input};
use crate::ui::widgets::{choices, toast_problem};

const FILES_HEIGHT: f32 = 380.;

struct File {
    /// One of its episodes.
    episode: EpisodeId,
    name: String,
    shown: String,
    count: usize,
    numbers: Entity<InputState>,
}

struct Renumber {
    library: LibraryId,
    show: ShowId,
    files: Vec<File>,
    /// Of all episodes the show lists.
    titles: HashMap<EpisodeNumber, String>,
    /// Why the last try changed nothing.
    trouble: Option<String>,
    /// Of the dialog itself: Enter confirms, instead of pressing the first button.
    focus: FocusHandle,
}

/// `items`: episodes of one show. Those that share a file count as one, those without a file are left out.
pub fn open(library: LibraryId, items: &[ItemRef], window: &mut Window, cx: &mut App) {
    let picked: Vec<EpisodeId> =
        items.iter().filter_map(|item| if let ItemRef::Episode(id) = item { Some(*id) } else { None }).collect();
    let Some(first) = picked.first() else { return };
    let show = backend::show_of(ItemRef::Episode(*first), cx);
    window
        .spawn(cx, async move |cx| {
            let Ok(Some(show)) = show.await else { return };
            let Ok(rows) = cx.update(|_, cx| backend::episodes(show, cx)) else { return };
            let rows = rows.await.unwrap_or_default();
            let mut groups: Vec<(MediaFileId, Vec<&EpisodeRow>)> = Vec::new();
            for row in &rows {
                let Some(video) = row.video else { continue };
                match groups.iter_mut().find(|(known, _)| *known == video) {
                    Some((_, group)) => group.push(row),
                    None => groups.push((video, vec![row])),
                }
            }
            groups.retain(|(_, group)| group.iter().any(|row| picked.contains(&row.id)));
            let mut files = Vec::new();
            for (_, group) in &groups {
                let Ok(episode) = cx.update(|_, cx| backend::episode(group[0].id, cx)) else { return };
                let episode = episode.await.ok().flatten();
                let name = episode.and_then(|episode| mm_app::names::video_bases(&episode.files).into_iter().next());
                let numbers: Vec<EpisodeNumber> = group.iter().filter_map(|row| row.number).collect();
                files.push((group[0].id, name.unwrap_or_default(), range(&numbers), group.len()));
            }
            let titles =
                rows.iter().filter_map(|row| Some((row.number?, row.title.clone()))).collect::<HashMap<_, _>>();
            let _ = cx.update(|window, cx| start(library, show, files, titles, window, cx));
        })
        .detach();
}

fn start(
    library: LibraryId,
    show: ShowId,
    files: Vec<(EpisodeId, String, String, usize)>,
    titles: HashMap<EpisodeNumber, String>,
    window: &mut Window,
    cx: &mut App,
) {
    if files.is_empty() {
        return toast_problem(t("movie.no_video"), window, cx);
    }
    let files: Vec<File> = files
        .into_iter()
        .map(|(episode, name, shown, count)| File {
            episode,
            name,
            count,
            numbers: cx.new(|cx| InputState::new(window, cx).default_value(shown.clone())),
            shown,
        })
        .collect();
    let view = cx.new(|cx| {
        for file in &files {
            // The title beside it is that of the number.
            cx.observe(&file.numbers, |_, _, cx| cx.notify()).detach();
        }
        Renumber { library, show, files, titles, trouble: None, focus: cx.focus_handle() }
    });
    show_dialog(&view, window, cx);
}

fn show_dialog(view: &Entity<Renumber>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let (view, first_field) = (view.clone(), view.read(cx).files[0].numbers.clone());
    let is_first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if is_first.replace(false) {
            first_field.update(cx, |field, cx| field.focus(window, cx));
        }
        let (on_enter, on_click, content) = (view.clone(), view.clone(), view.clone());
        let obstacle = view.read(cx).obstacle(cx);
        let buttons = choices()
            .child(PushButton::new("cancel", t("common.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(PushButton::new("save-numbers", t("numbers.do")).primary().hint(obstacle).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    save(&on_click, window, cx);
                },
            ));
        dialog
            .w(px(680.))
            .rounded(theme(cx).radius_panel)
            .title(t("numbers.title"))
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

/// When a locked episode is in the way, the dialog comes back and says which one.
fn save(view: &Entity<Renumber>, window: &mut Window, cx: &mut App) {
    let renumber = view.read(cx);
    let (show, Ok(changes)) = (renumber.show, renumber.changes(cx)) else { return };
    let work = move |files, cx: &mut App| backend::renumber_episodes(show, changes.clone(), files, cx);
    let answer = ask(Question::new(t("numbers.ask")).can_keep_files(), work, window, cx);
    let view = view.clone();
    window
        .spawn(cx, async move |cx| {
            let Some(answer) = answer.await else { return };
            let _ = cx.update(|window, cx| {
                let Err(error @ Error::EpisodeLocked(_)) = &answer else {
                    return tell("numbers.done", &answer, cx);
                };
                view.update(cx, |view, cx| {
                    view.trouble = Some(error_text(error));
                    // The old one belongs to the dialog that is still closing.
                    view.focus = cx.focus_handle();
                });
                show_dialog(&view, window, cx);
            });
        })
        .detach();
}

impl Renumber {
    /// The files whose numbers the user changed.
    fn changes(&self, cx: &App) -> Result<Vec<(EpisodeId, Vec<EpisodeNumber>)>, Problem> {
        let texts = self.files.iter().map(|file| (file, file.numbers.read(cx).value().trim().to_owned()));
        texts
            .filter(|(file, text)| *text != file.shown)
            .map(|(file, text)| Ok((file.episode, read_range(&text)?)))
            .collect()
    }

    fn obstacle(&self, cx: &App) -> Option<&'static str> {
        commands::no_changes(self.library, cx).or_else(|| match self.changes(cx) {
            Err(problem) => Some(problem),
            Ok(changes) => changes.is_empty().then(|| t("numbers.nothing")),
        })
    }

    /// Each file goes on after the one before, with as many episodes as it has now.
    fn count_on(&self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.files.first().and_then(|file| read_range(&file.numbers.read(cx).value()).ok());
        let Some(mut last) = first.and_then(|numbers| numbers.last().copied()) else {
            return toast_problem(t("numbers.bad"), window, cx);
        };
        for file in &self.files[1..] {
            let count = u32::try_from(file.count).unwrap_or(1);
            let numbers: Vec<_> =
                (1..=count).map(|step| EpisodeNumber { episode: last.episode.saturating_add(step), ..last }).collect();
            last = numbers.last().copied().unwrap_or(last);
            file.numbers.update(cx, |field, cx| field.set_value(range(&numbers), window, cx));
        }
    }

    /// The titles of the numbers in a field, or what is wrong with them.
    fn told(&self, file: &File, cx: &App) -> (String, bool) {
        let text = file.numbers.read(cx).value();
        if text.trim().is_empty() && file.shown.is_empty() {
            return (code(None), false);
        }
        match read_range(&text) {
            Err(problem) => (problem.to_owned(), true),
            Ok(numbers) => {
                let title = |number| self.titles.get(number).map_or(t("numbers.not_listed"), String::as_str);
                (numbers.iter().map(title).collect::<Vec<_>>().join(", "), false)
            }
        }
    }
}

impl Render for Renumber {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let rows = self.files.iter().enumerate().map(|(index, file)| {
            let (told, is_wrong) = self.told(file, cx);
            let field = input(&file.numbers, cx).aria_label(format!("{}: {}", t("tv.number"), file.name));
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(8.))
                .border_t_1()
                .border_color(theme.colors.line)
                .child(
                    div().flex_1().min_w_0().child(div().truncate().child(file.name.clone())).child(
                        div()
                            .truncate()
                            .text_size(theme.text.small)
                            .text_color(if is_wrong { theme.colors.warn } else { theme.colors.text_muted })
                            .child(told),
                    ),
                )
                .child(div().debug_selector(move || format!("numbers-{index}")).w(px(150.)).flex_none().child(field))
        });
        let rows = div().id("numbers-files").max_h(px(FILES_HEIGHT)).overflow_y_scroll().px(px(4.)).children(rows);
        let has_several = self.files.len() > 1;
        div()
            .debug_selector(|| "numbers".into())
            .focus_area("numbers", t("numbers.title"), &self.focus)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_color(theme.colors.text_muted).line_height(relative(1.5)).child(t("numbers.text")))
            .children(self.trouble.clone().map(|trouble| {
                let line = div().debug_selector(|| "numbers-trouble".into()).text_color(theme.colors.warn);
                line.line_height(relative(1.5)).child(trouble)
            }))
            .child(rows)
            .when(has_several, |column| {
                column.child(
                    div().flex().child(
                        PushButton::new("count-on", t("numbers.count_on"))
                            .on_click(cx.listener(|view, _, window, cx| view.count_on(window, cx))),
                    ),
                )
            })
    }
}
