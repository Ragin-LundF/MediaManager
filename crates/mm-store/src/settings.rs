use mm_domain::settings::Settings;
use rusqlite::OptionalExtension;

use crate::sql::{Json, json};
use crate::{Result, Store};

impl Store {
    /// The defaults until settings are saved for the first time.
    pub fn settings(&self) -> Result<Settings> {
        self.read(|tx| {
            let saved = tx.query_row("SELECT value FROM settings", [], |row| json(row, "value")).optional()?;
            Ok(saved.unwrap_or_default())
        })
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.write(|tx| {
            tx.execute("INSERT OR REPLACE INTO settings (id, value) VALUES (1, ?1)", [Json(settings)])?;
            Ok(())
        })
    }
}
