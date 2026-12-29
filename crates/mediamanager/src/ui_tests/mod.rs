//! Headless UI tests, one module per feature.

mod artwork;
mod backend;
mod backup;
mod cleanup;
mod confirm;
mod connections;
mod damage;
mod extras;
mod failure;
mod firstrun;
mod folders;
mod harness;
mod jobs;
mod library;
mod lists;
mod log;
mod movie;
mod music;
mod offline;
#[cfg(target_os = "macos")]
mod pictures;
pub mod providers;
mod rename;
mod scrape;
#[cfg(target_os = "macos")]
mod scrolling;
mod sets;
mod settings;
#[cfg(target_os = "macos")]
mod settings_pictures;
mod shell;
mod storage;
mod tags;
#[path = "../../../mm-providers/src/test_server.rs"]
mod test_server;
mod tv;
mod user_commands;
mod versions;
