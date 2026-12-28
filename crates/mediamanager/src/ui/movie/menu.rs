//! What is needed less often.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::{Action as _, App, Context, IntoElement, Styled as _, Window, px};
use mm_app::BulkChange;

use super::page::{MoviePage, Shown, go};
use crate::app::actions::Back;
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::app::route::Route;
use crate::ui::theme::theme;
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::media::open_file;

type OnClick = Box<dyn Fn(&mut Window, &mut App)>;

impl MoviePage {
    pub(super) fn more(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (library, item) = (shown.library, self.item());
        let name = shown.title.name().to_owned();
        let watched = shown.title.is_watched();
        let video = self.videos().first().map(|file| (*file).clone());
        let locked = self.movie().is_some_and(|movie| movie.locked.all);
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
                let change = |change| Command::Change(library, vec![item], change);
                let rename = Route::Rename(library, Some([item].into()));
                let menu = match video.clone() {
                    Some(file) => {
                        let reveal = Box::new(move |window: &mut Window, cx: &mut App| {
                            open_file(&file, false, window, cx);
                        });
                        menu.item(entry("movie.reveal", "folder-open", None, reveal))
                    }
                    None => menu,
                };
                let (remove, trash) = (Command::Remove(vec![item]), Command::Trash(library, vec![item]));
                let (remove_obstacle, trash_obstacle) =
                    (commands::obstacle(&remove, library, cx), commands::obstacle(&trash, library, cx));
                menu.item(run(watched_text, watched_icon, change(BulkChange::Watched(!watched))))
                    .item(run(lock_text, lock_icon, change(BulkChange::Lock(!locked))))
                    .item(run("bulk.nfo", "file-text", Command::WriteNfo(library, vec![item])))
                    .item(entry(
                        "bulk.rename",
                        "text-cursor-input",
                        None,
                        Box::new(move |window, cx| go(rename.clone(), window, cx)),
                    ))
                    .separator()
                    .item(entry("movie.remove", "x", remove_obstacle, ask("remove", &name, remove)))
                    .item(entry("movie.trash", "trash", trash_obstacle, ask("trash", &name, trash)))
            })
    }
}

/// Asks, runs the command and leaves the page of a title that is gone.
fn ask(what: &str, name: &str, command: Command) -> OnClick {
    let (title, text, button) = match what {
        "remove" => ("movie.remove_ask", "movie.remove_text", "movie.remove"),
        _ => ("movie.trash_ask", "movie.trash_text", "movie.trash"),
    };
    let title = tr(title, &[("name", &name)]);
    Box::new(move |window, cx| {
        let command = command.clone();
        let leave = move |window: &mut Window, cx: &mut App| {
            commands::run(command.clone(), window, cx);
            window.dispatch_action(Back.boxed_clone(), cx);
        };
        confirm(title.clone(), t(text), t(button), true, leave, window, cx);
    })
}
