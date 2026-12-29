//! One file per feature. A new file needs a line in [`ALL`].

use super::Text;

mod artwork;
mod backup;
mod cleanup;
mod cli;
mod common;
mod confirm;
mod connect;
mod errors;
mod extras;
mod firstrun;
mod form;
mod jobs;
mod library;
mod lists;
mod logbook;
mod media;
mod movie;
mod music;
mod offline;
mod rename;
mod scrape;
mod sets;
mod settings;
mod shell;
mod sources;
mod storage;
mod tags;
mod tv;
mod user_commands;
mod versions;

pub const ALL: &[&[Text]] = &[
    artwork::TEXTS,
    backup::TEXTS,
    cleanup::TEXTS,
    cli::TEXTS,
    common::TEXTS,
    confirm::TEXTS,
    connect::TEXTS,
    errors::TEXTS,
    extras::TEXTS,
    firstrun::TEXTS,
    form::TEXTS,
    jobs::TEXTS,
    library::TEXTS,
    lists::TEXTS,
    logbook::TEXTS,
    media::TEXTS,
    movie::TEXTS,
    music::TEXTS,
    offline::TEXTS,
    rename::TEXTS,
    scrape::TEXTS,
    sets::TEXTS,
    settings::TEXTS,
    shell::TEXTS,
    sources::TEXTS,
    storage::TEXTS,
    tags::TEXTS,
    tv::TEXTS,
    user_commands::TEXTS,
    versions::TEXTS,
];
