//! The left side: the file, and what is known about it.

use gpui_kit::{
    App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::ids::LibraryId;

use super::flight::note;
use super::page::MatchPage;
use crate::app::actions::Play;
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::{Gap, Title};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::media::{Fact, facts, resolution_text};
use crate::ui::widgets::shelf::poster_or_sleeve;

pub(super) const WIDE: f32 = 320.;
pub(super) const NARROW: f32 = 250.;

impl MatchPage {
    pub(super) fn file(
        &self,
        index: usize,
        is_narrow: bool,
        is_short: bool,
        window: &gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entry = self.queue.entry(index);
        let title = &entry.title;
        let theme = theme(cx);
        let width = px(if is_short { 128. } else { 190. });
        let sleeve = poster_or_sleeve(title, library_color(self.library, cx), width, window, cx);
        let file = self.facts.get(&index).cloned().unwrap_or_default();
        let folder = file.folder.map(|folder| folder.display().to_string());
        let problem = entry.problem.clone().map(|problem| {
            div()
                .debug_selector(|| "not-saved".into())
                .px(px(10.))
                .py(px(8.))
                .rounded(theme.radius_control)
                .bg(theme.colors.error_soft)
                .child(tr("match.problem", &[("cause", &problem)]))
        });
        div()
            .id("file")
            .debug_selector(|| "file".into())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(if is_short { 12. } else { 20. }))
            .w(px(if is_narrow { NARROW } else { WIDE }))
            .h_full()
            .overflow_y_scroll()
            .px(px(24.))
            .py(px(if is_short { 14. } else { 22. }))
            .border_r_1()
            .border_color(theme.colors.line)
            .bg(theme.colors.surface)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .mx_auto()
                    .rounded(theme.radius_case)
                    .shadow(theme.shadow_case.clone())
                    .child(sleeve)
                    .child(note(&self.places.sleeve)),
            )
            .children(problem)
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(facts(
                "file",
                62.,
                known(title, folder),
                cx,
            )))
            .children(file.video.is_some().then(|| {
                div().flex().flex_none().ml(px(-9.)).child(
                    PushButton::new("play", t("match.play"))
                        .quiet()
                        .with_icon("play")
                        .key("P")
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(Play), cx)),
                )
            }))
    }
}

pub(super) fn library_color(library: LibraryId, cx: &App) -> gpui_kit::Hsla {
    let color = LibraryData::global(cx).library(library).map_or("graphite", |library| &library.color);
    theme(cx).library_color(color)
}

fn known(title: &Title, folder: Option<String>) -> Vec<Fact> {
    let runtime = title.runtime_minutes();
    let known: [(&'static str, Option<SharedString>); 5] = [
        ("match.name", Some(title.name().to_owned().into())),
        ("match.year", title.year().map(|year| year.to_string().into())),
        ("match.runtime", runtime.map(|all| tr("common.duration", &[("h", &(all / 60)), ("m", &(all % 60))]).into())),
        ("match.video", title.resolution().map(|resolution| resolution_text(resolution).into())),
        // Lets the line break within the path.
        ("match.folder", folder.map(|folder| folder.replace('/', "/\u{200b}").into())),
    ];
    let is_known = !title.has(Gap::Match);
    let mut facts: Vec<Fact> = known.into_iter().filter_map(|(name, text)| Some(Fact::new(t(name), text?))).collect();
    if is_known {
        // The sleeve shows the poster then, not the name of the file.
        facts.push(Fact::new(t("match.file"), title.file_name.replace('.', ".\u{200b}")));
    }
    facts
}
