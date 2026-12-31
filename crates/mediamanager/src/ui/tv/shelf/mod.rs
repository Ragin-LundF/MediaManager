//! The left part of the page: the head of the show and a shelf per season. Only lines in sight are drawn.

mod block;
mod card;
mod lines;

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::v_virtual_list;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Styled, Window, div, px, relative, rems,
};
use mm_domain::ids::ItemRef;
use mm_domain::tv::ShowStatus;

use super::acts::{Act, fill, more};
use super::page::{ShowPage, Shown, Subject};
use super::seasons::{SPECIALS, Season};
use super::side::side_width;
use super::{library_color, season_name};
use crate::app::i18n::{decimal, number, t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, focus_ring, icon};
use crate::ui::widgets::copyable;
use crate::ui::widgets::shelf::{board, poster_or_sleeve};
use crate::ui::{RAIL_WIDTH, images};
use block::{Look, block};
pub use lines::Lines;
use lines::{BLOCK_GAP, INSET, Line, RISE};

/// Space around the shelves.
const SIDE: f32 = 24.;
const POSTER_WIDTH: f32 = 132.;
/// The text beside the poster needs this at least; it grows with the text size.
const HEAD_REMS: f32 = 13.;
const BELOW_HEAD: f32 = 22.;
const MOST_GENRES: usize = 2;
/// Heights of the band on the episodes, so that each season looks like a box of its own.
const BANDS: [f32; 3] = [6., 12., 9.];

const MENU: [Act; 12] = [
    Act::Edit,
    Act::Watched,
    Act::NotWatched,
    Act::Numbers,
    Act::Nfo,
    Act::Rename,
    Act::Artwork,
    Act::Subtitles,
    Act::Check,
    Act::Lock,
    Act::Unlock,
    Act::Trash,
];

