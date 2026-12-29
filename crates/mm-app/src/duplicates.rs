use mm_domain::files::MediaFile;
use mm_domain::movies::Movie;
use mm_domain::rows::VideosRow;
use mm_naming::names::versions;

use crate::items::videos;
use crate::{App, Reply};

/// What is there more than once. Music is never part of it.
#[derive(Debug, Clone, Default)]
pub struct Duplicates {
    /// Movies that several folders or libraries hold, each with all its copies. Copies whose videos are gone do not
    /// count.
    pub movies: Vec<Vec<Movie>>,
    /// Movies with several versions. The parts of one version do not count.
    pub versions: Vec<VideosRow>,
    /// The same for episodes. Those that share all their videos are one row.
    pub episodes: Vec<VideosRow>,
}

impl App {
    /// Compares all libraries. Nothing is changed.
    pub fn duplicates(&self) -> Reply<Duplicates> {
        self.run(|core| {
            let mut movies = Vec::new();
            for ids in core.store.duplicate_movies()? {
                let mut copies = Vec::new();
                for id in ids {
                    copies.extend(core.store.movie(id)?.filter(|movie| videos(&movie.files).next().is_some()));
                }
                if copies.len() > 1 {
                    movies.push(copies);
                }
            }
            movies.sort_by_cached_key(|copies| copies[0].metadata.title.to_lowercase());
            let has_versions = |row: &VideosRow| versions(&row.videos.iter().collect::<Vec<&MediaFile>>()).len() > 1;
            let mut of_movies = core.store.movies_with_videos()?;
            of_movies.retain(has_versions);
            let mut of_episodes = core.store.episodes_with_videos()?;
            of_episodes.retain(has_versions);
            Ok(Duplicates { movies, versions: of_movies, episodes: of_episodes })
        })
    }
}
