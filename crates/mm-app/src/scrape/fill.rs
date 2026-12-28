//! Puts together what two sources say about the same title.

use std::collections::HashMap;

use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{Provider, Rating};
use mm_domain::scraped::{ScrapedEpisode, ScrapedSeason};
use mm_domain::tv::EpisodeNumber;
use mm_providers::is_generic_name;

use super::Fetched;
use crate::edit::Fields;

/// Sources differ by a day where a broadcast was around midnight.
const SAME_EPISODE_DAYS: i64 = 1;

/// How the second source is used.
#[derive(Clone, Copy)]
pub struct Use {
    /// It fills what is empty.
    pub metadata: bool,
    /// Its titles and plots are better than those there are.
    pub texts: bool,
    pub images: bool,
}

/// Fills what is empty in `found` and puts the images of `more` behind those there are.
pub fn merge(found: &mut Fetched, more: Fetched, how: Use) {
    /// Movies and shows have the same fields for it.
    macro_rules! fill {
        ($found:expr, $more:expr) => {{
            let (found, mut more) = ($found, $more);
            if how.texts {
                let is_original = Some(&more.title) == more.original_title.as_ref();
                let is_translated = found.original_title.as_ref().is_some_and(|original| *original != found.title);
                if !more.title.is_empty() && !(is_original && is_translated) {
                    found.title.clone_from(&more.title);
                }
                if more.plot.is_some() {
                    (found.plot, found.outline) = (more.plot.take(), more.outline.take());
                }
                found.tagline = more.tagline.take().or(found.tagline.take());
            }
            if how.metadata {
                ratings(&mut found.ratings, std::mem::take(&mut more.ratings));
                more.keep_filled(std::mem::take(found));
                *found = more;
            }
        }};
    }
    match (found, more) {
        (Fetched::Movie(found), Fetched::Movie(more)) => {
            images(&mut found.artwork, more.artwork, how);
            fill!(&mut found.metadata, more.metadata);
        }
        (Fetched::Show(found), Fetched::Show(more)) => {
            images(&mut found.artwork, more.artwork, how);
            fill!(&mut found.metadata, more.metadata);
            seasons(&mut found.seasons, more.seasons, how);
            episodes(&mut found.episodes, more.episodes, how);
        }
        _ => {}
    }
}

fn images(found: &mut Vec<ArtworkCandidate>, more: Vec<ArtworkCandidate>, how: Use) {
    if how.images {
        found.extend(more);
    }
}

fn seasons(found: &mut Vec<ScrapedSeason>, more: Vec<ScrapedSeason>, how: Use) {
    for new in more {
        let position = found.iter().position(|season| season.number == new.number).unwrap_or_else(|| {
            found.push(ScrapedSeason { number: new.number, ..ScrapedSeason::default() });
            found.len() - 1
        });
        let season = &mut found[position];
        images(&mut season.artwork, new.artwork, how);
        let mut more = new.metadata;
        if how.texts {
            if !more.title.is_empty() {
                season.metadata.title.clone_from(&more.title);
            }
            season.metadata.plot = more.plot.take().or(season.metadata.plot.take());
        }
        if how.metadata {
            more.keep_filled(std::mem::take(&mut season.metadata));
            season.metadata = more;
        }
    }
}

/// The first source that has episodes says which ones there are.
fn episodes(found: &mut Vec<ScrapedEpisode>, more: Vec<ScrapedEpisode>, how: Use) {
    if found.is_empty() && how.metadata {
        *found = more;
        return;
    }
    let mut more: HashMap<EpisodeNumber, ScrapedEpisode> =
        more.into_iter().filter_map(|episode| Some((episode.numbers.aired?, episode))).collect();
    for episode in found {
        let Some(new) = take_same(&mut more, episode) else { continue };
        images(&mut episode.artwork, new.artwork, how);
        let (numbers, mut more) = (&mut episode.numbers, new.metadata);
        let says_nothing = |title: &str| {
            title.is_empty() || numbers.aired.is_some_and(|number| is_generic_name(title, number.episode))
        };
        let is_better = how.texts || how.metadata && says_nothing(&episode.metadata.title);
        if is_better && !says_nothing(&more.title) {
            episode.metadata.title.clone_from(&more.title);
        }
        if how.texts && more.plot.is_some() {
            (episode.metadata.plot, episode.metadata.outline) = (more.plot.take(), more.outline.take());
        }
        if how.metadata {
            numbers.dvd = numbers.dvd.or(new.numbers.dvd);
            numbers.absolute = numbers.absolute.or(new.numbers.absolute);
            ratings(&mut episode.metadata.ratings, std::mem::take(&mut more.ratings));
            more.keep_filled(std::mem::take(&mut episode.metadata));
            episode.metadata = more;
        }
    }
}

/// Sources number some shows in different ways; then the dates tell that it is not the same episode.
fn take_same(more: &mut HashMap<EpisodeNumber, ScrapedEpisode>, episode: &ScrapedEpisode) -> Option<ScrapedEpisode> {
    let found = more.remove(&episode.numbers.aired?)?;
    let dates = episode.metadata.first_aired.zip(found.metadata.first_aired);
    dates.is_none_or(|(a, b)| (a - b).whole_days().abs() <= SAME_EPISODE_DAYS).then_some(found)
}

pub fn sort_images(found: &mut Fetched, rank: impl Fn(&Provider) -> usize) {
    let sort = |images: &mut Vec<ArtworkCandidate>| images.sort_by_key(|image| rank(&image.provider));
    match found {
        Fetched::Movie(movie) => sort(&mut movie.artwork),
        Fetched::Show(show) => {
            sort(&mut show.artwork);
            show.seasons.iter_mut().for_each(|season| sort(&mut season.artwork));
            show.episodes.iter_mut().for_each(|episode| sort(&mut episode.artwork));
        }
    }
}

/// Adds the ratings of further providers.
pub fn ratings(found: &mut Vec<Rating>, more: Vec<Rating>) {
    for new in more {
        if found.iter().all(|known| known.provider != new.provider) {
            found.push(new);
        }
    }
}
