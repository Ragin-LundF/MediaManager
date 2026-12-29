//! What is needed less often.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Action as _, App, Context, IntoElement, Styled as _, Window, px};
use mm_app::BulkChange;
use mm_domain::ids::ItemRef;

use super::page::{MoviePage, Shown, go};
use crate::app::actions::Back;
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::route::Route;
use crate::ui::confirm::Question;
use crate::ui::extras;
use crate::ui::theme::theme;
use crate::ui::user_commands;
use crate::ui::widgets::ask_to_remove;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::media::{open_file, versions};

type OnClick = Box<dyn Fn(&mut Window, &mut App)>;

impl MoviePage {
    pub(super) fn more(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (library, item) = (shown.library, self.item());
        let name = shown.title.name().to_owned();
        let (watched, hidden) = (shown.title.is_watched(), shown.title.is_hidden());
        let video = self.videos().first().map(|file| (*file).clone());
        let locked = self.movie().is_some_and(|movie| movie.locked.all);
        let movie = self.movie().filter(|movie| versions(&movie.files).len() > 1).cloned();
        let theme = theme(cx);
        Button::new("more")
            .ghost()
            .small()
            .size(px(32.))
            .rounded(theme.radius_control)
            .icon(icon("ellipsis", px(16.)))
            .accessibility_label(t("movie.more"))
            .tooltip(t("movie.more"))
            .dropdown_menu(move |menu, _, cx| {
                let versions = movie.clone().map(|movie| -> OnClick {
                    Box::new(move |window, cx| crate::ui::versions::edit(library, &movie, window, cx))
                });
                let entry = |text: &'static str, symbol, obstacle: Option<&'static str>, on_click: OnClick| {
                    let label = obstacle.map_or(t(text).to_owned(), |reason| format!("{} ({reason})", t(text)));
                    PopupMenuItem::new(label)
                        .icon(icon(symbol, px(16.)))
                        .disabled(obstacle.is_some())
                        .on_click(move |_, window, cx| on_click(window, cx))
                };
                let run = |text, symbol, command: Command| {
                    let obstacle = commands::obstacle(&command, library, cx);
                    entry(
                        text,
                        symbol,
                        obstacle,
                        Box::new(move |window, cx| commands::run(command.clone(), window, cx)),
                    )
                };
                let (watched_text, watched_icon) =
                    if watched { ("bulk.not_watched", "eye-off") } else { ("bulk.watched", "eye") };
                let (lock_text, lock_icon) =
                    if locked { ("movie.unlock", "lock-open") } else { ("movie.lock", "lock") };
                let (hide_text, hide_icon) =
                    if hidden { ("bulk.show", "archive-restore") } else { ("bulk.hide", "archive") };
                let change = |change| Command::Change(library, vec![item], vec![change]);
                let rename = Route::Rename(library, Some([item].into()));
                let menu = match video.clone() {
                    Some(file) => {
                        let reveal = Box::new(move |window: &mut Window, cx: &mut App| {
                            open_file(&file, false, window, cx);
                        });
                        menu.item(entry("movie.reveal", "folder-open", commands::read_only(cx), reveal))
                    }
                    None => menu,
                };
                let (remove, trash) = (Command::Remove(vec![item]), Command::Trash(library, vec![item]));
                let (remove_obstacle, trash_obstacle) =
                    (commands::obstacle(&remove, library, cx), commands::obstacle(&trash, library, cx));
                let (blocked, trailer_of, subtitle_of) =
                    (commands::no_changes(library, cx), name.clone(), name.clone());
                let is_series = commands::other_kind(library, &[item], cx).map(|_| -> OnClick {
                    Box::new(move |window, cx| commands::change_kind(library, vec![item], leave, window, cx))
                });
                let menu = menu
                    .item(run(watched_text, watched_icon, change(BulkChange::Watched(!watched))))
                    .item(run(lock_text, lock_icon, change(BulkChange::Lock(!locked))))
                    .item(run("bulk.nfo", "file-text", Command::WriteNfo(library, vec![item])))
                    .item(entry(
                        "trailer.pick",
                        "film",
                        blocked,
                        Box::new(move |window, cx| extras::pick_trailer(library, item, &trailer_of, window, cx)),
                    ))
                    .item(entry(
                        "subtitle.pick",
                        "captions",
                        blocked,
                        Box::new(move |window, cx| extras::pick_subtitle(library, item, &subtitle_of, window, cx)),
                    ))
                    .item(run("bulk.ratings", "star", Command::UpdateRatings(library, vec![item])))
                    .item(run("bulk.check", "scan-search", Command::CheckVideos(library, Some(vec![item]))))
                    .item(run("bulk.scan", "folder-sync", Command::ScanTitles(library, vec![item])))
                    .item(entry(
                        "bulk.rename",
                        "text-cursor-input",
                        commands::read_only(cx),
                        Box::new(move |window, cx| go(rename.clone(), window, cx)),
                    ))
                    .when_some(versions, |menu, open| menu.item(entry("versions.edit", "clapperboard", None, open)))
                    .when_some(is_series, |menu, ask| menu.item(entry("kind.series", "clapperboard", blocked, ask)))
                    .separator()
                    .item(run(hide_text, hide_icon, Command::Hide(vec![item], !hidden)))
                    .item(entry("movie.remove", "x", remove_obstacle, ask_remove(&name, item)))
                    .item(entry("movie.trash", "trash", trash_obstacle, ask_trash(&name, trash)));
                user_commands::fill(menu, library, &[item], cx)
            })
    }
}

/// Offers to hide the title as well, because the next scan finds it again.
fn ask_remove(name: &str, item: ItemRef) -> OnClick {
    let title = tr("movie.remove_ask", &[("name", &name)]);
    Box::new(move |window, cx| {
        let hide = move |window: &mut Window, cx: &mut App| commands::run(Command::Hide(vec![item], true), window, cx);
        ask_to_remove(title.clone(), leave_after(Command::Remove(vec![item])), hide, window, cx);
    })
}

fn ask_trash(name: &str, command: Command) -> OnClick {
    let title = tr("movie.trash_ask", &[("name", &name)]);
    Box::new(move |window, cx| {
        let question = Question::new(title.clone()).about(t("movie.trash_text"));
        commands::run_after(question, command.clone(), leave, window, cx);
    })
}

/// The title of the page is gone.
fn leave(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Back.boxed_clone(), cx);
}

fn leave_after(command: Command) -> impl Fn(&mut Window, &mut App) {
    move |window, cx| {
        commands::run(command.clone(), window, cx);
        leave(window, cx);
    }
}
