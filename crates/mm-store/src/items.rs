use mm_domain::ids::ItemRef;
use mm_domain::metadata::{Person, PersonRole};
use rusqlite::{OptionalExtension, params};

use crate::{Error, Result, Store};

impl Store {
    /// Forgets items with everything below them. Nothing on disk changes.
    pub fn remove_items(&self, items: &[ItemRef]) -> Result<()> {
        self.write(|tx| remove(tx, items))
    }

    /// Keeps movies and shows out of the way without forgetting them, or shows them again. Other items stay as they are.
    pub fn set_hidden(&self, items: &[ItemRef], hidden: bool) -> Result<()> {
        self.write(|tx| {
            for item in items {
                let (sql, id) = match *item {
                    ItemRef::Movie(id) => ("UPDATE movies SET hidden = ?1 WHERE id = ?2", id.0),
                    ItemRef::Show(id) => ("UPDATE shows SET hidden = ?1 WHERE id = ?2", id.0),
                    _ => continue,
                };
                tx.prepare_cached(sql)?.execute(params![hidden, id])?;
            }
            Ok(())
        })
    }

    /// Whether a movie, show, album or artist has the mark of an automatic match that was not certain.
    pub fn needs_review(&self, item: ItemRef) -> Result<bool> {
        let (sql, id) = match item {
            ItemRef::Movie(id) => ("SELECT needs_review FROM movies WHERE id = ?1", id.0),
            ItemRef::Show(id) => ("SELECT needs_review FROM shows WHERE id = ?1", id.0),
            ItemRef::Album(id) => ("SELECT needs_review FROM albums WHERE id = ?1", id.0),
            ItemRef::Artist(id) => ("SELECT needs_review FROM artists WHERE id = ?1", id.0),
            _ => return Ok(false),
        };
        self.read(|tx| Ok(tx.prepare_cached(sql)?.query_row([id], |row| row.get(0)).optional()?.unwrap_or(false)))
    }
}

pub fn remove(tx: &rusqlite::Connection, items: &[ItemRef]) -> Result<()> {
    for item in items {
        let (sql, id) = match *item {
            ItemRef::Movie(id) => ("DELETE FROM movies WHERE id = ?1", id.0),
            ItemRef::MovieSet(id) => ("DELETE FROM movie_sets WHERE id = ?1", id.0),
            ItemRef::Show(id) => ("DELETE FROM shows WHERE id = ?1", id.0),
            ItemRef::Season(id) => ("DELETE FROM seasons WHERE id = ?1", id.0),
            ItemRef::Episode(id) => ("DELETE FROM episodes WHERE id = ?1", id.0),
            ItemRef::Artist(id) => ("DELETE FROM artists WHERE id = ?1", id.0),
            ItemRef::Album(id) => ("DELETE FROM albums WHERE id = ?1", id.0),
            ItemRef::Track(id) => ("DELETE FROM tracks WHERE id = ?1", id.0),
        };
        tx.prepare_cached(sql)?.execute([id])?;
    }
    Ok(())
}

/// The id to bind for an upsert: NULL lets the database assign one. An existing id must still be there, or saving
/// would bring back a deleted item.
pub fn upsert_id(tx: &rusqlite::Connection, table: &str, id: i64, item: ItemRef) -> Result<Option<i64>> {
    if id == 0 {
        return Ok(None);
    }
    if tx.prepare_cached(&format!("SELECT 1 FROM {table} WHERE id = ?1"))?.exists([id])? {
        Ok(Some(id))
    } else {
        Err(Error::ItemNotFound(item))
    }
}

/// What the search finds an item by, one entry per line in lower case.
pub fn search_text(title: &str, original_title: Option<&str>, cast: &[Person], crew: &[Person]) -> String {
    let makers = crew.iter().filter(|person| matches!(person.role, PersonRole::Director | PersonRole::Creator));
    let people = cast.iter().chain(makers).map(|person| person.name.as_str());
    let texts: Vec<&str> = [Some(title), original_title].into_iter().flatten().chain(people).collect();
    texts.join("\n").to_lowercase()
}
