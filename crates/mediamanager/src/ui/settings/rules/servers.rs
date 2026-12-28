//! Media servers: which ones, which files, and what lands on the disk.

use gpui_kit::{
    App, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div, px, relative,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::library::LibraryKind;
use mm_domain::profile::MediaServer;

use super::artwork::kind_text;
use super::files::{KINDS, SERVERS, Sample, image_names, tree};
use super::tree::{Fresh, file_tree, server_name};
use super::{Scope, scope_bar, set_kind, shared};
use crate::app::i18n::t;
use crate::ui::settings::edits;
use crate::ui::settings::row::{SettingRow, explanation, result_box, section};
use crate::ui::widgets::controls::{Segment, segments, toggle};

pub struct ServersPane {
    scope: Entity<Scope>,
    /// The first start knows no libraries with rules of their own.
    has_scope: bool,
    series: bool,
    fresh: Fresh,
    _subscription: Subscription,
}

impl ServersPane {
    pub fn new(scope: Entity<Scope>, has_scope: bool, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&scope, |pane, scope, cx| {
            let library = scope.read(cx).0.and_then(|id| edits::library(id, cx));
            if let Some(library) = library {
                pane.series = library.kind == LibraryKind::Tv;
            }
            pane.fresh.reset();
            cx.notify();
        });
        Self { scope, has_scope, series: false, fresh: Fresh::default(), _subscription: subscription }
    }

    fn preview(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let scope = *self.scope.read(cx);
        let profile = scope.profile(cx);
        let mut lines = tree(&profile, if self.series { Sample::Series } else { Sample::Movie });
        let library = scope.0.and_then(|id| edits::library(id, cx));
        if !self.series && library.is_some_and(|library| library.set_info_folder.is_some()) {
            let mut set = tree(&profile, Sample::Set);
            for line in &mut set {
                line.path = format!("set/{}", line.path);
            }
            lines.extend(set);
        }
        self.fresh.update(&lines);
        let view = cx.entity();
        let choice = |text, series| {
            let view = view.clone();
            Segment::new(text, self.series == series, move |_, cx| {
                view.update(cx, |pane, cx| {
                    pane.series = series;
                    pane.fresh.reset();
                    cx.notify();
                });
            })
        };
        let kinds = vec![choice(t("settings.movie"), false), choice(t("settings.show"), true)];
        let head = div()
            .flex()
            .gap(px(12.))
            .items_center()
            .mb(px(10.))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::BOLD).child(t("settings.written")))
            .child(segments("tree-kind", t("settings.written"), kinds, cx));
        let note = if profile.servers.is_empty() { t("settings.no_server") } else { t("settings.letters") };
        result_box(cx)
            .debug_selector(|| "tree".into())
            .child(head)
            .child(file_tree(&lines, &self.fresh, cx))
            .child(explanation(note, cx).mt(px(12.)))
    }
}

impl Render for ServersPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scope = *self.scope.read(cx);
        let left = div()
            .flex_1()
            .flex_basis(relative(0.))
            .min_w_0()
            .children(SERVERS.map(|server| server_row(server, scope, cx)))
            .child(section(t("settings.write_files"), cx))
            .child(nfo_row(scope, cx))
            .child(kodi_episodes_row(scope, cx))
            .children(KINDS.map(|kind| kind_row(kind, scope, cx)))
            .child(actors_row(scope, cx));
        let right = div().flex_1().flex_basis(relative(0.)).min_w_0().pt(px(11.)).child(self.preview(cx));
        div()
            .children(self.has_scope.then(|| scope_bar(&self.scope, cx)))
            .child(div().flex().items_start().gap(px(30.)).child(left).child(right))
    }
}

fn server_row(server: MediaServer, scope: Scope, cx: &App) -> SettingRow {
    let (key, on) = (server_key(server), scope.profile(cx).servers.contains(&server));
    let set = move |on: bool, cx: &mut App| {
        scope.change(
            move |profile| {
                if on {
                    profile.servers.insert(server)
                } else {
                    profile.servers.remove(&server)
                };
            },
            cx,
        );
    };
    let differs = scope.differs(|profile| profile.servers.contains(&server), cx);
    let detail = if server == MediaServer::Kodi { t("settings.kodi_detail") } else { t("settings.server_detail") };
    SettingRow::new(key)
        .detail(detail)
        .own_value(differs, move |_, cx| set(shared(cx).servers.contains(&server), cx))
        .control(toggle(key, server_name(server), on, cx).on_change(move |on, _, cx| set(*on, cx)))
}

fn nfo_row(scope: Scope, cx: &App) -> SettingRow {
    let set = move |on: bool, cx: &mut App| scope.change(move |profile| profile.write_nfo = on, cx);
    let on = scope.profile(cx).write_nfo;
    SettingRow::new("settings.nfo_files")
        .own_value(scope.differs(|profile| profile.write_nfo, cx), move |_, cx| set(shared(cx).write_nfo, cx))
        .control(toggle("nfo", t("settings.nfo_files"), on, cx).on_change(move |on, _, cx| set(*on, cx)))
}

fn kodi_episodes_row(scope: Scope, cx: &App) -> SettingRow {
    let key = "settings.kodi_episode_nfos";
    let set = move |on: bool, cx: &mut App| scope.change(move |profile| profile.kodi_episode_nfos = on, cx);
    let on = scope.profile(cx).kodi_episode_nfos;
    SettingRow::new(key)
        .detail(t("settings.kodi_episode_nfos_detail"))
        .own_value(scope.differs(|profile| profile.kodi_episode_nfos, cx), move |_, cx| {
            set(shared(cx).kodi_episode_nfos, cx);
        })
        .control(toggle(key, t(key), on, cx).on_change(move |on, _, cx| set(*on, cx)))
}

fn kind_row(kind: ArtworkKind, scope: Scope, cx: &App) -> SettingRow {
    let profile = scope.profile(cx);
    let on = profile.artwork.contains(&kind);
    let set = move |on: bool, cx: &mut App| scope.change(move |profile| set_kind(profile, kind, on), cx);
    let key = kind_text(kind);
    let row = SettingRow::new(key)
        .own_value(scope.differs(|profile| profile.artwork.contains(&kind), cx), move |_, cx| {
            set(shared(cx).artwork.contains(&kind), cx);
        })
        .control(toggle(key, t(key), on, cx).on_change(move |on, _, cx| set(*on, cx)));
    if !profile.servers.is_empty() && image_names(&profile, kind).is_empty() {
        return row.detail(t("settings.not_read"));
    }
    row
}

fn actors_row(scope: Scope, cx: &App) -> SettingRow {
    let key = "settings.actor_images";
    let profile = scope.profile(cx);
    let set = move |on: bool, cx: &mut App| scope.change(move |profile| profile.actor_images = on, cx);
    let is_read = profile.servers.contains(&MediaServer::Kodi);
    SettingRow::new(key)
        .detail(t(if is_read { "settings.actor_images_detail" } else { "settings.actor_images_kodi" }))
        .own_value(scope.differs(|profile| profile.actor_images, cx), move |_, cx| set(shared(cx).actor_images, cx))
        .control(toggle(key, t(key), profile.actor_images, cx).on_change(move |on, _, cx| set(*on, cx)))
}

fn server_key(server: MediaServer) -> &'static str {
    match server {
        MediaServer::Plex => "settings.plex",
        MediaServer::Emby => "settings.emby",
        MediaServer::Jellyfin => "settings.jellyfin",
        MediaServer::Kodi => "settings.kodi",
    }
}
