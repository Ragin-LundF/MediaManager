//! Renaming: the profiles with their templates, what these make of an example, and the unwanted files.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use mm_app::template::{Template, TemplateError, TemplateKind, example, tokens};
use mm_domain::profile::{RenameProfile, RenameTemplates};

use super::{Scope, scope_bar, shared};
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::settings::edits::{self, change_library, change_settings, settings};
use crate::ui::settings::row::{SettingRow, explanation, result_box, section};
use crate::ui::theme::theme;
use crate::ui::widgets::confirm;
use crate::ui::widgets::controls::{PushButton, Segment, icon, input, select};

const MOVIES: [TemplateKind; 2] = [TemplateKind::MovieFolder, TemplateKind::MovieFile];
const SERIES: [TemplateKind; 3] = [TemplateKind::ShowFolder, TemplateKind::SeasonFolder, TemplateKind::EpisodeFile];
const MUSIC: [TemplateKind; 3] = [TemplateKind::ArtistFolder, TemplateKind::AlbumFolder, TemplateKind::TrackFile];

pub struct RenamingPane {
    scope: Entity<Scope>,
    /// The profile on the page while the rules of all libraries are, `None` for the default. A library has its own choice.
    edited: Option<u32>,
    fields: Vec<(TemplateKind, Entity<InputState>)>,
    /// Name of the profile.
    name: Entity<InputState>,
    unwanted: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

/// Where the templates on the page are stored: in the rules, or in a profile that several libraries can use.
#[derive(Clone, Copy)]
struct Place {
    scope: Scope,
    named: Option<u32>,
}

impl Place {
    fn new(scope: Scope, edited: Option<u32>, cx: &App) -> Self {
        let named = match scope.0 {
            Some(id) => edits::library(id, cx).and_then(|library| library.rename_profile),
            None => edited,
        };
        Self { scope, named: named.filter(|id| profile(*id, cx).is_some()) }
    }

    fn templates(self, cx: &App) -> RenameTemplates {
        let named = self.named.and_then(|id| profile(id, cx));
        named.map_or_else(|| self.scope.profile(cx).templates, |named| named.templates.clone())
    }

    fn change(self, edit: impl Fn(&mut RenameTemplates) + 'static, cx: &mut App) {
        match self.named {
            Some(id) => change_profile(id, |profile| edit(&mut profile.templates), cx),
            None => self.scope.change(move |rules| edit(&mut rules.templates), cx),
        }
    }

