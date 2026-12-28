//! The NFO files of shows, seasons and episodes.

pub mod episodes;
pub mod seasons;
pub mod shows;

use mm_domain::metadata::{ExternalId, Provider};

use crate::fields::ids;
use crate::xml::Element;

/// A bare number in `<id>` means `TheTVDB`, so other ids do not go there.
fn write_main_id(root: &mut Element, found: &[ExternalId]) {
    root.push_option("id", ids::find(found, &Provider::Imdb).or(ids::find(found, &Provider::Tvdb)));
}
