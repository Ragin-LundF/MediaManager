//! What a library can be filtered by besides its gaps.

use std::cmp::Reverse;
use std::collections::HashMap;

use mm_domain::music::TagProblem;
use mm_domain::release::{MediaSource, Resolution};
use mm_domain::rows::{AlbumRow, AttentionFlag, MissingLanguages};
use mm_domain::streams::HdrFormat;
use serde::{Deserialize, Serialize};

use super::title::{Title, TitleRow};

/// One property of a title. Titles fit when they have one of the chosen values of every chosen [`Facet`].
/// Saved with a view: a changed name makes saved views unreadable.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Criterion {
    Movie,
    Show,
    Watched(bool),
    Genre(String),
    /// First year of ten.
    Decade(u16),
    /// Whole points from 5 to 9; everything lower is 0.
    Rating(u8),
    /// [`Resolution::Sd`] is everything below 720p.
    Resolution(Resolution),
    Hdr(HdrFormat),
    Codec(String),
    /// Language code.
    Audio(String),
    /// Language code. Of a show, one episode is enough.
    NoAudio(String),
    NoSubtitles(String),
    Source(MediaSource),
    Tag(String),
    /// The title was deleted from its drive: shown only when asked for.
    VideoGone,
    /// The episode number could not be read from a file name.
    NoNumber,
    /// Hidden from the library: shown only when asked for.
    Hidden,
    /// "FLAC"; an album has every format of its tracks.
    Format(String),
    /// Every track of the album is, or not.
    Lossless(bool),
    TagProblem(TagProblem),
    /// Name of the artist of an album.
    Artist(String),
}

/// A group of criteria in the filter. The order is the one of the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Facet {
    Type,
    Watched,
    Genre,
    Year,
    Rating,
    Resolution,
    Hdr,
    Codec,
    Audio,
    MissingLanguage,
    Source,
    Tag,
    Files,
    Format,
    Sound,
    TagProblem,
    Artist,
}

impl Criterion {
    pub fn facet(&self) -> Facet {
        match self {
            Self::Movie | Self::Show => Facet::Type,
            Self::Watched(_) => Facet::Watched,
            Self::Genre(_) => Facet::Genre,
            Self::Decade(_) => Facet::Year,
            Self::Rating(_) => Facet::Rating,
            Self::Resolution(_) => Facet::Resolution,
            Self::Hdr(_) => Facet::Hdr,
            Self::Codec(_) => Facet::Codec,
            Self::Audio(_) => Facet::Audio,
            Self::NoAudio(_) | Self::NoSubtitles(_) => Facet::MissingLanguage,
            Self::Source(_) => Facet::Source,
            Self::Tag(_) => Facet::Tag,
            Self::VideoGone | Self::NoNumber | Self::Hidden => Facet::Files,
            Self::Format(_) => Facet::Format,
            Self::Lossless(_) => Facet::Sound,
            Self::TagProblem(_) => Facet::TagProblem,
            Self::Artist(_) => Facet::Artist,
        }
    }

    /// Of the missing languages, only German, English, the `wanted` ones and what is `chosen` already show in the list.
    pub fn is_offered(&self, wanted: &[String], chosen: &[Self]) -> bool {
        match self {
            Self::NoAudio(code) | Self::NoSubtitles(code) => {
                ["de", "en"].contains(&code.as_str()) || wanted.contains(code) || chosen.contains(self)
            }
            _ => true,
        }
    }

    /// Values with an order of their own go from high to low, audio before subtitles; all others by how many titles have them.
    fn rank(&self) -> u32 {
        match self {
            Self::Decade(year) => u32::from(*year),
            Self::Rating(points) => u32::from(*points),
            Self::Resolution(resolution) => *resolution as u32,
            Self::NoAudio(_) => 1,
            _ => 0,
        }
    }
}

/// The values of a facet and how many titles have each.
pub type FacetValues = (Facet, Vec<(Criterion, usize)>);

/// Everything `titles` can be filtered by. Hidden ones only count as hidden, those that are gone as gone. The type says nothing when all have the same.
pub fn facets(titles: &[Title]) -> Vec<FacetValues> {
    let mut counts: HashMap<Criterion, usize> = HashMap::new();
    for title in titles {
        let criteria = match (title.is_gone(), title.is_hidden()) {
            (true, _) => vec![Criterion::VideoGone],
            (false, true) => vec![Criterion::Hidden],
            (false, false) => {
                let mut criteria = criteria_of(title);
                if let Some(missing) = missing_languages(title) {
                    criteria.extend(missing.audio.iter().map(|&code| Criterion::NoAudio(code.into())));
                    criteria.extend(missing.subtitles.iter().map(|&code| Criterion::NoSubtitles(code.into())));
                }
                criteria
            }
        };
        for criterion in criteria {
            *counts.entry(criterion).or_default() += 1;
        }
    }
    let mut values: Vec<(Criterion, usize)> = counts.into_iter().collect();
    values.sort_by_cached_key(|(criterion, count)| {
        (criterion.facet(), Reverse(criterion.rank()), Reverse(*count), format!("{criterion:?}"))
    });
    let groups =
        values.chunk_by(|(a, _), (b, _)| a.facet() == b.facet()).map(|group| (group[0].0.facet(), group.to_vec()));
    groups.filter(|(facet, values)| *facet != Facet::Type || values.len() > 1).collect()
}