    /// What the way back leads to: the shared rules, or for those the ones of the app. A profile has neither.
    fn origin(self, cx: &App) -> Option<RenameTemplates> {
        match (self.named, self.scope.0) {
            (Some(_), _) => None,
            (None, Some(_)) => Some(shared(cx).templates),
            (None, None) => Some(RenameTemplates::default()),
        }
    }
}

fn profile(id: u32, cx: &App) -> Option<&RenameProfile> {
    settings(cx).rename_profiles.iter().find(|profile| profile.id == id)
}

fn change_profile(id: u32, edit: impl FnOnce(&mut RenameProfile), cx: &mut App) {
    change_settings(cx, |settings| {
        if let Some(profile) = settings.rename_profiles.iter_mut().find(|profile| profile.id == id) {
            edit(profile);
        }
    });
}

impl RenamingPane {
    pub fn new(scope: Entity<Scope>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kinds = MOVIES.into_iter().chain(SERIES).chain(MUSIC);
        let fields: Vec<_> = kinds.map(|kind| (kind, cx.new(|cx| InputState::new(window, cx)))).collect();
        let name = cx.new(|cx| InputState::new(window, cx));
        let unwanted = cx.new(|cx| InputState::new(window, cx).placeholder("*.txt, *.url"));
        let all = fields.iter().map(|(_, state)| state).chain([&name, &unwanted]);
        let mut subscriptions: Vec<_> = all
            .map(|state| {
                cx.subscribe(state, |pane: &mut Self, _, event, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        pane.save(cx);
                    }
                    cx.notify();
                })
            })
            .collect();
        subscriptions.push(cx.observe_in(&scope, window, |pane, _, window, cx| pane.fill(window, cx)));
        // The window can close while somebody types.
        subscriptions.push(cx.on_release(|pane, cx| pane.save(cx)));
        let mut pane = Self { scope, edited: None, fields, name, unwanted, _subscriptions: subscriptions };
        pane.fill(window, cx);
        pane
    }

    fn place(&self, cx: &App) -> Place {
        Place::new(*self.scope.read(cx), self.edited, cx)
    }

    /// Shows what is stored.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.place(cx);
        let mut templates = place.templates(cx);
        let name = place.named.and_then(|id| profile(id, cx)).map_or_default(|profile| profile.name.clone());
        let mut texts = vec![(&self.name, name), (&self.unwanted, templates.unwanted_files.join(", "))];
        texts.extend(self.fields.iter().map(|(kind, state)| (state, std::mem::take(of(&mut templates, *kind)))));
        for (state, text) in texts {
            state.update(cx, |state, cx| {
                if state.value() != text {
                    state.set_value(text, window, cx);
                }
            });
        }
        cx.notify();
    }

    /// Stores what is new and has no mistake. Half a template is often valid too, so this waits until the user is done
    /// with a field.
    fn save(&self, cx: &mut App) {
        let place = self.place(cx);
        let mut stored = place.templates(cx);
        for (kind, state) in &self.fields {
            let (kind, text) = (*kind, state.read(cx).value().to_string());
            if *of(&mut stored, kind) != text && Template::parse(kind, &text).is_ok() {
                place.change(move |templates| text.clone_into(of(templates, kind)), cx);
            }
        }
        let unwanted = patterns(&self.unwanted.read(cx).value());
        if unwanted != stored.unwanted_files {
            place.change(move |templates| templates.unwanted_files.clone_from(&unwanted), cx);
        }
        let name = self.name.read(cx).value().trim().to_owned();
        if let Some(id) = place.named
            && !name.is_empty()
            && profile(id, cx).is_some_and(|profile| profile.name != name)
        {
            change_profile(id, |profile| profile.name = name, cx);
        }
    }

    fn input(&self, kind: TemplateKind) -> &Entity<InputState> {
        let field = self.fields.iter().find(|(known, _)| *known == kind);
        &field.expect("every template has a field").1
    }

    fn typed(&self, kind: TemplateKind, cx: &App) -> SharedString {
        self.input(kind).read(cx).value()
    }

    fn change(&mut self, edit: impl Fn(&mut RenameTemplates) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        self.place(cx).change(edit, cx);
        self.fill(window, cx);
    }

    /// Lets the library, or this page, use another profile.
    fn choose(&mut self, id: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        match self.scope.read(cx).0 {
            Some(library) => change_library(library, move |library| library.rename_profile = id, cx),
            None => self.edited = id,
        }
        self.fill(window, cx);
    }

    /// Adds a profile that starts as a copy of what is on the page.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let templates = self.place(cx).templates(cx);
        // An old number could still be the choice of a library.
        let used = LibraryData::global(cx).libraries().iter().filter_map(|library| library.rename_profile);
        let id = settings(cx).rename_profiles.iter().map(|profile| profile.id).chain(used).max().unwrap_or(0) + 1;
        let name = tr("settings.profile_name", &[("n", &number(id as usize))]);
        change_settings(cx, |settings| settings.rename_profiles.push(RenameProfile { id, name, templates }));
        self.choose(Some(id), window, cx);
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    /// Libraries that use the profile get the templates of their rules again.
    fn delete(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let using = LibraryData::global(cx).libraries().iter().filter(|library| library.rename_profile == Some(id));
        for library in using.map(|library| library.id).collect::<Vec<_>>() {
            change_library(library, |library| library.rename_profile = None, cx);
        }
        change_settings(cx, |settings| settings.rename_profiles.retain(|profile| profile.id != id));
        self.fill(window, cx);
    }

    fn profile_row(&self, cx: &mut Context<Self>) -> SettingRow {
        let named = self.place(cx).named;
        let view = cx.entity();
        let choice = |text: String, id: Option<u32>| {
            let view = view.clone();
            Segment::new(text, named == id, move |window, cx| {
                view.update(cx, |pane, cx| pane.choose(id, window, cx));
            })
        };
        let profiles =
            settings(cx).rename_profiles.iter().map(|profile| choice(profile.name.clone(), Some(profile.id)));
        let choices = std::iter::once(choice(t("settings.default_profile").to_owned(), None)).chain(profiles).collect();
        let key = "settings.rename_profile";
        let detail = if named.is_some() { "settings.named_profile_detail" } else { "settings.rename_profile_detail" };
        let add = PushButton::new("add-profile", t("settings.add_profile"))
            .on_click(cx.listener(|pane, _, window, cx| pane.add(window, cx)));
        let row = SettingRow::new(key)
            .detail(t(detail))
            .control(div().flex().gap(px(8.)).child(select("rename-profile", t(key), choices, cx)).child(add));
        let Some(id) = named else { return row };
        let delete = PushButton::new("delete-profile", t("settings.delete_profile")).quiet().on_click(cx.listener(
            move |pane, _, window, cx| {
                let view = cx.entity();
                let name = profile(id, cx).map_or_default(|profile| profile.name.clone());
                pane.save(cx);
                confirm(
                    tr("settings.delete_profile_ask", &[("name", &name)]),
                    t("settings.delete_profile_text"),
                    t("settings.delete_profile"),
                    true,
                    move |window, cx| view.update(cx, |pane, cx| pane.delete(id, window, cx)),
                    window,
                    cx,
                );
            },
        ));
        let name = div()
            .debug_selector(|| "profile-name".into())
            .flex_1()
            .child(input(&self.name, cx).aria_label(t("settings.profile_label")));
        row.below(div().flex().gap(px(8.)).child(name).child(delete))
    }

    fn unwanted_row(&self, cx: &mut Context<Self>) -> SettingRow {
        let key = "settings.unwanted_files";
        let place = self.place(cx);
        let origin = place.origin(cx).map(|origin| origin.unwanted_files);
        let differs = origin.as_ref().is_some_and(|origin| *origin != place.templates(cx).unwanted_files);
        let view = cx.entity();
        SettingRow::new(key)
            .detail(t("settings.unwanted_files_detail"))
            .own_value(differs, move |window, cx| {
                let origin = origin.clone().unwrap_or_default();
                view.update(cx, |pane, cx| {
                    pane.change(move |templates| templates.unwanted_files.clone_from(&origin), window, cx);
                });
            })
            .below(input(&self.unwanted, cx).aria_label(t(key)))
    }

    fn field(&self, kind: TemplateKind, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.input(kind).clone();
        let key = template_text(kind);
        let place = self.place(cx);
        let origin = place.origin(cx).map(|mut origin| std::mem::take(of(&mut origin, kind)));
        let differs = origin.as_ref().is_some_and(|origin| origin != of(&mut place.templates(cx), kind));
        let mistake = Template::parse(kind, &state.read(cx).value()).err();
        let pane = cx.entity();
        let row = SettingRow::new(key)
            .problem(mistake.as_ref().map(mistake_text))
            .own_value(differs, move |window, cx| {
                let origin = origin.clone().unwrap_or_default();
                pane.update(cx, |pane, cx| {
                    pane.change(move |templates| origin.clone_into(of(templates, kind)), window, cx);
                });
            })
            .control(token_menu(kind, state.clone(), cx.weak_entity(), cx))
            .below(input(&state, cx).aria_label(t(key)));
        if state.read(cx).value().trim().is_empty() { row.detail(t("settings.template_empty")) } else { row }
    }

    /// The path of an example, as the templates stand in the fields.
    fn result(&self, kinds: &[TemplateKind], cx: &App) -> impl IntoElement + use<> {
        let mut templates = self.place(cx).templates(cx);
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
        let (symbol, ending) =
            if *file == TemplateKind::TrackFile { ("music", "flac") } else { ("clapperboard", "mkv") };
        result_box(cx)
            .debug_selector(|| "template result".into())
            .mt(px(16.))
            .child(div().mb(px(6.)).font_weight(FontWeight::BOLD).child(t("settings.result")))
            .children(folders)
            .child(path_line(kinds.len() - 1, symbol, format!("{}.{ending}", name(*file))))
    }
}

