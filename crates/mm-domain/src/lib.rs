//! Entities, ids, settings and exchange types of `MediaManager`. Pure, no I/O.
//!
//! Paths are relative to a library root unless a field says otherwise. Languages are ISO 639-1 codes ("de"),
//! countries ISO 3166-1 alpha-2 codes ("DE"). Only types that get persisted derive serde.

mod text_enum;

pub mod artwork;
pub mod commands;
pub mod files;
pub mod ids;
pub mod jobs;
pub mod languages;
pub mod library;
pub mod locks;
pub mod metadata;
pub mod movies;
pub mod music;
pub mod parsed;
pub mod profile;
pub mod release;
pub mod rename;
pub mod rows;
pub mod scraped;
pub mod servers;
pub mod settings;
pub mod streams;
pub mod tv;
