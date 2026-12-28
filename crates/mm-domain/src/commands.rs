//! Programs of the user that get titles as arguments.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Runs without a shell: each argument reaches the program as it is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserCommand {
    pub name: String,
    /// The whole path.
    pub program: PathBuf,
    /// They can hold placeholders such as `{path}`.
    pub arguments: Vec<String>,
    pub time_limit: TimeLimit,
    /// Runs by itself for titles that were matched.
    pub after_match: bool,
    /// Runs by itself for titles that were renamed.
    pub after_rename: bool,
    /// The user has seen what runs and allowed it. Whoever changes program or arguments takes this back. Not stored with
    /// the settings, or other data could allow itself.
    #[serde(skip)]
    pub is_allowed: bool,
}

/// How long the program can take for one title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeLimit {
    OneMinute,
    #[default]
    TenMinutes,
    OneHour,
    SixHours,
}

impl TimeLimit {
    #[must_use]
    pub fn duration(self) -> Duration {
        match self {
            Self::OneMinute => Duration::from_mins(1),
            Self::TenMinutes => Duration::from_mins(10),
            Self::OneHour => Duration::from_hours(1),
            Self::SixHours => Duration::from_hours(6),
        }
    }
}
