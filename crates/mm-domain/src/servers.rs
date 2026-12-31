//! Connections to media servers and to Trakt. Tokens are not here: they are in a file of their own.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where a media server answers and how it sees the files. Without an address there is no connection.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConnection {
    pub address: String,
    pub paths: Vec<PathMapping>,
    /// Whose watched state is taken over. Plex needs none: there it is the owner of the token.
    pub user: Option<ServerUser>,
}

/// Somebody with an account at a media server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerUser {
    pub id: String,
    pub name: String,
}

/// The same folder on this computer and on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathMapping {
    pub here: PathBuf,
    pub there: String,
}

impl ServerConnection {
    /// How the server calls a folder of this computer. The longest mapping counts; without one both see the same path.
    #[must_use]
    pub fn path_there(&self, path: &Path) -> String {
        let fits = self.paths.iter().filter(|mapping| !mapping.there.trim().is_empty());
        let best = fits
            .filter_map(|mapping| Some((mapping, path.strip_prefix(&mapping.here).ok()?)))
            .max_by_key(|(mapping, _)| mapping.here.components().count());
        let Some((mapping, rest)) = best else { return path.to_string_lossy().into_owned() };
        let there = mapping.there.trim();
        let separator = if there.contains('\\') { '\\' } else { '/' };
        let mut path = there.trim_end_matches(['/', '\\']).to_owned();
        for part in rest {
            path.push(separator);
            path.push_str(&part.to_string_lossy());
        }
        if path.is_empty() { there.to_owned() } else { path }
    }
}

/// Which side learns from the other when watched state, ratings and collection are compared with Trakt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection {
    #[default]
    FromTrakt,
    ToTrakt,
    Both,
}

impl SyncDirection {
    #[must_use]
    pub fn changes_app(self) -> bool {
        self != Self::ToTrakt
    }

    #[must_use]
    pub fn changes_trakt(self) -> bool {
        self != Self::FromTrakt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(paths: &[(&str, &str)]) -> ServerConnection {
        let mapping = |(here, there): &(&str, &str)| PathMapping { here: here.into(), there: (*there).to_owned() };
        ServerConnection { paths: paths.iter().map(mapping).collect(), ..ServerConnection::default() }
    }

    #[test]
    fn the_longest_mapping_of_whole_folder_names_counts() {
        let server = server(&[("/Volumes/Media", "/data/media/"), ("/Volumes/Media/Kids", "/kids")]);
        let there = |path: &str| server.path_there(Path::new(path));
        assert_eq!(there("/Volumes/Media/Movies/Heat (1995)"), "/data/media/Movies/Heat (1995)");
        assert_eq!(there("/Volumes/Media/Kids/Up"), "/kids/Up");
        assert_eq!(there("/Volumes/Media"), "/data/media");
        assert_eq!(there("/Volumes/Media 2/Heat"), "/Volumes/Media 2/Heat", "another folder");
    }

    #[test]
    fn servers_on_windows_shares_and_at_the_top_are_reached_too() {
        let there = |there: &str, path: &str| server(&[("/Volumes/Media", there)]).path_there(Path::new(path));
        assert_eq!(there(r"D:\Media\", "/Volumes/Media/Movies/Up"), r"D:\Media\Movies\Up");
        assert_eq!(there("smb://nas/media", "/Volumes/Media/Up"), "smb://nas/media/Up");
        assert_eq!(there("/", "/Volumes/Media/Up"), "/Up");
        assert_eq!(there("/", "/Volumes/Media"), "/");
        assert_eq!(there(" ", "/Volumes/Media/Up"), "/Volumes/Media/Up", "an empty one says nothing");
    }
}
