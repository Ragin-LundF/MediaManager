//! Headless UI tests, one module per feature.

mod artwork;
mod backend;
mod firstrun;
mod harness;
mod jobs;
mod library;
mod movie;
#[cfg(target_os = "macos")]
mod pictures;
mod providers;
mod rename;
mod scrape;
#[cfg(target_os = "macos")]
mod scrolling;
mod sets;
mod settings;
#[cfg(target_os = "macos")]
mod settings_pictures;
mod shell;
mod tv;
