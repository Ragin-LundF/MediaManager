use mm_domain::movies::Movie;

use crate::items::videos;
use crate::{App, Reply};

impl App {
    /// The movies that several folders or libraries hold, each with all its copies. Nothing is changed. Versions and
    /// parts of one movie do not count, and neither do copies whose videos are gone.
    pub fn duplicates(&self) -> Reply<Vec<Vec<Movie>>> {
        self.run(|core| {
            let mut groups = Vec::new();
            for ids in core.store.duplicate_movies()? {
                let mut copies = Vec::new();
                for id in ids {
                    copies.extend(core.store.movie(id)?.filter(|movie| videos(&movie.files).next().is_some()));
                }
                if copies.len() > 1 {
                    groups.push(copies);
                }
            }
            groups.sort_by_cached_key(|copies| copies[0].metadata.title.to_lowercase());
            Ok(groups)
        })
    }
}
