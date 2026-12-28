//! Typed database ids and time stamps, so a movie id can never be passed where a show id is expected.

use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);
    )+};
}

ids!(LibraryId, RootId, MovieId, MovieSetId, ShowId, SeasonId, EpisodeId, MediaFileId, JobId);

/// A point in time as whole seconds since 1970 (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

/// Any item of a library, where jobs and rename plans handle movies and TV alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum ItemRef {
    Movie(MovieId),
    MovieSet(MovieSetId),
    Show(ShowId),
    Season(SeasonId),
    Episode(EpisodeId),
}
