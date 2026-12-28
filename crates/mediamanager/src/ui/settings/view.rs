use gpui_kit::base::Button;
use gpui_kit::component::TitleBar;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, px,
};

use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{icon, input};
use crate::ui::widgets::empty;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Libraries,
    Servers,
    Sources,
    Artwork,
    Renaming,
    Appearance,
    Shortcuts,
    System,
}

impl Group {
    const ALL: [Self; 8] = [
        Self::Libraries,
        Self::Servers,
        Self::Sources,
        Self::Artwork,
        Self::Renaming,
        Self::Appearance,
        Self::Shortcuts,
        Self::System,
    ];

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Libraries => ("library", t("settings.libraries")),
            Self::Servers => ("hard-drive", t("settings.servers")),
            Self::Sources => ("globe", t("settings.sources")),
            Self::Artwork => ("image", t("settings.artwork")),
            Self::Renaming => ("text-cursor-input", t("settings.renaming")),
            Self::Appearance => ("palette", t("settings.appearance")),
            Self::Shortcuts => ("keyboard", t("settings.shortcuts")),
            Self::System => ("settings", t("settings.system")),
        }
    }
}

/// The groups on the left, one of them on the right. B19 fills the groups and makes the search work.
pub struct SettingsView {
    group: Group,
    search: Entity<InputState>,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("settings.search")));
        Self { group: Group::Libraries, search }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let colors = theme.colors.clone();
        let groups = Group::ALL.into_iter().enumerate().map(|(index, group)| {
            let (name, label) = group.label();
            let current = group == self.group;
            let hover = if current { colors.text } else { colors.hover };
            Button::new(("group", index))
                .accessibility_label(label)
                .selected(current)
                .justify_start()
                .flex_none()
                .h(px(36.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(theme.radius_control)
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .text_size(theme.text.body)
                .font_weight(FontWeight::MEDIUM)
                .bg(if current { colors.text } else { colors.bg })
                .text_color(if current { colors.surface_raised } else { colors.text })
                .hover(move |style| style.bg(hover))
                .focus_visible(|style| style.border_color(colors.focus))
                .child(icon(name, px(16.)))
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.group = group;
                    cx.notify();
                }))
        });
        let groups: Vec<_> = groups.collect();
        div()
            .debug_selector(|| "settings".into())
            .relative()
            .size_full()
            .flex()
            .font_family(theme.font_ui.clone())
            .text_size(theme.text.body)
            .text_color(colors.text)
            .bg(colors.surface)
            .child(
                div()
                    .id("groups")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(2.))
                    .w(px(226.))
                    .h_full()
                    .pt(px(48.))
                    .px(px(10.))
                    .bg(colors.bg)
                    .child(div().mb(px(10.)).child(input(&self.search, cx)))
                    .children(groups),
            )
            .child(empty(self.group.label().1, t("common.not_built"), false, Vec::new(), cx))
            // On top of both halves; it only moves the window.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .child(TitleBar::new().h(px(48.)).bg(gpui_kit::transparent_black()).border_0()),
            )
    }
}
