//! `season.nfo`, with `<season>` as root.

use mm_domain::artwork::ArtworkKind;
use mm_domain::metadata::Provider;
use mm_domain::tv::SeasonMetadata;

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids, values};
use crate::links::Subject;
use crate::options::{ReadNfo, WriteOptions};
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeasonNfo {
    /// 0 for the specials. `None` when the file does not say it.
    pub number: Option<u32>,
    pub show_title: Option<String>,
    pub metadata: SeasonMetadata,
    /// The season is locked as a whole.
    pub locked: bool,
    /// Empty when writing keeps the links of the existing file.
    pub artwork: Vec<ArtworkUrl>,
}

const ROOT: &str = "season";

const OWN: &[&[&str]] = &[
    &[
        "seasonnumber",
        "title",
        "showtitle",
        "year",
        "plot",
        "premiered",
        "releasedate",
        "aired",
        "lockdata",
        "tmm_locked",
    ],
    artwork::OWN,
    ids::OWN,
];

/// # Errors
/// When the file is no season NFO or exceeds the limits.
pub fn read(bytes: &[u8]) -> Result<ReadNfo<SeasonNfo>, NfoError> {
    document::read_single(bytes, ROOT, Subject::Season, |root| SeasonNfo {
        number: root.child_text("seasonnumber").and_then(|text| values::whole(&text)),
        show_title: root.child_text("showtitle"),
        metadata: SeasonMetadata {
            title: root.child_text("title").unwrap_or_default(),
            plot: common::read_plot(root),
            first_aired: root.first_text(&["premiered", "releasedate", "aired"]).and_then(|text| values::date(&text)),
            ids: ids::read(root, Subject::Season),
        },
        locked: common::read_locked(root),
        artwork: artwork::read(root, ArtworkKind::Poster),
    })
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as a season NFO.
pub fn write(nfo: &SeasonNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    document::write_single(ROOT, Subject::Season, existing, OWN, |root: &mut Element, existing| {
        let season = &nfo.metadata;
        root.push_value("seasonnumber", nfo.number);
        root.push_text("title", &season.title);
        root.push_option("showtitle", nfo.show_title.as_deref());
        root.push_value("year", season.first_aired.map(time::Date::year));
        root.push_option("plot", season.plot.as_deref());
        artwork::write(root, &nfo.artwork, existing, options);
        for (name, provider) in [("tvdbid", Provider::Tvdb), ("imdbid", Provider::Imdb), ("tmdbid", Provider::Tmdb)] {
            root.push_option(name, ids::find(&season.ids, &provider));
        }
        ids::write_unique_ids(root, &season.ids);
        root.push_option("premiered", season.first_aired.map(values::date_text).as_deref());
        common::write_lock(root, nfo.locked, existing, options);
    })
}
