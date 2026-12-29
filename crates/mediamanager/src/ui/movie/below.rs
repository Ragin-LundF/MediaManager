//! Below the case: every file, and the facts that do not fit on the back.

use gpui_kit::{App, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px, relative};
use mm_domain::ids::ItemRef;
use mm_domain::movies::Movie;

use super::page::MoviePage;
use crate::app::edit_values::{date_text, id_link, provider_name};
use crate::app::i18n::{self, decimal, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::form::lock_text;
use crate::ui::widgets::media::{Fact, facts, file_list, open_file, source_text, stream_facts};

impl MoviePage {
    pub(super) fn below(&self, is_wide: bool, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let movie = self.movie()?;
        let theme = theme(cx);
        let heading = |key| {
            div()
                .mb(px(8.))
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h3 * theme.title_scale)
                .line_height(relative(1.2))
                .child(theme.title_case(t(key)))
        };
        let owner = Some((movie.library_id, ItemRef::Movie(movie.id)));
        let files =
            div().min_w_0().child(heading("media.files")).child(file_list(&movie.files, owner, &self.problems, cx));
        let streams = self.videos().first().and_then(|file| file.info.as_ref()).map(stream_facts);
        let mut details = details(movie, cx);
        details.extend(streams.into_iter().flatten());
        let details = div().min_w_0().child(heading("movie.details")).child(facts("details", 118., details, cx));
        let columns = div().flex().gap_x(px(32.)).gap_y(px(24.)).mt(px(24.)).w_full().max_w(px(1320.)).mx_auto();
        Some(if is_wide {
            columns.child(files.flex_1()).child(details.w(px(568.)).flex_none())
        } else {
            columns.flex_col().child(files).child(details)
        })
    }
}

fn details(movie: &Movie, cx: &App) -> Vec<Fact> {
    let data = &movie.metadata;
    let user = &movie.user;
    let mut facts = Vec::new();
    let mut add = |name: &'static str, text: Option<String>| {
        facts.extend(text.filter(|text| !text.is_empty()).map(|text| Fact::new(name, text)));
    };
    add(t("field.original_title"), data.original_title.clone().filter(|original| *original != data.title));
    add(t("field.release_date"), data.release_date.map(date_text));
    let ratings = data.ratings.iter().map(|rating| {
        let max = if (rating.max - 10.).abs() < f32::EPSILON { String::new() } else { format!("/{}", rating.max) };
        let value = if max.is_empty() { decimal(rating.value) } else { rating.value.to_string() };
        format!("{} {value}{max}", provider_name(&rating.provider))
    });
    add(t("field.ratings"), Some(ratings.collect::<Vec<_>>().join(", ")));
    add(t("field.my_rating"), user.rating.map(decimal));
    add(t("field.note"), user.note.clone());
    add(t("movie.last_played"), user.last_played.map(i18n::date));
    add(t("field.studios"), Some(data.studios.join(", ")));
    add(t("field.countries"), Some(data.countries.join(", ")));
    add(t("field.tags"), Some(data.tags.join(", ")));
    add(t("field.source"), movie.source.map(|source| source_text(source).to_owned()));
    add(t("library.added"), Some(i18n::date(movie.added)));
    let locks = if movie.locked.all {
        Some(t("form.locked_as_a_whole").to_owned())
    } else {
        Some(movie.locked.fields.iter().map(|field| lock_text(*field)).collect::<Vec<_>>().join(", "))
    };
    add(t("movie.locked"), locks);

    if !data.ids.is_empty() {
        let ids = data.ids.iter().fold(Fact::links(t("field.ids")), |fact, id| {
            let text = format!("{} {}", provider_name(&id.provider), id.value);
            match id_link(id, ItemRef::Movie(movie.id)) {
                Some(link) => fact.link(text, move |_, cx| cx.open_url(&link)),
                None => fact.text(text),
            }
        });
        facts.insert(0, ids);
    }
    facts.insert(0, folder(movie, cx));
    if !data.trailers.is_empty() {
        let trailers =
            data.trailers.iter().enumerate().fold(Fact::links(t("field.trailers")), |fact, (index, trailer)| {
                let name = if trailer.name.is_empty() {
                    tr("movie.trailer", &[("n", &(index + 1))])
                } else {
                    trailer.name.clone()
                };
                let url = trailer.url.clone();
                // Links come from files and providers: nothing but web pages is opened.
                if url.starts_with("https://") || url.starts_with("http://") {
                    fact.link(name, move |_, cx| cx.open_url(&url))
                } else {
                    fact.text(name)
                }
            });
        facts.push(trailers);
    }
    facts
}

fn folder(movie: &Movie, cx: &App) -> Fact {
    let root = LibraryData::global(cx).library(movie.library_id);
    let root = root.and_then(|library| library.roots.iter().find(|root| root.id == movie.root_id));
    let path = root.map_or(movie.folder.clone(), |root| root.path.join(&movie.folder));
    let fact = Fact::links(t("movie.folder"));
    match movie.files.first().cloned() {
        Some(file) => fact.link(path.display().to_string(), move |window: &mut Window, cx: &mut App| {
            open_file(&file, false, window, cx);
        }),
        None => fact.text(path.display().to_string()),
    }
}
