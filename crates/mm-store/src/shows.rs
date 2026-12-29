//! Shows and their seasons.

use mm_domain::ids::{ItemRef, LibraryId, RootId, SeasonId, ShowId, Timestamp};
use mm_domain::tv::{Season, Show};
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use crate::sql::{Json, json, path, path_text};
use crate::{Result, Store, files, items};

impl Store {
    pub fn show(&self, id: ShowId) -> Result<Option<Show>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM shows WHERE id = ?1")?;
            let Some(mut show) = statement.query_row([id.0], show_without_files).optional()? else {
                return Ok(None);
            };
            let mut files = files::load(tx, "f.show_id", "media_files f WHERE f.show_id = ?1", [id.0])?;
            show.files = files.remove(&id.0).unwrap_or_default();
            Ok(Some(show))
        })
    }

    /// The show an item belongs to; `None` for movies, sets, music and items that are gone.
    pub fn show_of(&self, item: ItemRef) -> Result<Option<ShowId>> {
        let (sql, id) = match item {
            ItemRef::Show(id) => ("SELECT id FROM shows WHERE id = ?1", id.0),
            ItemRef::Season(id) => ("SELECT show_id FROM seasons WHERE id = ?1", id.0),
            ItemRef::Episode(id) => ("SELECT show_id FROM episodes WHERE id = ?1", id.0),
            ItemRef::Movie(_) | ItemRef::MovieSet(_) | ItemRef::Artist(_) | ItemRef::Album(_) | ItemRef::Track(_) => {
                return Ok(None);
            }
        };
        self.read(|tx| Ok(tx.prepare_cached(sql)?.query_row([id], |row| row.get(0).map(ShowId)).optional()?))
    }

    /// Stores shows with their own files and returns their ids in the same order.
    pub fn save_shows(&self, shows: &[Show]) -> Result<Vec<ShowId>> {
        self.write(|tx| shows.iter().map(|show| save_show(tx, show)).collect())
    }

    /// Marks shows whose automatic match was not certain, or clears the mark.
    pub fn set_shows_need_review(&self, shows: &[ShowId], needs_review: bool) -> Result<()> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("UPDATE shows SET needs_review = ?1 WHERE id = ?2")?;
            for show in shows {
                statement.execute(params![needs_review, show.0])?;
            }
            Ok(())
        })
    }

    /// Per show its titles, cast, directors and creators in lower case, one per line.
    pub fn show_search_texts(&self) -> Result<Vec<(ShowId, String)>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT id, search_text FROM shows")?;
            let texts = statement.query_map([], |row| Ok((ShowId(row.get(0)?), row.get(1)?)))?;
            Ok(texts.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The seasons of a show by number, specials first.
    pub fn seasons(&self, show: ShowId) -> Result<Vec<Season>> {
        self.read(|tx| {
            let source = "seasons s JOIN media_files f ON f.season_id = s.id WHERE s.show_id = ?1";
            let mut files = files::load(tx, "s.id", source, [show.0])?;
            let mut statement = tx.prepare_cached("SELECT * FROM seasons WHERE show_id = ?1 ORDER BY number")?;
            let seasons = statement.query_map([show.0], |row| {
                let id = row.get("id")?;
                Ok(Season {
                    id: SeasonId(id),
                    show_id: show,
                    number: row.get("number")?,
                    metadata: json(row, "metadata")?,
                    locked: json(row, "locked")?,
                    files: files.remove(&id).unwrap_or_default(),
                })
            })?;
            Ok(seasons.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores seasons and returns their ids in the same order. A number can exist only once per show.
    pub fn save_seasons(&self, seasons: &[Season]) -> Result<Vec<SeasonId>> {
        self.write(|tx| seasons.iter().map(|season| save_season(tx, season)).collect())
    }
}

fn show_without_files(row: &Row<'_>) -> rusqlite::Result<Show> {
    Ok(Show {
        id: ShowId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        root_id: RootId(row.get("root_id")?),
        folder: path(row, "folder")?,
        metadata: json(row, "metadata")?,
        locked: json(row, "locked")?,
        order: json(row, "episode_order")?,
        alternative: json(row, "alternative_order")?,
        user_rating: row.get("user_rating")?,
        note: row.get("note")?,
        added: Timestamp(row.get("added")?),
        files: Vec::new(),
    })
}

fn save_show(tx: &Connection, show: &Show) -> Result<ShowId> {
    let metadata = &show.metadata;
    let id = tx
        .prepare_cached(
            "INSERT INTO shows (id, library_id, root_id, folder, episode_order, alternative_order, added, user_rating, note, search_text,
                                locked, metadata)
             VALUES (:id, :library, :root, :folder, :order, :alternative, :added, :user_rating, :note, :search_text,
                     :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET
                 library_id = excluded.library_id, root_id = excluded.root_id, folder = excluded.folder,
                 episode_order = excluded.episode_order, alternative_order = excluded.alternative_order,
                 added = excluded.added, user_rating = excluded.user_rating,
                 note = excluded.note, search_text = excluded.search_text, locked = excluded.locked,
                 metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "shows", show.id.0, ItemRef::Show(show.id))?,
                ":library": show.library_id.0,
                ":root": show.root_id.0,
                ":folder": path_text(&show.folder)?,
                ":order": Json(show.order),
                ":alternative": show.alternative.as_ref().map(Json),
                ":added": show.added.0,
                ":user_rating": show.user_rating,
                ":note": show.note,
                ":search_text": items::search_text(
                    &metadata.title, metadata.original_title.as_deref(), &metadata.cast, &metadata.crew,
                ),
                ":locked": Json(&show.locked),
                ":metadata": Json(metadata),
            },
            |row| row.get(0).map(ShowId),
        )?;
    files::save(tx, ItemRef::Show(id), &show.files)?;
    Ok(id)
}

fn save_season(tx: &Connection, season: &Season) -> Result<SeasonId> {
    let id = tx
        .prepare_cached(
            "INSERT INTO seasons (id, show_id, number, locked, metadata)
             VALUES (:id, :show, :number, :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET show_id = excluded.show_id, number = excluded.number,
                 locked = excluded.locked, metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "seasons", season.id.0, ItemRef::Season(season.id))?,
                ":show": season.show_id.0,
                ":number": season.number,
                ":locked": Json(&season.locked),
                ":metadata": Json(&season.metadata),
            },
            |row| row.get(0).map(SeasonId),
        )?;
    files::save(tx, ItemRef::Season(id), &season.files)?;
    Ok(id)
}
