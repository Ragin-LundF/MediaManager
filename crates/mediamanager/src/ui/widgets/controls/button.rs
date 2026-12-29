use gpui_kit::base::{Button, Selectable};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, px,
};

use super::{KeyHint, focus_ring, icon, shape_background};
use crate::ui::theme::{Theme, theme};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    /// The one main action of a page, in the label shape of the theme.
    Primary,
    /// Without a frame.
    Quiet,
    /// Quiet, square, without its label.
    Icon,
}

/// The push button of the app: 32 high, 40 when large.
#[derive(IntoElement)]
#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct PushButton {
    id: ElementId,
    label: SharedString,
    spoken: Option<SharedString>,
    icon: Option<&'static str>,
    key: Option<SharedString>,
    kind: Kind,
    danger: bool,
    large: bool,
    disabled: bool,
    selected: bool,
    hint: Option<&'static str>,
    tip: Option<&'static str>,
    muted: bool,
    on_click: Option<OnClick>,
}

impl PushButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            spoken: None,
            icon: None,
            key: None,
            kind: Kind::Normal,
            danger: false,
            large: false,
            disabled: false,
            selected: false,
            hint: None,
            tip: None,
            muted: false,
            on_click: None,
        }
    }

    /// A quiet square button; the label becomes its tooltip.
    pub fn icon(id: impl Into<ElementId>, icon: &'static str, label: impl Into<SharedString>) -> Self {
        Self { icon: Some(icon), kind: Kind::Icon, ..Self::new(id, label) }
    }

    pub fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What a screen reader says instead of the label, where several buttons have the same.
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    /// Shows the shortcut that does the same.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }

    /// Like [`Self::primary`], for what takes something away.
    pub fn danger(self) -> Self {
        Self { danger: true, ..self.primary() }
    }

    pub fn quiet(mut self) -> Self {
        self.kind = Kind::Quiet;
        self
    }

    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Says why the button cannot be used, and disables it. `None` changes nothing.
    pub fn hint(mut self, reason: Option<&'static str>) -> Self {
        self.disabled |= reason.is_some();
        self.hint = reason;
        self
    }

    /// Says what a click does when the label says how things are.
    pub fn tip(mut self, tip: &'static str) -> Self {
        self.tip = Some(tip);
        self
    }

    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

/// Lets it open a popover.
impl Selectable for PushButton {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for PushButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let icon_only = self.kind == Kind::Icon;
        let colors = &theme.colors;
        let height = px(if self.large { 40. } else { 32. });
        let padding = match (self.kind, self.large) {
            (_, true) => 20.,
            (Kind::Normal, _) => 13.,
            (Kind::Primary, _) => 16.,
            (Kind::Quiet | Kind::Icon, _) => 9.,
        };
        let is_primary = self.kind == Kind::Primary;
        // A faded accent is a muddy colour with text nobody can read, so a primary button that is off turns neutral.
        let off = Theme::hovered(colors.surface_raised, colors.text);
        let (accent, on_accent) =
            if self.danger { (colors.error, colors.surface_sunken) } else { (colors.accent, colors.on_accent) };
        let (fill, hover) = if self.disabled { (off, off) } else { (accent, Theme::hovered(accent, on_accent)) };
        let shape = is_primary.then(|| shape_background(fill, hover, cx).into_any_element());
        let selector = format!("PushButton {}", self.id);
        let spoken = self.spoken.unwrap_or_else(|| self.label.clone());
        Button::new(self.id)
            .debug_selector(move || selector)
            .accessibility_label(match self.hint.or(self.tip) {
                Some(reason) => format!("{spoken}, {reason}").into(),
                None => spoken,
            })
            .disabled(self.disabled)
            .relative()
            .flex_none()
            .h(height)
            .gap(px(7.))
            .rounded(theme.radius_control)
            .text_size(if self.large { theme.text.lead } else { theme.text.body })
            .font_weight(FontWeight::SEMIBOLD)
            .when(icon_only, |button| button.w(height))
            .when(!icon_only, |button| button.px(px(padding)))
            .map(|button| match self.kind {
                Kind::Normal => button
                    .border_1()
                    .border_color(colors.line_strong)
                    .bg(colors.surface_raised)
                    .hover(|style| style.bg(Theme::hovered(colors.surface_raised, colors.text))),
                Kind::Primary if self.disabled => button.text_color(colors.text_muted),
                Kind::Primary => button.text_color(on_accent).hover(|style| style.text_color(on_accent)),
                Kind::Quiet | Kind::Icon => button.hover(|style| style.bg(colors.hover)),
            })
            .when(self.muted, |button| button.text_color(colors.text_muted))
            .when(self.selected, |button| button.bg(colors.selected))
            .when(self.disabled && !is_primary, |button| button.opacity(0.5))
            .when(!self.disabled, |button| button.active(|style| style.top(px(1.))))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .when_some(
                self.hint.or(self.tip).map(SharedString::from).or_else(|| icon_only.then(|| self.label.clone())),
                |button, tip| button.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
            )
            .children(shape)
            .children(self.icon.map(|name| icon(name, px(16.))))
            .when(!icon_only, |button| button.child(self.label))
            .children(self.key.map(KeyHint))
            .when_some(self.on_click, |button, on_click| button.on_click(on_click))
    }
}
