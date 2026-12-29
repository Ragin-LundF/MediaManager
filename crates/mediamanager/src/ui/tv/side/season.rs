use gpui_kit::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;

use super::super::acts::Act;
use super::super::page::{ShowPage, Shown, go};
use super::super::season_name;
use super::{buttons, heading, paragraph, title};
use crate::app::commands;
use crate::app::edit_values::{date_text, provider_name};
use crate::app::i18n::{number, t, tr};
use crate::app::route::Route;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::copyable;
use crate::ui::widgets::media::{Fact, artwork_slots, facts, file_list};

const NAMES: f32 = 96.;

impl ShowPage {
    pub(super) fn about_season(
        &self,
        shown: &Shown,
        season_number: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(season) = self.seasons.season(season_number) else { return div().into_any_element() };
        let muted = theme(cx).colors.text_muted;
        let detail = self.season_detail(season_number);
        let name = season_name(season_number, detail.map_or("", |detail| &detail.metadata.title));
        let count = tr("tv.episodes", &[("a", &number(season.present)), ("b", &number(season.total))]);
        let target = self.target(shown.library, self.season_items(season), name.clone());
        let watch = Act::watch(!season.is_watched());
        let watch_button = PushButton::new("watch-season", watch.text())
            .with_icon(watch.icon())
            .hint(watch.obstacle(&target, cx).or((season.present == 0).then(|| t("tv.no_files"))))
            .on_click(move |_, window, cx| watch.run(&target, window, cx));
        let column = div()
            .pt(px(20.))
            .child(copyable("copy-side-title", title(&name, cx), name.clone()))
            .child(div().mt(px(6.)).text_color(muted).child(count));
        let Some(detail) = detail else {
            let hint = season_number.is_none().then(|| paragraph(t("tv.unnumbered_text")).mt(px(12.)));
            return column.children(hint).child(buttons().child(watch_button)).into_any_element();
        };
        let (item, data) = (ItemRef::Season(detail.id), &detail.metadata);
        let slots = [(ArtworkKind::Poster, "movie.poster", 132., 198.)];
        let artwork = artwork_slots(item, &detail.files, &slots, window, cx).into_any_element();
        let edit = PushButton::new("edit", t("bulk.edit"))
            .with_icon("pencil")
            .key("E")
            .hint(commands::read_only(cx))
            .on_click(move |_, window, cx| go(Route::Edit(item), window, cx));
        let mut about = Vec::new();
        about.extend(data.first_aired.map(|date| Fact::new(t("tv.aired"), date_text(date))));
        if !data.ids.is_empty() {
            let ids = data.ids.iter().map(|id| format!("{} {}", provider_name(&id.provider), id.value));
            about.push(Fact::new(t("field.ids"), ids.collect::<Vec<_>>().join(", ")));
        }
        column
            .child(div().mt(px(16.)).child(artwork))
            .children(data.plot.clone().map(|plot| paragraph(plot).mt(px(14.))))
            .child(buttons().child(edit).child(watch_button))
            .child(div().mt(px(16.)).child(facts("season", NAMES, about, cx)))
            .children((!detail.files.is_empty()).then(|| {
                div().child(heading(t("media.files"), cx)).child(file_list(&detail.files, None, &self.problems, cx))
            }))
            .into_any_element()
    }
}
