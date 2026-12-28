//! Renaming: the templates, with what they make of an example.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use mm_app::template::{Template, TemplateError, TemplateKind, example, tokens};
use mm_domain::profile::{Profile, RenameTemplates};

use super::{Scope, scope_bar, shared};
use crate::app::i18n::{t, tr};
use crate::ui::settings::row::{SettingRow, explanation, result_box, section};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{icon, input};

const MOVIES: [TemplateKind; 2] = [TemplateKind::MovieFolder, TemplateKind::MovieFile];
const SERIES: [TemplateKind; 3] = [TemplateKind::ShowFolder, TemplateKind::SeasonFolder, TemplateKind::EpisodeFile];

pub struct RenamingPane {
    scope: Entity<Scope>,
    fields: Vec<(TemplateKind, Entity<InputState>)>,
    _subscriptions: Vec<Subscription>,
}

impl RenamingPane {
    pub fn new(scope: Entity<Scope>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields: Vec<_> =
            MOVIES.into_iter().chain(SERIES).map(|kind| (kind, cx.new(|cx| InputState::new(window, cx)))).collect();
        let mut subscriptions: Vec<_> = fields
            .iter()
            .map(|(kind, state)| {
                let kind = *kind;
                cx.subscribe(state, move |pane: &mut Self, state, event, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        pane.save(kind, &state.read(cx).value(), cx);
                    }
                    cx.notify();
                })
            })
            .collect();
        subscriptions.push(cx.observe_in(&scope, window, |pane, _, window, cx| pane.fill(window, cx)));
        // The window can close while somebody types.
        subscriptions.push(cx.on_release(|pane, cx| {
            let scope = *pane.scope.read(cx);
            for (kind, state) in &pane.fields {
                save(scope, *kind, &state.read(cx).value().clone(), cx);
            }
        }));
        let mut pane = Self { scope, fields, _subscriptions: subscriptions };
        pane.fill(window, cx);
        pane
    }

    /// Shows the templates that are stored.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut templates = self.scope.read(cx).profile(cx).templates;
        for (kind, state) in &self.fields {
            let text = std::mem::take(of(&mut templates, *kind));
            state.update(cx, |state, cx| {
                if state.value() != text {
                    state.set_value(text, window, cx);
                }
            });
        }
        cx.notify();
    }

    /// Half a template is often valid too, so it is stored when the user is done with it.
    fn save(&self, kind: TemplateKind, text: &str, cx: &mut Context<Self>) {
        save(*self.scope.read(cx), kind, text, cx);
    }

    fn input(&self, kind: TemplateKind) -> &Entity<InputState> {
        let field = self.fields.iter().find(|(known, _)| *known == kind);
        &field.expect("every template has a field").1
    }

    fn typed(&self, kind: TemplateKind, cx: &App) -> SharedString {
        self.input(kind).read(cx).value()
    }

    fn reset(&mut self, kind: TemplateKind, to: String, window: &mut Window, cx: &mut Context<Self>) {
        self.scope.read(cx).change(move |profile| to.clone_into(of(&mut profile.templates, kind)), cx);
        self.fill(window, cx);
    }

    fn field(&self, kind: TemplateKind, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.input(kind).clone();
        let key = template_text(kind);
        let scope = *self.scope.read(cx);
        let part = move |profile: &Profile| of(&mut profile.templates.clone(), kind).clone();
        // The shared templates fall back to those of the app.
        let differs =
            if scope.0.is_some() { scope.differs(part, cx) } else { part(&shared(cx)) != part(&Profile::default()) };
        let mistake = Template::parse(kind, &state.read(cx).value()).err();
        let pane = cx.entity();
        let row = SettingRow::new(key)
            .problem(mistake.as_ref().map(mistake_text))
            .own_value(differs, move |window, cx| {
                let to = if scope.0.is_some() { part(&shared(cx)) } else { part(&Profile::default()) };
                pane.update(cx, |pane, cx| pane.reset(kind, to, window, cx));
            })
            .control(token_menu(kind, state.clone(), cx.weak_entity(), cx))
            .below(input(&state, cx).aria_label(t(key)));
        if state.read(cx).value().trim().is_empty() { row.detail(t("settings.template_empty")) } else { row }
    }

    /// The path of an example, as the templates stand in the fields.
    fn result(&self, kinds: &[TemplateKind], cx: &App) -> impl IntoElement + use<> {
        let mut templates = self.scope.read(cx).profile(cx).templates;
        let (file, folders) = kinds.split_last().expect("a path has a file");
        let mut name = |kind: TemplateKind| {
            // What stands in the field, or the stored one while that has a mistake.
            let name = example(kind, &self.typed(kind, cx))
                .or_else(|_| example(kind, of(&mut templates, kind)))
                .unwrap_or_default();
            if name.is_empty() { t("settings.old_name").to_owned() } else { name }
        };
        let folders: Vec<_> = folders
            .iter()
            .enumerate()
            .map(|(depth, kind)| path_line(depth, "folder", name(*kind).replace('/', " / ")))
            .collect();
        result_box(cx)
            .debug_selector(|| "template result".into())
            .mt(px(16.))
            .child(div().mb(px(6.)).font_weight(FontWeight::BOLD).child(t("settings.result")))
            .children(folders)
            .child(path_line(kinds.len() - 1, "clapperboard", format!("{}.mkv", name(*file))))
    }
}

