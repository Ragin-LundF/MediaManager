use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use mm_app::ShowDetail;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;
use mm_domain::metadata::PersonRole;
use mm_domain::tv::ShowStatus;

use super::super::code;
use super::super::page::ShowPage;
use super::{buttons, heading, inner_width, paragraph};
use crate::app::actions::Play;
use crate::app::commands;
use crate::app::edit_values::{date_text, id_link, names, provider_name};
use crate::app::i18n::{self, decimal, t, tr};
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::form::lock_text;
use crate::ui::widgets::media::{Fact, artwork_slots, facts, file_list, open_file};

const NAMES: f32 = 96.;
const MOST_ACTORS: usize = 12;

impl ShowPage {
    pub(super) fn about_show(&self, is_wide: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(detail) = self.detail() else { return div().into_any_element() };
        let data = &detail.show.metadata;
        let slots = [
            (ArtworkKind::Poster, "movie.poster", 61., 92.),
            (ArtworkKind::Fanart, "movie.backdrop", 163., 92.),
            (ArtworkKind::Clearlogo, "movie.logo", 112., 63.),
            (ArtworkKind::Banner, "tv.banner", 112., 63.),
        ];
        let artwork = artwork_slots(self.item(), &detail.show.files, &slots, window, cx).into_any_element();
        let next = self.seasons.next_to_watch().map(|row| {
            let text = tr("tv.play_next", &[("code", &code(row.number))]);
            PushButton::new("play", text)
                .with_icon("play")
                .when(is_wide, |button| button.key("P"))
                .hint(commands::read_only(cx))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Play), cx))
        });
        let mut about = facts_of(detail);
        let cast = data.cast.iter().take(MOST_ACTORS);
        let cast: Vec<Fact> =
            cast.map(|person| Fact::new(person.name.clone(), person.character.clone().unwrap_or_default())).collect();
        about.push(folder(detail));
        div()
            .pt(px(20.))
            .children(data.tagline.clone().map(|tagline| paragraph(tagline).mb(px(12.))))
            .child(artwork)
            .children(next.map(|next| buttons().child(next)))
            .child(heading(t("movie.details"), cx))
            .child(facts("show", NAMES, about, cx))
            .when(!cast.is_empty(), |column| {
                let half = inner_width(is_wide) / 2. - 8.;
                column.child(heading(t("field.cast"), cx)).child(facts("cast", half, cast, cx))
            })
            .children(data.plot.clone().map(|plot| div().child(heading(t("field.plot"), cx)).child(paragraph(plot))))
            .child(heading(t("media.files"), cx))
            .child(file_list(&detail.show.files, None, &self.problems, cx))
            .into_any_element()
    }
}

fn facts_of(detail: &ShowDetail) -> Vec<Fact> {
    let (show, data) = (&detail.show, &detail.show.metadata);
    let mut facts = Vec::new();
    let mut add = |name: &'static str, text: Option<String>| {
        facts.extend(text.filter(|text| !text.is_empty()).map(|text| Fact::new(name, text)));
    };
    add(t("field.original_title"), data.original_title.clone().filter(|original| *original != data.title));
    add(t("field.status"), data.status.map(|status| status_text(status).to_owned()));
    add(t("tv.first_aired"), data.first_aired.map(date_text));
    add(t("tv.network"), Some(data.studios.join(", ")));
    add(t("tv.creators"), Some(names(&data.crew, PersonRole::Creator).join(", ")));
    add(t("field.certification"), data.certification.as_ref().map(|certification| certification.value.clone()));
    let ratings = data.ratings.iter().map(|rating| {
        let max = if (rating.max - 10.).abs() < f32::EPSILON { String::new() } else { format!("/{}", rating.max) };
        format!("{} {}{max}", provider_name(&rating.provider), decimal(rating.value))
    });
    add(t("field.ratings"), Some(ratings.collect::<Vec<_>>().join(", ")));
    add(t("field.my_rating"), show.user_rating.map(decimal));
    add(t("field.note"), show.note.clone());
    add(t("field.tags"), Some(data.tags.join(", ")));
    add(t("library.added"), Some(i18n::date(show.added)));
    let locks = if show.locked.all {
        t("form.locked_as_a_whole").to_owned()
    } else {
        show.locked.fields.iter().map(|field| lock_text(*field)).collect::<Vec<_>>().join(", ")
    };
    add(t("movie.locked"), Some(locks));
    if !data.ids.is_empty() {
        facts.push(data.ids.iter().fold(Fact::links(t("field.ids")), |fact, id| {
            let text = format!("{} {}", provider_name(&id.provider), id.value);
            match id_link(id, ItemRef::Show(show.id)) {
                Some(link) => fact.link(text, move |_, cx| cx.open_url(&link)),
                None => fact.text(text),
            }
        }));
    }
    facts
}

fn folder(detail: &ShowDetail) -> Fact {
    let show = &detail.show;
    let path = show.folder.display().to_string();
    let fact = Fact::links(t("movie.folder"));
    match show.files.first().cloned() {
        Some(file) => fact.link(path, move |window, cx| open_file(&file, false, window, cx)),
        None => fact.text(path),
    }
}

pub fn status_text(status: ShowStatus) -> &'static str {
    match status {
        ShowStatus::Planned => t("tv.planned"),
        ShowStatus::Continuing => t("tv.continuing"),
        ShowStatus::Ended => t("tv.ended"),
        ShowStatus::Canceled => t("tv.canceled"),
    }
}
