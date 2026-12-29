use std::collections::HashMap;

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, SharedString,
    Styled as _, StyledImage as _, Window, div, img, px, relative,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileProblem, FileRole, MediaFile};
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId};
use mm_domain::metadata::PersonRole;
use mm_domain::rows::{AttentionFlag, EpisodeRow};
use mm_domain::tv::Episode;

use super::super::acts::{Act, more};
use super::super::page::{ShowPage, Shown, Subject, go};
use super::super::seasons::{State, state_of};
use super::super::{code, writes_nfo};
use super::{buttons, heading, padding, paragraph, side_width, title};
use crate::app::actions::Play;
use crate::app::commands;
use crate::app::edit_values::{date_text, names, provider_name};
use crate::app::i18n::{decimal, t, tr};
use crate::app::route::Route;
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, focus_ring, icon, segments};
use crate::ui::widgets::copyable;
use crate::ui::widgets::media::{
    Fact, facts, file_list, open_file, problem_text, stream_facts, version_names, versions,
};
use crate::ui::widgets::shelf::hole;

const NAMES: f32 = 96.;
const MOST_GUESTS: usize = 4;

impl ShowPage {
    pub(super) fn about_episode(
        &self,
        shown: &Shown,
        id: EpisodeId,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(block) = self.seasons.block_of(id) else { return div().into_any_element() };
        let episodes = self.seasons.rows(block);
        let Some(row) = episodes.iter().find(|row| row.id == id) else { return div().into_any_element() };
        let muted = theme(cx).colors.text_muted;
        let state = state_of(row, self.today);
        let episode = self.episode(id);
        let heading = if row.title.is_empty() {
            title(t("tv.no_title"), cx)
        } else {
            copyable("copy-side-title", title(&row.title, cx), row.title.clone())
        };
        let parts = (episodes.len() > 1).then(|| Self::parts(episodes, id, cx));
        let plot =
            episode.and_then(|episode| episode.metadata.plot.clone().or_else(|| episode.metadata.outline.clone()));
        let column = div()
            .child(still(row, state, is_wide, window, cx))
            .children(parts)
            .child(div().text_color(muted).child(code(row.number)))
            .child(heading.mt(px(3.)).mb(px(12.)));
        let items: Vec<ItemRef> = episodes.iter().map(|row| ItemRef::Episode(row.id)).collect();
        let target = self.target(shown.library, items, format!("{} {}", code(row.number), row.title));
        let edit = PushButton::new("edit", t("bulk.edit"))
            .with_icon("pencil")
            .when(is_wide, |button| button.key("E"))
            .hint(commands::read_only(cx))
            .on_click(move |_, window, cx| go(Route::Edit(ItemRef::Episode(id)), window, cx));

        if state != State::Present {
            let remove = (state == State::Gone).then(|| {
                PushButton::new("remove", Act::Remove.text())
                    .hint(Act::Remove.obstacle(&target, cx))
                    .on_click(move |_, window, cx| Act::Remove.run(&target, window, cx))
            });
            return column
                .child(paragraph(absence(row, state)))
                .children(plot.map(|plot| paragraph(plot).mt(px(12.)).text_color(muted)))
                .child(buttons().children(self.fill_hole(shown, row, state, cx)).child(edit).children(remove))
                .into_any_element();
        }

        let problem = episode.into_iter().flat_map(|episode| &episode.files);
        let problem = problem.into_iter().find_map(|file| Some((file, *self.problems.get(&file.id)?)));
        let watch = Act::watch(!self.seasons.blocks[block].is_watched);
        let is_locked = episode.is_some_and(|episode| episode.locked.all);
        let acts = vec![
            watch,
            Act::Numbers,
            Act::Nfo,
            Act::Rename,
            Act::Artwork,
            Act::Subtitle,
            Act::Check,
            Act::lock(!is_locked),
            Act::Trash,
        ];
        let play = PushButton::new("play", t("movie.play"))
            .quiet()
            .with_icon("play")
            .when(is_wide, |button| button.key("P"))
            .hint(commands::read_only(cx))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Play), cx));
        column
            .children(problem.map(|(file, problem)| damaged(file, problem, cx)))
            .children(plot.map(|plot| paragraph(plot).mb(px(14.))))
            .children(episode.map(|episode| facts("episode", NAMES, about(episode), cx)))
            .children(episode.and_then(|episode| nfo(row, episode, shown.library, cx)))
            .children(row.name_differs.then(|| lack("name-differs", "text-cursor-input", t("gap.name"), cx)))
            .child(buttons().child(edit).child(play).child(more("more-episode", acts, target, cx)))
            .children(episode.map(|episode| files(episode, shown.library, &self.problems, cx)))
            .into_any_element()
    }

    /// The episodes that share the file.
    fn parts(episodes: &[EpisodeRow], shown: EpisodeId, cx: &mut Context<Self>) -> Div {
        let page = cx.entity();
        let choices = episodes.iter().map(|row| {
            let (page, id) = (page.clone(), row.id);
            Segment::new(code(row.number), id == shown, move |_, cx| {
                page.update(cx, |page, cx| page.tell_about(Subject::Episode(id), cx));
            })
        });
        let count = tr("tv.one_file", &[("n", &episodes.len())]);
        div()
            .debug_selector(|| "parts".into())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .mb(px(14.))
            .child(segments("parts", t("tv.parts"), choices.collect(), cx))
            .child(div().text_color(theme(cx).colors.text_muted).child(count))
    }
}