impl Render for RenamingPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(scope_bar(&self.scope, cx))
            .child(section(t("settings.movies"), cx))
            .children(MOVIES.map(|kind| self.field(kind, cx)))
            .child(self.result(&MOVIES, cx))
            .child(section(t("settings.series"), cx))
            .children(SERIES.map(|kind| self.field(kind, cx)))
            .child(self.result(&SERIES, cx))
            .child(explanation(t("settings.template_help"), cx).mt(px(16.)))
    }
}

/// Stores a template that is new and has no mistake.
fn save(scope: Scope, kind: TemplateKind, text: &str, cx: &mut App) {
    let is_stored = of(&mut scope.profile(cx).templates, kind) == text;
    if !is_stored && Template::parse(kind, text).is_ok() {
        let text = text.to_owned();
        scope.change(move |profile| text.clone_into(of(&mut profile.templates, kind)), cx);
    }
}

/// A line of a path, below the one before.
fn path_line(depth: usize, symbol: &'static str, name: String) -> impl IntoElement {
    #[expect(clippy::cast_precision_loss, reason = "three levels at most")]
    let indent = depth as f32 * 20.;
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(px(27.))
        .pl(px(indent))
        .child(icon(symbol, px(16.)))
        .child(div().flex_1().min_w_0().child(name))
}

/// All tokens with their value in the example; a click inserts one at the cursor.
fn token_menu(
    kind: TemplateKind,
    state: Entity<InputState>,
    pane: WeakEntity<RenamingPane>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    Button::new(template_text(kind))
        .small()
        .h(px(32.))
        .text_size(theme.text.body)
        .rounded(theme.radius_control)
        .label(t("settings.insert_token"))
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            tokens(kind).fold(menu.scrollable(true).max_h(px(380.)), |menu, token| {
                let text = format!("${{{token}}}");
                let value = example(kind, &text).unwrap_or_default();
                let (state, pane) = (state.clone(), pane.clone());
                menu.item(
                    PopupMenuItem::new(if value.is_empty() { text.clone() } else { format!("{text}   {value}") })
                        .on_click(move |_, window, cx| {
                            state.update(cx, |state, cx| {
                                state.insert(text.clone(), window, cx);
                                state.focus(window, cx);
                            });
                            // The field does not tell about text it was given.
                            let _ = pane.update(cx, |_, cx| cx.notify());
                        }),
                )
            })
        })
}

fn of(templates: &mut RenameTemplates, kind: TemplateKind) -> &mut String {
    match kind {
        TemplateKind::MovieFolder => &mut templates.movie_folder,
        TemplateKind::MovieFile => &mut templates.movie_file,
        TemplateKind::ShowFolder => &mut templates.show_folder,
        TemplateKind::SeasonFolder => &mut templates.season_folder,
        TemplateKind::EpisodeFile => &mut templates.episode_file,
    }
}

fn template_text(kind: TemplateKind) -> &'static str {
    match kind {
        TemplateKind::MovieFolder => "settings.movie_folder",
        TemplateKind::MovieFile => "settings.movie_file",
        TemplateKind::ShowFolder => "settings.show_folder",
        TemplateKind::SeasonFolder => "settings.season_folder",
        TemplateKind::EpisodeFile => "settings.episode_file",
    }
}

fn mistake_text(error: &TemplateError) -> String {
    match error {
        TemplateError::UnknownToken(token) => tr("settings.unknown_token", &[("token", token)]),
        TemplateError::TokenNotAllowed(token) => tr("settings.token_not_allowed", &[("token", token)]),
        TemplateError::BadPlaceholder(text) => tr("settings.bad_placeholder", &[("text", text)]),
        TemplateError::MissingBrace => t("settings.missing_brace").to_owned(),
        TemplateError::MissingEnd => t("settings.missing_end").to_owned(),
        TemplateError::MissingIf(text) => tr("settings.missing_if", &[("text", text)]),
        TemplateError::FolderInFileName => t("settings.folder_in_file").to_owned(),
    }
}