impl ShowPage {
    pub(super) fn shelf(
        &mut self,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lines = self.lay_out(is_wide, window, cx);
        let sizes = Rc::clone(&lines.sizes);
        let list = v_virtual_list(cx.entity(), "seasons", sizes, move |page, range, window, cx| {
            let Some(shown) = page.shown(cx) else { return Vec::new() };
            range
                .map(|line| match &lines.list[line] {
                    Line::Head => page.head(&shown, is_wide, window, cx).into_any_element(),
                    Line::Season(index) => page.heading(&shown, *index, cx).into_any_element(),
                    Line::Blocks(blocks) => page.blocks(&shown, blocks.clone(), window, cx).into_any_element(),
                })
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.scroll);
        let page = cx.entity();
        div()
            .focus_area("seasons-page", t("duplicates.episodes"), &self.blocks_focus)
            .debug_selector(|| "seasons".into())
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(list)
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
            .context_menu(move |menu, _, cx| {
                let page = page.read(cx);
                let Some(shown) = page.shown(cx).filter(|_| !page.selection.is_empty()) else { return menu };
                let target = page.selected(&shown);
                let is_one = target.items.len() == 1;
                let acts: Vec<Act> = MENU.into_iter().filter(|act| is_one || *act != Act::Edit).collect();
                fill(menu, &acts, &target, cx)
            })
    }

    /// Lays the lines out anew after a change of width, text size or episodes.
    fn lay_out(&mut self, is_wide: bool, window: &Window, cx: &Context<Self>) -> Rc<Lines> {
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH - side_width(is_wide) - 2. * SIDE;
        let text = f32::from(rems(HEAD_REMS).to_pixels(window.rem_size()));
        let head = text.max(POSTER_WIDTH * 1.5) + BELOW_HEAD;
        let board = f32::from(theme(cx).board_height);
        if let Some(lines) = self.lines.as_ref().filter(|lines| lines.fit(width, head, board)) {
            return Rc::clone(lines);
        }
        let lines = Rc::new(Lines::new(&self.seasons, width, head, board));
        self.lines = Some(Rc::clone(&lines));
        lines
    }

    fn head(&self, shown: &Shown, is_wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let color = library_color(shown.library, cx);
        let poster = poster_or_sleeve(&shown.title, color, px(POSTER_WIDTH), window, cx);
        let plot = self.detail().and_then(|detail| {
            let data = &detail.show.metadata;
            data.plot.clone().or_else(|| data.outline.clone())
        });
        let title = Button::new("show-title")
            .debug_selector(|| "show-title".into())
            .accessibility_label(shown.title.name().to_owned())
            .max_w_full()
            .rounded(theme.radius_control)
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(
                div()
                    .min_w_0()
                    .text_left()
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(if is_wide { theme.text.h1 } else { theme.text.h2 } * theme.title_scale)
                    .line_height(relative(1.1))
                    .line_clamp(2)
                    .child(theme.title_case(shown.title.name())),
            )
            .on_click(cx.listener(|page, _, _, cx| page.tell_about(Subject::Show, cx)));
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(copyable("copy-title", title, shown.title.name().to_owned()))
            .child(self.facts(shown, cx))
            .children(plot.map(|plot| {
                div()
                    .mt(px(12.))
                    .max_w(px(640.))
                    .line_height(relative(1.5))
                    .text_color(theme.colors.text_muted)
                    .line_clamp(3)
                    .child(plot)
            }));
        div()
            .flex()
            .w_full()
            .h_full()
            .px(px(SIDE))
            .pb(px(BELOW_HEAD))
            .gap(px(22.))
            .child(div().flex_none().child(poster.shadow(theme.shadow_case.clone())))
            .child(text)
    }

    /// Years, genres, seasons, episodes, rating and what was watched.
    fn facts(&self, shown: &Shown, cx: &Context<Self>) -> Div {
        let theme = theme(cx);
        let title = &shown.title;
        let data = self.detail().map(|detail| &detail.show.metadata);
        let ended = data.and_then(|data| data.ended).map(time::Date::year);
        let goes_on = data.is_some_and(|data| data.status == Some(ShowStatus::Continuing));
        let years = title.year().map(|year| match ended {
            Some(ended) if ended != i32::from(year) => format!("{year} – {ended}"),
            None if goes_on => format!("{year} –"),
            _ => year.to_string(),
        });
        let seasons = match self.seasons.season_count() {
            0 => None,
            1 => Some(t("tv.one_season").to_owned()),
            count => Some(tr("tv.seasons", &[("n", &count)])),
        };
        let sum = |count: fn(&Season) -> usize| self.seasons.sum(count);
        let (present, total, watched) =
            (sum(|season| season.present), sum(|season| season.total), sum(|season| season.watched));
        let episodes = tr("tv.episodes", &[("a", &number(present)), ("b", &number(total))]);
        let genres = title.genres().iter().take(MOST_GENRES).cloned().collect::<Vec<_>>().join(", ");
        let rating = title.rating().map(|rating| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(icon("star", px(16.)))
                .child(div().font_weight(FontWeight::BOLD).child(decimal(rating)))
        });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_x(px(18.))
            .gap_y(px(4.))
            .mt(px(10.))
            .children(years.map(|years| div().font_weight(FontWeight::BOLD).child(years)))
            .children(Some(genres).filter(|genres| !genres.is_empty()))
            .children(seasons)
            .when(total > 0, |row| row.child(episodes))
            .children(rating)
            .children(watched_text(watched, present).map(|text| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(theme.colors.text_muted)
                    .child(icon("eye", px(16.)))
                    .child(text)
            }))
    }

    fn heading(&self, shown: &Shown, index: usize, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let Some(season) = self.seasons.list.get(index) else { return div() };
        let number_of = season.number;
        let detail = self.season_detail(number_of);
        let name = season_name(number_of, detail.map_or("", |detail| &detail.metadata.title));
        let is_told = self.subject == Subject::Season(number_of);
        let title = Button::new(("season", index))
            .debug_selector(|| format!("season-{index}"))
            .accessibility_label(name.clone())
            .selected(is_told)
            .min_w_0()
            .h(px(28.))
            .rounded(theme.radius_control)
            .when(is_told, Styled::underline)
            .hover(|style| style.text_color(theme.colors.accent_ink))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(theme.text.h3 * theme.title_scale)
                    .child(theme.title_case(&name)),
            )
            .on_click(cx.listener(move |page, _, _, cx| page.tell_about(Subject::Season(number_of), cx)));
        let muted = || div().flex().flex_none().items_center().gap(px(5.)).text_color(theme.colors.text_muted);
        let is_numbered = number_of.is_some();
        let count = tr("common.of", &[("a", &number(season.present)), ("b", &number(season.total))]);
        let items = self.season_items(season);
        let target = self.target(shown.library, items, format!("{} {name}", shown.title.name()));
        let watch = Act::watch(!season.is_watched());
        let is_locked = detail.is_some_and(|detail| detail.locked.all);
        let mut acts =
            vec![Act::Nfo, Act::Rename, Act::Artwork, Act::Subtitles, Act::Check, Act::lock(!is_locked), Act::Trash];
        if detail.is_some() {
            acts.insert(0, Act::Edit);
        }
        let watch_button = {
            let target = target.clone();
            let text = watched_text(season.watched, season.present);
            PushButton::new(("watch", index), text.unwrap_or_else(|| t("facet.not_watched").to_owned()))
                .quiet()
                .with_icon("eye")
                .muted(season.watched == 0)
                .tip(watch.text())
                .hint(watch.obstacle(&target, cx))
                .on_click(move |_, window, cx| watch.run(&target, window, cx))
        };
        div()
            .flex()
            .items_center()
            .w_full()
            .gap(px(12.))
            .px(px(SIDE))
            .child(title)
            .when(is_numbered, |line| line.child(muted().child(count)))
            .children(is_numbered.then(|| self.season_state(season, cx)))
            .child(div().flex_1())
            .when(season.present > 0, |line| {
                line.child(div().flex().flex_none().child(watch_button).child(more(
                    ("more-season", index),
                    acts,
                    target,
                    cx,
                )))
            })
    }

    #[expect(clippy::unused_self, reason = "belongs to the heading")]
    fn season_state(&self, season: &Season, cx: &Context<Self>) -> Div {
        let theme = theme(cx);
        let line = div().flex().flex_none().items_center().gap(px(5.)).text_color(theme.colors.text_muted);
        let is_special = season.number == Some(SPECIALS);
        match season.missing {
            // "10 of 10" says it already.
            0 if season.present == season.total => line,
            0 => line.child(t("tv.still_airing")),
            // Hardly anybody has all specials.
            _ if is_special => line,
            1 => line.text_color(theme.colors.warn).child(icon("gap", px(16.))).child(t("fix.missing_one")),
            count => {
                let text = tr("fix.missing", &[("n", &number(count))]);
                line.text_color(theme.colors.warn).child(icon("gap", px(16.))).child(text)
            }
        }
    }

    /// The season itself, or its files when nothing else is known of it.
    pub(super) fn season_items(&self, season: &Season) -> Vec<ItemRef> {
        match self.season_detail(season.number) {
            Some(detail) => vec![ItemRef::Season(detail.id)],
            None => self.seasons.items(season.blocks.clone()),
        }
    }

    fn blocks(&self, shown: &Shown, blocks: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = shown.title.spine.or_else(|| images::spine_colors(shown.title.poster()?, window, cx));
        let paint = if let Some(colors) = colors {
            (colors.background.into(), colors.band.into(), colors.ink.into())
        } else {
            let theme = theme(cx);
            (library_color(shown.library, cx), theme.on_library().opacity(0.35), theme.on_library())
        };
        let season = self.seasons.list.iter().position(|season| season.blocks.contains(&blocks.start));
        let season_is_watched = season.is_some_and(|index| self.seasons.list[index].is_watched());
        let has_keyboard = self.blocks_focus.is_focused(window);
        let mut row = div().flex().gap(px(BLOCK_GAP)).px(px(INSET)).pt(px(RISE));
        for index in blocks {
            let place = &self.seasons.blocks[index];
            let episodes = self.seasons.rows(index);
            let look = Look {
                state: place.state,
                paint,
                band: BANDS[season.unwrap_or_default() % BANDS.len()],
                is_chosen: matches!(self.subject, Subject::Episode(id) if episodes.iter().any(|row| row.id == id)),
                is_selected: self.is_selected(index),
                is_focused: has_keyboard && self.cursor == index,
                shows_watched: place.is_watched && !season_is_watched,
            };
            let block = block(("block", index), episodes, &look, window, cx).on_click(cx.listener(
                move |page, event: &ClickEvent, window, cx| page.click(index, event.modifiers(), window, cx),
            ));
            row = row.child(
                div()
                    .debug_selector(|| format!("block-{index}"))
                    .flex_none()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |page, _, _, cx| page.choose_for_menu(index, cx)),
                    )
                    .child(block),
            );
        }
        div().px(px(SIDE)).child(row).child(board(cx))
    }
}

/// `None` when nothing was watched.
fn watched_text(watched: usize, present: usize) -> Option<String> {
    match watched {
        0 => None,
        _ if watched == present => Some(t("facet.is_watched").to_owned()),
        _ => Some(tr("tv.watched", &[("a", &number(watched)), ("b", &number(present))])),
    }
}
