//! The NFO of a movie set, with `<collection>` as root.

use mm_domain::artwork::ArtworkKind;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::profile::MediaServer;

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids};
use crate::links::Subject;
use crate::options::{ReadNfo, WriteOptions};
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MovieSetNfo {
    pub title: String,
    pub sort_title: Option<String>,
    pub plot: Option<String>,
    pub ids: Vec<ExternalId>,
    /// The set is locked as a whole.
    pub locked: bool,
    /// Empty when writing keeps the links of the existing file.
    pub artwork: Vec<ArtworkUrl>,
}

const ROOT: &str = "collection";

const OWN: &[&[&str]] =
    &[&["title", "sorttitle", "sortname", "plot", "overview", "lockdata", "tmm_locked"], artwork::OWN, ids::OWN];

/// # Errors
/// When the file is no movie set NFO or exceeds the limits.
pub fn read(bytes: &[u8]) -> Result<ReadNfo<MovieSetNfo>, NfoError> {
    document::read_single(bytes, ROOT, Subject::MovieSet, |root| MovieSetNfo {
        title: root.child_text("title").unwrap_or_default(),
        sort_title: root.first_text(&["sorttitle", "sortname"]),
        plot: common::read_plot(root),
        ids: ids::read(root, Subject::MovieSet),
        locked: common::read_locked(root),
        artwork: artwork::read(root, ArtworkKind::Poster),
    })
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as a movie set NFO.
pub fn write(nfo: &MovieSetNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    document::write_single(ROOT, Subject::MovieSet, existing, OWN, |root: &mut Element, existing| {
        root.push_text("title", &nfo.title);
        root.push_option("sorttitle", nfo.sort_title.as_deref());
        root.push_option("plot", nfo.plot.as_deref());
        if options.writes("overview", &[MediaServer::Kodi], existing) {
            root.push_option("overview", nfo.plot.as_deref());
        }
        artwork::write(root, &nfo.artwork, existing, options);
        root.push_option("tmdbid", ids::find(&nfo.ids, &Provider::Tmdb));
        ids::write_unique_ids(root, &nfo.ids);
        common::write_lock(root, nfo.locked, existing, options);
    })
}
