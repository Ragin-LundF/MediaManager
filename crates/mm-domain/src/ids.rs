//! Typed database ids and time stamps, so a movie id can never be passed where a show id is expected.

use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);

        impl $name {
            /// Marks something that is not stored yet; saving it assigns the real id.
            pub const NEW: Self = Self(0);
        }
    )+};
}

ids!(
    LibraryId,
    RootId,
    MovieId,
    MovieSetId,
    ShowId,
    SeasonId,
    EpisodeId,
    ArtistId,
    AlbumId,
    TrackId,
    MediaFileId,
    JobId,
    RenameRunId,
    RenameOperationId
);

/// A point in time as whole seconds since 1970 (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

/// Any item of a library, where jobs and rename plans handle movies, TV and music alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum ItemRef {
    Movie(MovieId),
    MovieSet(MovieSetId),
    Show(ShowId),
    Season(SeasonId),
    Episode(EpisodeId),
    Artist(ArtistId),
    Album(AlbumId),
    Track(TrackId),
}

impl ItemRef {
    /// A show or a part of one.
    #[must_use]
    pub fn is_of_show(self) -> bool {
        matches!(self, Self::Show(_) | Self::Season(_) | Self::Episode(_))
    }
}
