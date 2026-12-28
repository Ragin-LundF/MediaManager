use std::collections::HashMap;

use mm_domain::ids::{ItemRef, MovieId, MovieSetId};
use mm_domain::movies::MovieSet;
use rusqlite::{Transaction, named_params, params};

use crate::sql::{Json, json};
use crate::{Result, Store, files, items, set_lists};

impl Store {
    /// All sets with their movies. Movies without a place of their own follow the others by year.
    pub fn movie_sets(&self) -> Result<Vec<MovieSet>> {
        self.read(|tx| {
            let mut movies = movies_by_set(tx)?;
            let mut files = files::load(tx, "f.set_id", "media_files f WHERE f.set_id IS NOT NULL", [])?;
            let mut statement = tx.prepare_cached("SELECT * FROM movie_sets ORDER BY id")?;
            let sets = statement.query_map([], |row| {
                let id = row.get("id")?;
                Ok(MovieSet {
                    id: MovieSetId(id),
                    name: row.get("name")?,
                    sort_name: row.get("sort_name")?,
                    plot: row.get("plot")?,
                    ids: json(row, "ids")?,
                    locked: json(row, "locked")?,
                    movies: movies.remove(&id).unwrap_or_default(),
                    files: files.remove(&id).unwrap_or_default(),
                })
            })?;
            Ok(sets.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores sets; exactly the listed movies belong to them afterwards. Returns the ids in the same order.
    pub fn save_movie_sets(&self, sets: &[MovieSet]) -> Result<Vec<MovieSetId>> {
        self.write(|tx| sets.iter().map(|set| save_set(tx, set)).collect())
    }
}

fn movies_by_set(tx: &Transaction<'_>) -> Result<HashMap<i64, Vec<MovieId>>> {
    let mut statement = tx.prepare_cached(
        "SELECT set_id, id FROM movies WHERE set_id IS NOT NULL
         ORDER BY set_id, set_position NULLS LAST, year NULLS LAST, title",
    )?;
    let mut rows = statement.query([])?;
    let mut movies: HashMap<i64, Vec<MovieId>> = HashMap::new();
    while let Some(row) = rows.next()? {
        movies.entry(row.get(0)?).or_default().push(MovieId(row.get(1)?));
    }
    Ok(movies)
}

fn save_set(tx: &Transaction<'_>, set: &MovieSet) -> Result<MovieSetId> {
    let id = tx
        .prepare_cached(
            "INSERT INTO movie_sets (id, name, sort_name, plot, ids, locked)
             VALUES (:id, :name, :sort_name, :plot, :ids, :locked)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, sort_name = excluded.sort_name,
                 plot = excluded.plot, ids = excluded.ids, locked = excluded.locked
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "movie_sets", set.id.0, ItemRef::MovieSet(set.id))?,
                ":name": set.name,
                ":sort_name": set.sort_name,
                ":plot": set.plot,
                ":ids": Json(&set.ids),
                ":locked": Json(&set.locked),
            },
            |row| row.get(0).map(MovieSetId),
        )?;
    set_lists::forget_other_collection(tx, id)?;
    tx.prepare_cached("UPDATE movies SET set_id = NULL, set_position = NULL WHERE set_id = ?1")?.execute([id.0])?;
    let mut assign = tx.prepare_cached("UPDATE movies SET set_id = ?1, set_position = ?2 WHERE id = ?3")?;
    for (movie, position) in set.movies.iter().zip(0_u32..) {
        assign.execute(params![id.0, position, movie.0])?;
    }
    files::save(tx, ItemRef::MovieSet(id), &set.files)?;
    Ok(id)
}