/// The image of the episode from edge to edge, or the room for it.
fn still(row: &EpisodeRow, state: State, is_wide: bool, window: &Window, cx: &mut App) -> AnyElement {
    let theme = theme(cx);
    let item = ItemRef::Episode(row.id);
    let (width, margin) = (px(side_width(is_wide) - 1.), px(-padding(is_wide)));
    if let Some(image) = row.thumb {
        let picture = images::cover(image, width, window, cx);
        return Button::new("still")
            .debug_selector(|| "still".into())
            .accessibility_label(t("tv.change_image"))
            .relative()
            .mx(margin)
            .mb(px(16.))
            .w(width)
            .h(width * (9. / 16.))
            .overflow_hidden()
            .bg(theme.colors.sleeve)
            .focus_visible(|style| style.border_2().border_color(theme.colors.focus))
            .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover)))
            .on_click(move |_, window, cx| go(Route::Artwork(item, ArtworkKind::Thumb), window, cx))
            .into_any_element();
    }
    let (symbol, text) = match state {
        State::Present => ("image", t("tv.choose_image")),
        State::Missing => ("gap", ""),
        State::Gone => ("circle-alert", ""),
        State::Later => ("clock", ""),
        State::Unwanted => ("ban", ""),
    };
    let room = hole(px(0.), px(96.), symbol, text, cx).w_full();
    if state != State::Present {
        return room.mt(px(20.)).mb(px(16.)).into_any_element();
    }
    Button::new("still")
        .debug_selector(|| "still".into())
        .accessibility_label(text)
        .w_full()
        .mt(px(20.))
        .mb(px(16.))
        .rounded(theme.radius_case)
        .hover(|style| style.bg(theme.colors.hover))
        .focus_visible(|style| style.shadow(focus_ring(&theme)))
        .child(room)
        .on_click(move |_, window, cx| go(Route::Artwork(item, ArtworkKind::Thumb), window, cx))
        .into_any_element()
}

/// Why there is no file.
fn absence(row: &EpisodeRow, state: State) -> String {
    let date = row.first_aired.map(date_text);
    match (state, date) {
        (State::Unwanted, _) => t("tv.unwanted_text").to_owned(),
        (State::Gone, _) => t("tv.gone_text").to_owned(),
        (State::Later, Some(date)) => tr("tv.airs_on", &[("d", &date)]),
        (State::Later, None) => t("tv.no_date").to_owned(),
        (_, date) => tr("tv.missing_text", &[("d", &date.unwrap_or_default())]),
    }
}

fn about(episode: &Episode) -> Vec<Fact> {
    let data = &episode.metadata;
    let mut about = Vec::new();
    let mut add = |name: &'static str, text: Option<String>| {
        about.extend(text.filter(|text| !text.is_empty()).map(|text| Fact::new(name, text)));
    };
    add(t("tv.aired"), data.first_aired.map(date_text));
    add(t("sort.runtime"), data.runtime_minutes.map(|minutes| tr("tv.minutes", &[("n", &minutes)])));
    let ratings =
        data.ratings.iter().map(|rating| format!("{} {}", provider_name(&rating.provider), decimal(rating.value)));
    add(t("field.ratings"), Some(ratings.collect::<Vec<_>>().join(", ")));
    add(t("field.my_rating"), episode.user.rating.map(decimal));
    add(t("movie.director"), Some(names(&data.crew, PersonRole::Director).join(", ")));
    let guests = data.cast.iter().take(MOST_GUESTS).map(|person| person.name.as_str());
    add(t("tv.guests"), Some(guests.collect::<Vec<_>>().join(", ")));
    add(t("field.note"), episode.user.note.clone());
    let versions = versions(&episode.files);
    if versions.len() > 1 {
        add(t("tv.versions"), Some(version_names(&versions).join(", ")));
    }
    let info = versions.first().and_then(|version| version.first()).and_then(|file| file.info.as_ref());
    about.extend(info.map(stream_facts).into_iter().flatten());
    about
}

fn damaged(file: &MediaFile, problem: FileProblem, cx: &App) -> Div {
    let text = format!("{} {}", t("media.damaged"), problem_text(problem));
    let file = file.clone();
    let open = PushButton::new("open-folder", t("movie.fix_damaged_do"))
        .with_icon("folder-open")
        .hint(commands::read_only(cx))
        .on_click(move |_, window, cx| open_file(&file, false, window, cx));
    div()
        .mb(px(14.))
        .child(lack("damaged-video", "triangle-alert", text, cx))
        .child(div().flex().mt(px(8.)).child(open))
}

/// Says only when something is wrong.
fn nfo(row: &EpisodeRow, episode: &Episode, library: LibraryId, cx: &App) -> Option<Div> {
    let has_file = episode.files.iter().any(|file| file.role == FileRole::Nfo);
    let is_missing = row.attention.contains(&AttentionFlag::MissingNfo) || (!has_file && writes_nfo(library, cx));
    is_missing.then(|| lack("no-nfo", "file-text", t("gap.nfo"), cx))
}

fn lack(name: &'static str, symbol: &'static str, text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .debug_selector(|| name.into())
        .flex()
        .items_center()
        .gap(px(6.))
        .mt(px(14.))
        .line_height(relative(1.4))
        .text_color(theme(cx).colors.warn)
        .child(icon(symbol, px(16.)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

fn files(episode: &Episode, library: LibraryId, problems: &HashMap<MediaFileId, FileProblem>, cx: &App) -> Div {
    let owner = Some((library, ItemRef::Episode(episode.id)));
    div().child(heading(t("media.files"), cx)).child(file_list(&episode.files, owner, problems, cx))
}
