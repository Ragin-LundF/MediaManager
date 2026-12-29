use std::collections::HashMap;
use std::path::PathBuf;

use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId, RootId, Timestamp};
use mm_domain::movies::Movie;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use crate::sql::{Json, json, path, path_text, user_state};
use crate::{Result, Store, files, items};

impl Store {
    pub fn movie(&self, id: MovieId) -> Result<Option<Movie>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM movies WHERE id = ?1")?;
            let Some(mut movie) = statement.query_row([id.0], movie_without_files).optional()? else {
                return Ok(None);
            };
            let mut files = files::load(tx, "f.movie_id", "media_files f WHERE f.movie_id = ?1", [id.0])?;
            let mut files = files.remove(&id.0).unwrap_or_default();
            // Versions can lie elsewhere; what is in the folder of the movie counts first.
            files.sort_by_key(|file| !movie.is_home(&file.path));
            movie.files = files;
            Ok(Some(movie))
        })
    }

    /// Stores movies with their files and returns their ids in the same order.
    pub fn save_movies(&self, movies: &[Movie]) -> Result<Vec<MovieId>> {
        self.write(|tx| movies.iter().map(|movie| save_movie(tx, movie)).collect())
    }

    /// Marks movies whose automatic match was not certain, or clears the mark.
    pub fn set_movies_need_review(&self, movies: &[MovieId], needs_review: bool) -> Result<()> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("UPDATE movies SET needs_review = ?1 WHERE id = ?2")?;
            for movie in movies {
                statement.execute(params![needs_review, movie.0])?;
            }
            Ok(())
        })
    }

    /// Stores what the user made of the videos of some movies, all or nothing: `first` consists of what the user
    /// decided from now on, `other` lost videos to it, and `gone` have none left. Returns the id of `first`.
    pub fn sort_movies(&self, first: &Movie, other: Option<&Movie>, gone: &[ItemRef]) -> Result<MovieId> {
        self.write(|tx| {
            // Before the others: it takes over the files with all that is known of them.
            let id = save_with_rating_of(tx, first, gone)?;
            tx.prepare_cached("UPDATE movies SET by_hand = 1 WHERE id = ?1")?.execute([id.0])?;
            other.map(|movie| save_movie(tx, movie)).transpose()?;
            items::remove(tx, gone)?;
            Ok(id)
        })
    }

    /// Stores a movie that took over what the user did with `gone`, and forgets that one, all or nothing.
    pub fn replace_movie(&self, movie: &Movie, gone: MovieId) -> Result<()> {
        self.write(|tx| {
            let gone = [ItemRef::Movie(gone)];
            save_with_rating_of(tx, movie, &gone)?;
            items::remove(tx, &gone)
        })
    }

    /// The movies of a library whose videos the user put together, each with its folder.
    pub fn movies_by_hand(&self, library: LibraryId) -> Result<HashMap<MovieId, PathBuf>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT id, folder FROM movies WHERE library_id = ?1 AND by_hand")?;
            let movies = statement.query_map([library.0], |row| Ok((MovieId(row.get("id")?), path(row, "folder")?)))?;
            Ok(movies.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Per movie its titles, cast and directors in lower case, one per line.
    pub fn movie_search_texts(&self) -> Result<Vec<(MovieId, String)>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT id, search_text FROM movies")?;
            let texts = statement.query_map([], |row| Ok((MovieId(row.get(0)?), row.get(1)?)))?;
            Ok(texts.collect::<rusqlite::Result<_>>()?)
        })
    }
}

/// Saves a movie that may have its rating from one of `others`.
fn save_with_rating_of(tx: &Connection, movie: &Movie, others: &[ItemRef]) -> Result<MovieId> {
    let had_rating =
        tx.prepare_cached("SELECT 1 FROM movies WHERE id = ?1 AND user_rating IS NOT NULL")?.exists([movie.id.0])?;
    let id = save_movie(tx, movie)?;
    if !had_rating {
        keep_time_of_rating(tx, id, others)?;
    }
    Ok(id)
}

/// A rating taken over from one of `others` is as old as it was there, not of now as the trigger thinks.
fn keep_time_of_rating(tx: &Connection, movie: MovieId, others: &[ItemRef]) -> Result<()> {
    let mut statement = tx.prepare_cached(
        "UPDATE movies SET user_rated = other.user_rated FROM (SELECT user_rating, user_rated FROM movies WHERE id = ?2)
            AS other WHERE movies.id = ?1 AND movies.user_rating = other.user_rating",
    )?;
    for other in others {
        if let ItemRef::Movie(other) = other
            && statement.execute([movie.0, other.0])? > 0
        {
            break;
        }
    }
    Ok(())
}

fn movie_without_files(row: &Row<'_>) -> rusqlite::Result<Movie> {
    Ok(Movie {
        id: MovieId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        root_id: RootId(row.get("root_id")?),
        folder: path(row, "folder")?,
        layout: json(row, "layout")?,
        metadata: json(row, "metadata")?,
        locked: json(row, "locked")?,
        user: user_state(row)?,
        edition: json(row, "edition")?,
        source: json(row, "source")?,
        set_id: row.get::<_, Option<i64>>("set_id")?.map(MovieSetId),
        added: Timestamp(row.get("added")?),
        original_filename: row.get("original_filename")?,
        files: Vec::new(),
    })
}

fn save_movie(tx: &Connection, movie: &Movie) -> Result<MovieId> {
    let metadata = &movie.metadata;
    let id = tx
        .prepare_cached(
            "INSERT INTO movies (id, library_id, root_id, set_id, folder, layout, edition, source, added,
                                 original_filename, watched, play_count, last_played, user_rating, note, search_text,
                                 locked, metadata)
             VALUES (:id, :library, :root, :set, :folder, :layout, :edition, :source, :added,
                     :original_filename, :watched, :play_count, :last_played, :user_rating, :note, :search_text,
                     :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET
                 library_id = excluded.library_id, root_id = excluded.root_id,
                 set_position = CASE WHEN set_id IS excluded.set_id THEN set_position END, set_id = excluded.set_id,
                 folder = excluded.folder, layout = excluded.layout, edition = excluded.edition,
                 source = excluded.source, added = excluded.added, original_filename = excluded.original_filename,
                 watched = excluded.watched, play_count = excluded.play_count, last_played = excluded.last_played,
                 user_rating = excluded.user_rating, note = excluded.note, search_text = excluded.search_text,
                 locked = excluded.locked, metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "movies", movie.id.0, ItemRef::Movie(movie.id))?,
                ":library": movie.library_id.0,
                ":root": movie.root_id.0,
                ":set": movie.set_id.map(|id| id.0),
                ":folder": path_text(&movie.folder)?,
                ":layout": Json(movie.layout),
                ":edition": movie.edition.as_ref().map(Json),
                ":source": movie.source.map(Json),
                ":added": movie.added.0,
                ":original_filename": movie.original_filename,
                ":watched": movie.user.watched,
                ":play_count": movie.user.play_count,
                ":last_played": movie.user.last_played.map(|time| time.0),
                ":user_rating": movie.user.rating,
                ":note": movie.user.note,
                ":search_text":
                    items::search_text(&metadata.title, metadata.original_title.as_deref(), &metadata.cast, &metadata.crew),
                ":locked": Json(&movie.locked),
                ":metadata": Json(metadata),
            },
            |row| row.get(0).map(MovieId),
        )?;
    files::save(tx, ItemRef::Movie(id), &movie.files)?;
    Ok(id)
}
