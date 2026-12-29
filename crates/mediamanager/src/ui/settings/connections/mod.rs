//! Connections: media servers that hear of changes, and services that know what was watched.

mod server;
mod sync;
mod trakt;
mod user;

use gpui_kit::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Window, div};

use super::row::{explanation, section};
use crate::app::i18n::t;
use server::{SERVERS, ServerRows};
use trakt::TraktRows;

pub struct ConnectionsPane {
    servers: [Entity<ServerRows>; 4],
    trakt: Entity<TraktRows>,
}

impl ConnectionsPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let servers = SERVERS.each_ref().map(|server| cx.new(|cx| ServerRows::new(server, window, cx)));
        Self { servers, trakt: cx.new(|cx| TraktRows::new(window, cx)) }
    }
}

impl Render for ConnectionsPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(section(t("connect.servers"), cx))
            .child(explanation(t("connect.servers_detail"), cx))
            .children(self.servers.clone())
            .child(section(t("connect.trakt"), cx))
            .child(explanation(t("connect.trakt_detail"), cx))
            .child(self.trakt.clone())
    }
}