impl Render for RenamingPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(scope_bar(&self.scope, cx))
            .child(self.profile_row(cx))
            .child(section(t("settings.movies"), cx))
            .children(MOVIES.map(|kind| self.field(kind, cx)))
            .child(self.result(&MOVIES, cx))
            .child(section(t("settings.series"), cx))
            .children(SERIES.map(|kind| self.field(kind, cx)))
            .child(self.result(&SERIES, cx))
            .child(section(t("settings.music"), cx))
            .children(MUSIC.map(|kind| self.field(kind, cx)))
            .child(self.result(&MUSIC, cx))
            .child(section(t("settings.after_rename"), cx))
            .child(self.unwanted_row(cx))
            .child(explanation(t("settings.template_help"), cx).mt(px(16.)))
    }
}

/// The names in a list with commas.
fn patterns(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|pattern| !pattern.is_empty()).map(str::to_owned).collect()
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
        TemplateKind::ArtistFolder => &mut templates.artist_folder,
        TemplateKind::AlbumFolder => &mut templates.album_folder,
        TemplateKind::TrackFile => &mut templates.track_file,
    }
}

fn template_text(kind: TemplateKind) -> &'static str {
    match kind {
        TemplateKind::MovieFolder => "settings.movie_folder",
        TemplateKind::MovieFile => "settings.movie_file",
        TemplateKind::ShowFolder => "settings.show_folder",
        TemplateKind::SeasonFolder => "settings.season_folder",
        TemplateKind::EpisodeFile => "settings.episode_file",
        TemplateKind::ArtistFolder => "settings.artist_folder",
        TemplateKind::AlbumFolder => "settings.album_folder",
        TemplateKind::TrackFile => "settings.track_file",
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
