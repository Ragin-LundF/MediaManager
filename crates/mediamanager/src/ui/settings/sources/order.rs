//! Which source says what, when several know a title.

use gpui_kit::{App, InteractiveElement as _, ParentElement as _, Styled as _, div, px};
use mm_domain::metadata::Provider;
use mm_domain::settings::ScrapeSettings;

use crate::app::edit_values::provider_name;
use crate::app::i18n::t;
use crate::ui::settings::edits::change_settings;
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::{Segment, select};

const MOVIES: [Provider; 2] = [Provider::Tmdb, Provider::Tvdb];
const SERIES: [Provider; 3] = [Provider::Tmdb, Provider::Tvdb, Provider::Tvmaze];
const MUSIC: [Provider; 3] = [Provider::MusicBrainz, Provider::TheAudioDb, Provider::Discogs];
/// `TVmaze` has only English texts.
const TEXTS: [Provider; 2] = [Provider::Tmdb, Provider::Tvdb];
const ARTWORK: [Provider; 3] = [Provider::Tmdb, Provider::FanartTv, Provider::Tvdb];
const RATINGS: [Provider; 4] = [Provider::Imdb, Provider::Tmdb, Provider::RottenTomatoes, Provider::Metacritic];

type Change<T> = fn(&mut ScrapeSettings, T);

pub fn rows(scrape: &ScrapeSettings, cx: &App) -> [SettingRow; 6] {
    [
        order(
            "settings.movie_source",
            &MOVIES,
            &scrape.movie_providers,
            |scrape, new| scrape.movie_providers = new,
            cx,
        ),
        order("settings.series_source", &SERIES, &scrape.tv_providers, |scrape, new| scrape.tv_providers = new, cx),
        order("settings.music_source", &MUSIC, &scrape.music_providers, |scrape, new| scrape.music_providers = new, cx)
            .detail(t("settings.music_source_detail")),
        preferred(
            "settings.text_source",
            Some("settings.main_source"),
            &TEXTS,
            scrape.text_provider.as_ref(),
            |scrape, new| scrape.text_provider = new,
            cx,
        )
        .detail(t("settings.text_source_detail")),
        preferred("settings.artwork_source", None, &ARTWORK, scrape.artwork_providers.first(), put_first, cx)
            .detail(t("settings.artwork_source_detail")),
        preferred(
            "settings.main_rating",
            Some("settings.main_source"),
            &RATINGS,
            scrape.main_rating.as_ref(),
            |scrape, new| scrape.main_rating = new,
            cx,
        )
        .detail(t("settings.main_rating_detail")),
    ]
}

fn put_first(scrape: &mut ScrapeSettings, provider: Option<Provider>) {
    scrape.artwork_providers.retain(|known| Some(known) != provider.as_ref());
    scrape.artwork_providers.splice(..0, provider);
}

/// One control for each source in use, and one to add another.
fn order(
    title: &'static str,
    offered: &'static [Provider],
    current: &[Provider],
    change: Change<Vec<Provider>>,
    cx: &App,
) -> SettingRow {
    let current: Vec<Provider> = current.iter().filter(|provider| offered.contains(provider)).cloned().collect();
    let controls = (0..offered.len().min(current.len() + 1)).map(|place| {
        let choice = |provider: Option<&Provider>| {
            let new = with(&current, place, provider);
            let text = provider.map_or(t("settings.no_source"), provider_name).to_owned();
            Segment::new(text, current.get(place) == provider, move |_, cx| {
                change_settings(cx, |settings| change(&mut settings.scrape, new.clone()));
            })
        };
        // The first one cannot be left out.
        let none = (place > 0).then(|| choice(None));
        let label = if place == 0 { t(title) } else { t("settings.next_source") };
        let choices = none.into_iter().chain(offered.iter().map(|provider| choice(Some(provider)))).collect();
        div().id(("place", place)).child(select(title, label, choices, cx))
    });
    let controls = div().flex().flex_none().gap(px(8.)).children(controls);
    SettingRow::new(title).detail(t("settings.source_order_detail")).control(controls)
}

/// `current` with another provider at `place`. One that is there already changes places.
fn with(current: &[Provider], place: usize, provider: Option<&Provider>) -> Vec<Provider> {
    let mut new = current.to_vec();
    match provider {
        None if place < new.len() => _ = new.remove(place),
        None => {}
        Some(provider) => match (new.iter().position(|known| known == provider), place < new.len()) {
            (Some(old), true) => new.swap(old, place),
            (Some(_), false) => {}
            (None, true) => new[place] = provider.clone(),
            (None, false) => new.push(provider.clone()),
        },
    }
    new
}

/// `none`: the text for no choice, where that is one.
fn preferred(
    title: &'static str,
    none: Option<&'static str>,
    offered: &[Provider],
    current: Option<&Provider>,
    change: Change<Option<Provider>>,
    cx: &App,
) -> SettingRow {
    let choice = |provider: Option<&Provider>, text: String| {
        let new = provider.cloned();
        Segment::new(text, current == provider, move |_, cx| {
            change_settings(cx, |settings| change(&mut settings.scrape, new.clone()));
        })
    };
    let none = none.map(|text| choice(None, t(text).to_owned()));
    let offered = offered.iter().map(|provider| choice(Some(provider), provider_name(provider).to_owned()));
    SettingRow::new(title).control(select(title, t(title), none.into_iter().chain(offered).collect(), cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_is_in_the_order_once() {
        use Provider::{Tmdb, Tvdb, Tvmaze};
        let current = [Tmdb, Tvmaze];
        assert_eq!(with(&current, 0, Some(&Tvmaze)), [Tvmaze, Tmdb]);
        assert_eq!(with(&current, 0, Some(&Tvdb)), [Tvdb, Tvmaze]);
        assert_eq!(with(&current, 2, Some(&Tvdb)), [Tmdb, Tvmaze, Tvdb]);
        assert_eq!(with(&current, 2, Some(&Tmdb)), current);
        assert_eq!(with(&current, 1, None), [Tmdb]);
        assert_eq!(with(&current, 2, None), current);
    }

    #[test]
    fn another_first_source_of_artwork_keeps_the_rest() {
        let mut scrape = ScrapeSettings::default();
        put_first(&mut scrape, Some(Provider::FanartTv));
        assert_eq!(scrape.artwork_providers, [Provider::FanartTv, Provider::Tmdb]);
        put_first(&mut scrape, Some(Provider::Tvdb));
        assert_eq!(scrape.artwork_providers, [Provider::Tvdb, Provider::FanartTv, Provider::Tmdb]);
    }
}
