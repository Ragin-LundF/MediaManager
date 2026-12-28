//! Conversions between domain values and columns.

use std::path::{Path, PathBuf};

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Row, ToSql};
use serde::Serialize;
use serde::de::DeserializeOwned;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::UserState;

use crate::{Error, Result};

/// Stores a value as JSON text. `Json<Option<T>>` reads NULL as `None`.
pub struct Json<T>(pub T);

impl<T: Serialize> ToSql for Json<T> {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        serde_json::to_string(&self.0)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?
            .to_sql(target)
    }
}

impl<T: DeserializeOwned> FromSql for Json<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = match value {
            ValueRef::Null => "null",
            other => other.as_str()?,
        };
        serde_json::from_str(text).map(Json).map_err(|error| FromSqlError::Other(error.into()))
    }
}

pub fn json<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> rusqlite::Result<T> {
    row.get::<_, Json<T>>(column).map(|Json(value)| value)
}

pub fn path_text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| Error::PathNotUnicode(path.to_owned()))
}

pub fn path(row: &Row<'_>, column: &str) -> rusqlite::Result<PathBuf> {
    row.get::<_, String>(column).map(PathBuf::from)
}

/// `SQLite` has no unsigned integers; no file reaches the limit.
pub fn size_to_sql(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

pub fn size(row: &Row<'_>, column: &str) -> rusqlite::Result<u64> {
    row.get::<_, i64>(column).map(i64::unsigned_abs)
}

pub fn user_state(row: &Row<'_>) -> rusqlite::Result<UserState> {
    Ok(UserState {
        watched: row.get("watched")?,
        play_count: row.get("play_count")?,
        last_played: row.get::<_, Option<i64>>("last_played")?.map(Timestamp),
        rating: row.get("user_rating")?,
        note: row.get("note")?,
    })
}