/// Whether `title` has one of the `chosen` values of every facet that has any.
pub fn fits(title: &Title, chosen: &[Criterion]) -> bool {
    let has = criteria_of(title);
    chosen.iter().all(|criterion| {
        let facet = criterion.facet();
        chosen.iter().any(|other| other.facet() == facet && (has.contains(other) || lacks(title, other)))
    })
}

/// Whether `criterion` is a language that the title lacks. Apart from [`criteria_of`], as there are dozens per title.
fn lacks(title: &Title, criterion: &Criterion) -> bool {
    let (Some(missing), Criterion::NoAudio(code) | Criterion::NoSubtitles(code)) =
        (missing_languages(title), criterion)
    else {
        return false;
    };
    let codes = if matches!(criterion, Criterion::NoAudio(_)) { &missing.audio } else { &missing.subtitles };
    codes.contains(&code.as_str())
}

fn missing_languages(title: &Title) -> Option<&MissingLanguages> {
    match &title.row {
        TitleRow::Movie(row) => Some(&row.missing_languages),
        TitleRow::Show(row) => Some(&row.missing_languages),
        TitleRow::Album(_) | TitleRow::Artist(_) => None,
    }
}

/// Without the languages that are missing.
fn criteria_of(title: &Title) -> Vec<Criterion> {
    let kind = match &title.row {
        TitleRow::Movie(_) => Criterion::Movie,
        TitleRow::Show(_) => Criterion::Show,
        TitleRow::Album(row) => return criteria_of_album(row),
        TitleRow::Artist(row) => return row.genres.iter().cloned().map(Criterion::Genre).collect(),
    };
    let mut criteria = vec![kind, Criterion::Watched(title.is_watched())];
    criteria.extend(title.genres().iter().cloned().map(Criterion::Genre));
    criteria.extend(title.tags().iter().cloned().map(Criterion::Tag));
    criteria.extend(title.year().map(|year| Criterion::Decade(year / 10 * 10)));
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 10")]
    let points = title.rating().map(|rating| rating.clamp(0., 9.) as u8);
    criteria.extend(points.map(|points| Criterion::Rating(if points < 5 { 0 } else { points })));
    let mut resolutions = match &title.row {
        TitleRow::Movie(row) => row.resolution.into_iter().collect(),
        TitleRow::Show(row) => row.resolutions.clone(),
        TitleRow::Album(_) | TitleRow::Artist(_) => Vec::new(),
    };
    for resolution in &mut resolutions {
        if *resolution < Resolution::P720 {
            *resolution = Resolution::Sd;
        }
    }
    resolutions.dedup();
    criteria.extend(resolutions.into_iter().map(Criterion::Resolution));
    if let TitleRow::Movie(row) = &title.row {
        criteria.extend(row.source.map(Criterion::Source));
        criteria.extend(row.video_codec.clone().map(Criterion::Codec));
        criteria.extend(row.hdr.iter().copied().map(Criterion::Hdr));
        criteria.extend(row.audio_languages.iter().cloned().map(Criterion::Audio));
    }
    let flags = title.attention();
    criteria.extend(title.is_gone().then_some(Criterion::VideoGone));
    criteria.extend(flags.contains(&AttentionFlag::MissingNumber).then_some(Criterion::NoNumber));
    criteria.extend(title.is_hidden().then_some(Criterion::Hidden));
    criteria
}

