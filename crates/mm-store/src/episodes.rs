use mm_domain::ids::{EpisodeId, ItemRef, ShowId, Timestamp};
use mm_domain::tv::Episode;
use rusqlite::{OptionalExtension, Row, Transaction, named_params, params};

use crate::sql::{Json, json, user_state};
use crate::{Result, Store, files, items};

impl Store {
    pub fn episode(&self, id: EpisodeId) -> Result<Option<Episode>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM episodes WHERE id = ?1")?;
            let Some(mut episode) = statement.query_row([id.0], episode_without_files).optional()? else {
                return Ok(None);
            };
            let source = "episode_files l JOIN media_files f ON f.id = l.file_id WHERE l.episode_id = ?1";
            let mut files = files::load(tx, "l.episode_id", source, [id.0])?;
            episode.files = files.remove(&id.0).unwrap_or_default();
            Ok(Some(episode))
        })
    }

    /// All episodes of a show in the order they were added, with all details, e.g. for a scrape or a rename.
    pub fn episodes(&self, show: ShowId) -> Result<Vec<Episode>> {
        self.read(|tx| {
            let source = "episodes e JOIN episode_files l ON l.episode_id = e.id
                          JOIN media_files f ON f.id = l.file_id WHERE e.show_id = ?1";
            let mut files = files::load(tx, "e.id", source, [show.0])?;
            let mut statement = tx.prepare_cached("SELECT * FROM episodes WHERE show_id = ?1 ORDER BY id")?;
            let episodes = statement.query_map([show.0], |row| {
                let mut episode = episode_without_files(row)?;
                episode.files = files.remove(&episode.id.0).unwrap_or_default();
                Ok(episode)
            })?;
            Ok(episodes.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores episodes with their files and returns their ids in the same order.
    pub fn save_episodes(&self, episodes: &[Episode]) -> Result<Vec<EpisodeId>> {
        self.write(|tx| episodes.iter().map(|episode| save_episode(tx, episode)).collect())
    }

    /// Marks episodes the user does not want to have, so that they do not count as missing, or clears the mark.
    pub fn set_episodes_not_collecting(&self, episodes: &[EpisodeId], not_collecting: bool) -> Result<()> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("UPDATE episodes SET not_collecting = ?1 WHERE id = ?2")?;
            for episode in episodes {
                statement.execute(params![not_collecting, episode.0])?;
            }
            Ok(())
        })
    }
}

fn episode_without_files(row: &Row<'_>) -> rusqlite::Result<Episode> {
    Ok(Episode {
        id: EpisodeId(row.get("id")?),
        show_id: ShowId(row.get("show_id")?),
        numbers: json(row, "numbers")?,
        metadata: json(row, "metadata")?,
        locked: json(row, "locked")?,
        user: user_state(row)?,
        source: json(row, "source")?,
        added: Timestamp(row.get("added")?),
        original_filename: row.get("original_filename")?,
        files: Vec::new(),
    })
}

fn save_episode(tx: &Transaction<'_>, episode: &Episode) -> Result<EpisodeId> {
    let id = tx
        .prepare_cached(
            "INSERT INTO episodes (id, show_id, numbers, source, added, original_filename, watched, play_count,
                                   last_played, user_rating, note, locked, metadata)
             VALUES (:id, :show, :numbers, :source, :added, :original_filename, :watched, :play_count,
                     :last_played, :user_rating, :note, :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET
                 show_id = excluded.show_id, numbers = excluded.numbers, source = excluded.source,
                 added = excluded.added, original_filename = excluded.original_filename, watched = excluded.watched,
                 play_count = excluded.play_count, last_played = excluded.last_played,
                 user_rating = excluded.user_rating, note = excluded.note, locked = excluded.locked,
                 metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "episodes", episode.id.0, ItemRef::Episode(episode.id))?,
                ":show": episode.show_id.0,
                ":numbers": Json(episode.numbers),
                ":source": episode.source.map(Json),
                ":added": episode.added.0,
                ":original_filename": episode.original_filename,
                ":watched": episode.user.watched,
                ":play_count": episode.user.play_count,
                ":last_played": episode.user.last_played.map(|time| time.0),
                ":user_rating": episode.user.rating,
                ":note": episode.user.note,
                ":locked": Json(&episode.locked),
                ":metadata": Json(&episode.metadata),
            },
            |row| row.get(0).map(EpisodeId),
        )?;
    files::save(tx, ItemRef::Episode(id), &episode.files)?;
    Ok(id)
}
