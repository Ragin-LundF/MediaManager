//! Headless UI tests, one module per feature.

mod backend;
mod firstrun;
mod harness;
mod library;
mod movie;
#[cfg(target_os = "macos")]
mod pictures;
mod sets;
mod settings;
#[cfg(target_os = "macos")]
mod settings_pictures;
mod shell;