fn criteria_of_album(row: &AlbumRow) -> Vec<Criterion> {
    let mut criteria = vec![Criterion::Lossless(row.lossless), Criterion::Artist(row.artist.clone())];
    criteria.extend(row.genres.iter().cloned().map(Criterion::Genre));
    criteria.extend(row.year.map(|year| Criterion::Decade(year / 10 * 10)));
    criteria.extend(row.formats.iter().cloned().map(Criterion::Format));
    criteria.extend(row.tag_problems.iter().copied().map(Criterion::TagProblem));
    criteria
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;

    #[test]
    fn values_of_one_facet_widen_and_facets_narrow() {
        let titles = demo::movies();
        let count = |chosen: &[Criterion]| titles.iter().filter(|title| fits(title, chosen)).count();
        let (uhd, hd) = (Criterion::Resolution(Resolution::P2160), Criterion::Resolution(Resolution::P1080));
        assert_eq!(count(&[uhd.clone(), hd.clone()]), count(std::slice::from_ref(&uhd)) + count(&[hd]));
        let watched = Criterion::Watched(true);
        let both = count(&[uhd.clone(), watched.clone()]);
        assert!(both > 0 && both < count(&[uhd]) && both < count(&[watched]));
        assert_eq!(count(&[]), titles.len());
    }

    #[test]
    fn facets_count_every_value_and_start_with_the_best() {
        let titles = demo::movies();
        let facets = facets(&titles);
        let values = |facet| &facets.iter().find(|(found, _)| *found == facet).unwrap().1;
        assert_eq!(values(Facet::Resolution)[0].0, Criterion::Resolution(Resolution::P2160));
        assert_eq!(values(Facet::Watched).iter().map(|(_, count)| count).sum::<usize>(), titles.len());
        assert!(!facets.iter().any(|(facet, _)| *facet == Facet::Files), "nothing to filter by");
    }

    #[test]
    fn missing_languages_count_for_movies_and_shows() {
        let mut titles = demo::movies();
        titles.truncate(3);
        titles.push(demo::show());
        let missing: [[&[&'static str]; 2]; 4] = [[&["de"], &["de", "en"]], [&[], &["en"]], [&[], &[]], [&["de"], &[]]];
        for (title, missing) in titles.iter_mut().zip(missing) {
            let [audio, subtitles] = missing.map(<[_]>::to_vec);
            let missing = MissingLanguages { audio, subtitles };
            match &mut title.row {
                TitleRow::Movie(row) => row.missing_languages = missing,
                TitleRow::Show(row) => row.missing_languages = missing,
                _ => panic!("no music"),
            }
        }
        let (no_german, no_subtitles) =
            (Criterion::NoAudio("de".into()), |code: &str| Criterion::NoSubtitles(code.into()));
        let facets = facets(&titles);
        let (_, values) = facets.iter().find(|(facet, _)| *facet == Facet::MissingLanguage).unwrap();
        assert_eq!(values[..], [(no_german.clone(), 2), (no_subtitles("en"), 2), (no_subtitles("de"), 1)]);
        let chosen = [no_german];
        let fitting: Vec<_> = titles.iter().map(|title| fits(title, &chosen)).collect();
        assert_eq!(fitting, [true, false, false, true]);
    }

    #[test]
    fn only_the_wanted_languages_are_offered_and_chosen_ones_stay() {
        let offered = |code: &str, wanted: &[&str], chosen: &[Criterion]| {
            let wanted: Vec<_> = wanted.iter().map(|&code| code.to_owned()).collect();
            Criterion::NoSubtitles(code.into()).is_offered(&wanted, chosen)
        };
        assert!(offered("de", &[], &[]) && offered("en", &["fr"], &[]) && offered("fr", &["fr"], &[]));
        assert!(!offered("fr", &["it"], &[]) && !offered("fr", &[], &[Criterion::NoAudio("fr".into())]));
        assert!(offered("fr", &[], &[Criterion::NoSubtitles("fr".into())]), "from a saved view");
    }

    #[test]
    fn the_type_is_offered_only_where_there_are_both() {
        let mut titles = demo::movies();
        let first = |titles: &[Title]| facets(titles).remove(0);
        assert_eq!(first(&titles).0, Facet::Watched);
        let count = titles.len();
        titles.push(demo::show());
        assert_eq!(first(&titles), (Facet::Type, vec![(Criterion::Movie, count), (Criterion::Show, 1)]));
        assert_eq!(titles.iter().filter(|title| fits(title, &[Criterion::Show])).count(), 1);
    }

    #[test]
    fn a_show_has_the_resolutions_of_all_episodes_and_small_ones_are_one_value() {
        let mut title = demo::show();
        let TitleRow::Show(row) = &mut title.row else { panic!("a show") };
        row.resolutions = vec![Resolution::Sd, Resolution::P576, Resolution::P1080];
        let titles = [title];
        let facets = facets(&titles);
        let (_, values) = facets.iter().find(|(facet, _)| *facet == Facet::Resolution).unwrap();
        let value = Criterion::Resolution;
        assert_eq!(values[..], [(value(Resolution::P1080), 1), (value(Resolution::Sd), 1)]);
        assert!(fits(&titles[0], &[value(Resolution::Sd)]) && !fits(&titles[0], &[value(Resolution::P720)]));
    }
}
