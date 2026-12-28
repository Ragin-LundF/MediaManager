//! One file per feature. A new file needs a line in [`ALL`].

use super::Text;

mod artwork;
mod common;
mod errors;
mod firstrun;
mod form;
mod jobs;
mod library;
mod media;
mod movie;
mod rename;
mod scrape;
mod sets;
mod settings;
mod shell;
mod tv;

pub const ALL: &[&[Text]] = &[
    artwork::TEXTS,
    common::TEXTS,
    errors::TEXTS,
    firstrun::TEXTS,
    form::TEXTS,
    jobs::TEXTS,
    library::TEXTS,
    media::TEXTS,
    movie::TEXTS,
    rename::TEXTS,
    scrape::TEXTS,
    sets::TEXTS,
    settings::TEXTS,
    shell::TEXTS,
    tv::TEXTS,
];
