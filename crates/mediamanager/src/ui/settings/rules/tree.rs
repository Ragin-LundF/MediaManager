//! The files that are written, as a tree that follows every change of the rules.

use std::collections::HashSet;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::profile::MediaServer;

use super::files::{Line, What};
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::controls::icon;

/// Which lines are new since the last change.
#[derive(Default)]
pub struct Fresh {
    shown: HashSet<String>,
    added: HashSet<String>,
    /// Counts the changes, so that a line lights up again when it comes back.
    change: usize,
}

impl Fresh {
    /// Another tree is shown: nothing in it is new.
    pub fn reset(&mut self) {
        *self = Self { change: self.change + 1, ..Self::default() };
    }

    pub fn update(&mut self, lines: &[Line]) {
        let now: HashSet<String> = lines.iter().map(|line| line.path.clone()).collect();
        if now == self.shown {
            return;
        }
        self.added = if self.shown.is_empty() { HashSet::new() } else { &now - &self.shown };
        self.shown = now;
        self.change += 1;
    }
}

pub fn file_tree(lines: &[Line], fresh: &Fresh, cx: &App) -> Div {
    let rows: Vec<AnyElement> = lines
        .iter()
        .map(|line| {
            let row = row(line, cx);
            if !fresh.added.contains(&line.path) || cx.reduce_motion() {
                return row.into_any_element();
            }
            let accent = theme(cx).colors.accent;
            let id = SharedString::from(format!("{} {}", fresh.change, line.path));
            row.with_animation(id, Animation::new(Theme::open_time()), move |row, done| {
                row.bg(accent.opacity(0.4 * (1. - done)))
            })
            .into_any_element()
        })
        .collect();
    div().flex().flex_col().children(rows)
}

fn row(line: &Line, cx: &App) -> Div {
    let theme = theme(cx);
    let path = line.path.clone();
    let (symbol, readers) = match &line.what {
        What::Folder => ("folder", None),
        What::Own if line.name.rsplit('.').next() == Some("srt") => ("captions", None),
        What::Own => ("clapperboard", None),
        What::Nfo(readers) => ("file-text", Some(readers)),
        What::Image(readers) => ("image", Some(readers)),
    };
    #[expect(clippy::cast_precision_loss, reason = "three levels at most")]
    let indent = line.depth as f32 * 20.;
    div()
        .debug_selector(move || format!("file {path}"))
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(px(27.))
        .pl(px(indent))
        .when(line.what == What::Own, |row| row.text_color(theme.colors.text_muted))
        .child(icon(symbol, px(16.)))
        .child(div().flex_1().min_w_0().child(line.name.clone()))
        .children(readers.map(|readers| {
            let letters = readers.iter().map(|server| letter(*server, &line.path, cx));
            div().flex().flex_none().gap(px(3.)).children(letters)
        }))
}

pub fn server_name(server: MediaServer) -> &'static str {
    match server {
        MediaServer::Plex => "Plex",
        MediaServer::Emby => "Emby",
        MediaServer::Jellyfin => "Jellyfin",
        MediaServer::Kodi => "Kodi",
    }
}

fn letter(server: MediaServer, path: &str, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let name = server_name(server);
    div()
        .id(SharedString::from(format!("{name} {path}")))
        .aria_label(name)
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded(theme.radius_control.min(px(3.)))
        .bg(theme.colors.text)
        .text_color(theme.colors.surface_raised)
        .text_size(px(10.))
        .line_height(px(16.))
        .font_weight(FontWeight::BOLD)
        .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
        .child(&name[..1])
}
