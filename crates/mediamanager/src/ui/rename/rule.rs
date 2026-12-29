//! The name rule, shown as what it makes of the first title.

use std::path::Path;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, div, px,
};
use mm_domain::library::LibraryKind;

use super::page::{Preview, RenamePage};
use crate::app::actions::OpenSettings;
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;

/// "Heat (1995) / Heat (1995) 1080p.mkv"
pub(super) fn example(preview: &Preview) -> Option<String> {
    let mut changes = preview.titles.iter().filter(|title| title.can_run(&preview.plan)).map(|title| &title.changes);
    let first = changes.find_map(|changes| changes.iter().find(|change| !change.is_folder).or(changes.first()))?;
    let parts = first.to.iter().map(|part| Path::new(part).display().to_string());
    Some(parts.collect::<Vec<_>>().join(" / "))
}

impl RenamePage {
    /// The rule itself is for the settings and the tooltip.
    pub(super) fn rule(&self, preview: &Preview, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let rules: SharedString = self.rule_text(cx).into();
        let example = example(preview).map(|example| {
            div()
                .id("rename-example")
                .debug_selector(|| "rename-example".into())
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(8.))
                .child(div().flex_none().text_color(theme.colors.text_muted).child(t("rename.example")))
                .child(div().min_w_0().truncate().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(example))
                .tooltip(move |window, cx| Tooltip::new(rules.clone()).build(window, cx))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(20.))
            .px(px(20.))
            .py(px(8.))
            .border_b_1()
            .border_color(theme.colors.line)
            .children(example)
            .child(div().flex_1())
            .child(
                PushButton::new("rename-rules", t("rename.change_rules"))
                    .quiet()
                    .with_icon("settings")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            )
    }

    fn rule_text(&self, cx: &gpui_kit::App) -> String {
        let templates = &self.templates;
        let library = LibraryData::global(cx).library(self.library);
        let kind = library.map_or(LibraryKind::Movies, |library| library.kind);
        let mut rules = Vec::new();
        if kind.has_movies() {
            rules.push(("rename.rule_folder", &templates.movie_folder));
            rules.push(("rename.rule_file", &templates.movie_file));
        }
        if kind.has_shows() {
            rules.push(("rename.rule_show", &templates.show_folder));
            rules.push(("rename.rule_season", &templates.season_folder));
            rules.push(("rename.rule_episode", &templates.episode_file));
        }
        if kind == LibraryKind::Music {
            rules.push(("settings.artist_folder", &templates.artist_folder));
            rules.push(("settings.album_folder", &templates.album_folder));
            rules.push(("settings.track_file", &templates.track_file));
        }
        rules.into_iter().map(|(label, rule)| format!("{}: {rule}", t(label))).collect::<Vec<_>>().join("\n")
    }
}
