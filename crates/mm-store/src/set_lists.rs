use std::collections::{HashMap, HashSet};

use mm_domain::ids::{MovieId, MovieSetId};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::{ListedMovie, SetMovie};
use rusqlite::{Connection, params};

use crate::files::gone_movies;
use crate::sql::Json;
use crate::{Result, Store};

impl Store {
    /// What the providers list for the sets, with the movies of all libraries that are the same. Sets without a list are
    /// left out.
    pub fn set_lists(&self) -> Result<HashMap<MovieSetId, Vec<ListedMovie>>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT set_id, movies FROM movie_set_lists")?;
            let lists = statement.query_map([], |row| Ok((MovieSetId(row.get(0)?), row.get(1)?)))?;
            let lists: Vec<(MovieSetId, Json<Vec<SetMovie>>)> = lists.collect::<rusqlite::Result<_>>()?;
            if lists.is_empty() {
                return Ok(HashMap::new());
            }
            let owners = Owners::load(tx)?;
            let listed = |set, movie| ListedMovie { owners: owners.of(set, &movie), movie };
            let lists = lists.into_iter();
            Ok(lists
                .map(|(set, Json(list))| (set, list.into_iter().map(|movie| listed(set, movie)).collect()))
                .collect())
        })
    }

    /// Replaces the list of a set. Does nothing when the set is gone or another collection by now, or when the provider
    /// listed nothing: what is known is worth more.
    pub fn save_set_list(&self, set: MovieSetId, collection: &ExternalId, movies: &[SetMovie]) -> Result<()> {
        if movies.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            tx.prepare_cached(
                "INSERT INTO movie_set_lists (set_id, collection, movies)
                 SELECT s.id, ?2, ?3 FROM movie_sets s
                 WHERE s.id = ?1 AND ?2 IN (SELECT value FROM json_each(s.ids))
                 ON CONFLICT (set_id) DO UPDATE SET collection = excluded.collection, movies = excluded.movies",
            )?
            .execute(params![set.0, Json(collection), Json(movies)])?;
            Ok(())
        })
    }
}

/// To be called after the ids of a set were stored.
pub fn forget_other_collection(tx: &Connection, set: MovieSetId) -> Result<()> {
    tx.prepare_cached(
        "DELETE FROM movie_set_lists WHERE set_id = ?1
         AND collection NOT IN (SELECT value FROM movie_sets s, json_each(s.ids) WHERE s.id = ?1)",
    )?
    .execute([set.0])?;
    Ok(())
}

/// The set, the plain title and the year of a movie.
type Named = (MovieSetId, String, i32);

/// The movies of all libraries, by what tells which listed one they are.
#[derive(Default)]
struct Owners {
    by_id: HashMap<ExternalId, Vec<MovieId>>,
    /// Only movies in a set that TMDB has not identified.
    by_name: HashMap<Named, Vec<MovieId>>,
}

impl Owners {
    fn load(tx: &Connection) -> Result<Self> {
        let mut owners = Self::default();
        let gone = gone_movies(tx)?;
        let mut statement = tx.prepare_cached("SELECT id, metadata -> '$.ids' FROM movies")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let movie = MovieId(row.get(0)?);
            if gone.contains(&movie) {
                continue;
            }
            let Json(ids) = row.get::<_, Json<Vec<ExternalId>>>(1)?;
            if !ids.iter().any(|id| id.provider == Provider::Tmdb) {
                owners.add_names(tx, movie)?;
            }
            for id in ids {
                owners.by_id.entry(id).or_default().push(movie);
            }
        }
        Ok(owners)
    }

    fn add_names(&mut self, tx: &Connection, movie: MovieId) -> Result<()> {
        let mut statement = tx.prepare_cached(
            "SELECT set_id, year, title, original_title FROM movies
             WHERE id = ?1 AND set_id IS NOT NULL AND year IS NOT NULL",
        )?;
        let mut rows = statement.query([movie.0])?;
        while let Some(row) = rows.next()? {
            let titles = [Some(row.get::<_, String>(2)?), row.get(3)?].into_iter().flatten();
            let titles: HashSet<String> = titles.map(|title| plain(&title)).filter(|title| !title.is_empty()).collect();
            for title in titles {
                self.by_name.entry((MovieSetId(row.get(0)?), title, row.get(1)?)).or_default().push(movie);
            }
        }
        Ok(())
    }

    fn of(&self, set: MovieSetId, listed: &SetMovie) -> Vec<MovieId> {
        let same_name =
            || listed.release_date.and_then(|date| self.by_name.get(&(set, plain(&listed.title), date.year())));
        self.by_id.get(&listed.id).or_else(same_name).cloned().unwrap_or_default()
    }
}

/// Letters and digits only: file names cannot have the colon of "Mission: Impossible".
pub fn plain(title: &str) -> String {
    title.chars().filter(|character| character.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
