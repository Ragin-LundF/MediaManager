use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MovieId, ShowId, Timestamp};
use mm_domain::rows::{UserData, UserDataChange};
use mm_domain::tv::EpisodeNumbers;
use rusqlite::{Row, params};

use crate::sql::json;
use crate::{Error, Result, Store};

const MOVIES: &str = r#"SELECT id, library_id, title, metadata -> '$.ids' AS ids, watched, last_played,
            user_rating, user_rated, added,
            EXISTS (SELECT 1 FROM media_files f
                    WHERE f.movie_id = movies.id AND f.role = '"video"' AND f.missing = 0) AS has_video
     FROM movies ORDER BY id"#;
const SHOWS: &str = "SELECT id, library_id, title, metadata -> '$.ids' AS ids, 0 AS watched,
            NULL AS last_played, user_rating, user_rated, added, 0 AS has_video FROM shows ORDER BY id";
const EPISODES: &str = r#"SELECT e.id, s.library_id, s.title, s.metadata -> '$.ids' AS ids, e.watched, e.last_played, e.user_rating, e.user_rated, e.added, e.numbers,
            s.episode_order, e.metadata -> '$.ids' AS episode_ids, e.show_id,
            (SELECT json_group_array(f.id) FROM episode_files l JOIN media_files f ON f.id = l.file_id
             WHERE l.episode_id = e.id AND f.role = '"video"') AS videos,
            EXISTS (SELECT 1 FROM episode_files l JOIN media_files f ON f.id = l.file_id
                    WHERE l.episode_id = e.id AND f.role = '"video"' AND f.missing = 0) AS has_video
     FROM episodes e JOIN shows s ON s.id = e.show_id ORDER BY e.show_id, e.id"#;

impl Store {
    /// What the user did with every movie, show and episode of all libraries.
    pub fn user_data(&self) -> Result<Vec<UserData>> {
        self.read(|tx| {
            let mut all = Vec::new();
            for (sql, item) in [
                (MOVIES, (|id| ItemRef::Movie(MovieId(id))) as fn(i64) -> ItemRef),
                (SHOWS, |id| ItemRef::Show(ShowId(id))),
                (EPISODES, |id| ItemRef::Episode(EpisodeId(id))),
            ] {
                let mut statement = tx.prepare(sql)?;
                let rows = statement.query_map([], |row| user_data(row, item))?;
                all.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
            }
            Ok(all)
        })
    }

    /// Stores what the user did elsewhere, and gives the items that were rated anew since the change was planned; they
    /// keep that rating. Items that are gone are left out.
    pub fn save_user_data(&self, changes: &[UserDataChange]) -> Result<Vec<ItemRef>> {
        self.write(|tx| {
            let mut rated_since = Vec::new();
            for change in changes {
                let (table, id) = match change.item {
                    ItemRef::Movie(id) => ("movies", id.0),
                    ItemRef::Show(id) => ("shows", id.0),
                    ItemRef::Episode(id) => ("episodes", id.0),
                    _ => return Err(Error::ItemNotFound(change.item)),
                };
                if let Some((plays, last)) = change.watched {
                    let sql = format!(
                        "UPDATE {table} SET watched = 1, play_count = MAX(play_count, ?2),
                                last_played = NULLIF(MAX(COALESCE(last_played, 0), COALESCE(?3, 0)), 0) WHERE id = ?1"
                    );
                    tx.prepare_cached(&sql)?.execute(params![id, plays.max(1), last.map(|last| last.0)])?;
                }
                if let Some(rating) = change.rating {
                    let sql = format!(
                        "UPDATE {table} SET user_rating = ?2 WHERE id = ?1 AND user_rating IS ?3 AND user_rated IS ?4"
                    );
                    let known = params![id, rating.to, rating.from, rating.rated.map(|rated| rated.0)];
                    if tx.prepare_cached(&sql)?.execute(known)? == 0 {
                        rated_since.push(change.item);
                    }
                }
            }
            Ok(rated_since)
        })
    }
}

fn user_data(row: &Row<'_>, item: fn(i64) -> ItemRef) -> rusqlite::Result<UserData> {
    let item = item(row.get("id")?);
    let (mut number, mut shown_number, mut episode_ids) = (None, None, Vec::new());
    let (mut show, mut videos) = (None, Vec::new());
    if let ItemRef::Episode(_) = item {
        let numbers: EpisodeNumbers = json(row, "numbers")?;
        (number, shown_number) = (numbers.aired, numbers.in_order(json(row, "episode_order")?));
        episode_ids = json(row, "episode_ids")?;
        (show, videos) = (Some(ShowId(row.get("show_id")?)), json(row, "videos")?);
    }
    Ok(UserData {
        item,
        library: LibraryId(row.get("library_id")?),
        title: row.get("title")?,
        ids: json(row, "ids")?,
        number,
        shown_number,
        episode_ids,
        show,
        videos,
        watched: row.get("watched")?,
        last_played: row.get::<_, Option<i64>>("last_played")?.map(Timestamp),
        rating: row.get("user_rating")?,
        rated: row.get::<_, Option<i64>>("user_rated")?.map(Timestamp),
        added: Timestamp(row.get("added")?),
        has_video: row.get("has_video")?,
    })
}
