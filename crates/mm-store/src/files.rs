//! Files of all items, and what scan, probe and thumbnails need to know about them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileProblem, FileRole, KnownFile, KnownFolder, MediaFile};
use mm_domain::ids::{
    AlbumId, ArtistId, EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, MovieSetId, RootId, SeasonId, ShowId,
    Timestamp, TrackId,
};
use mm_domain::rows::ImageRef;
use mm_domain::streams::MediaInfo;
use rusqlite::{Connection, OptionalExtension, Params, Row, named_params, params};

use crate::items::remove;
use crate::sql::{Json, json, path, path_text, size, size_to_sql};
use crate::{Result, Store};

/// Roles as `Json<FileRole>` writes them.
pub const VIDEO: &str = r#""video""#;
pub const AUDIO: &str = r#""audio""#;
pub const NFO: &str = r#""nfo""#;
pub const POSTER: &str = r#"{"artwork":"poster"}"#;
pub const FANART: &str = r#"{"artwork":"fanart"}"#;
pub const THUMB: &str = r#"{"artwork":"thumb"}"#;

/// A file that is shown for a title.
#[derive(Debug, Clone)]
pub struct ShownImage {
    pub image: ImageRef,
    pub kind: ArtworkKind,
    /// Folder of the library.
    pub root: PathBuf,
    /// Of the file itself, absolute.
    pub path: PathBuf,
}

/// Movies whose videos were all deleted. On a drive that is away nothing is newly missing.
pub fn gone_movies(tx: &Connection) -> rusqlite::Result<HashSet<MovieId>> {
    let mut statement = tx.prepare_cached(
        "SELECT movie_id FROM media_files WHERE movie_id IS NOT NULL AND role = ?1
         GROUP BY movie_id HAVING min(missing)",
    )?;
    statement.query_map([VIDEO], |row| Ok(MovieId(row.get(0)?)))?.collect()
}

/// The same for shows. One that never had a video is not gone.
pub fn gone_shows(tx: &Connection) -> rusqlite::Result<HashSet<ShowId>> {
    let mut statement = tx.prepare_cached(
        "SELECT e.show_id FROM media_files f
         JOIN episode_files l ON l.file_id = f.id JOIN episodes e ON e.id = l.episode_id
         WHERE f.role = ?1 GROUP BY e.show_id HAVING min(f.missing)",
    )?;
    statement.query_map([VIDEO], |row| Ok(ShowId(row.get(0)?)))?.collect()
}

/// The same for albums. One whose files are forgotten, because another album has their paths now, is gone too.
pub fn gone_albums(tx: &Connection) -> rusqlite::Result<HashSet<AlbumId>> {
    let mut statement = tx.prepare_cached(
        "SELECT album_id FROM tracks WHERE album_id IS NOT NULL EXCEPT
         SELECT t.album_id FROM media_files f JOIN tracks t ON t.id = f.track_id WHERE f.role = ?1 AND NOT f.missing",
    )?;
    statement.query_map([AUDIO], |row| Ok(AlbumId(row.get(0)?)))?.collect()
}

impl Store {
    /// Every file of a library, to compare with what a scan finds on disk.
    pub fn known_files(&self, library: LibraryId) -> Result<Vec<KnownFile>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT f.id, f.root_id, f.path, f.role, f.size, f.modified, f.missing,
                        f.movie_id, f.set_id, f.show_id, f.season_id, f.artist_id, f.album_id,
                        f.track_id, e.episode_id
                 FROM library_roots r
                 JOIN media_files f ON f.root_id = r.id
                 LEFT JOIN episode_files e ON e.file_id = f.id
                 WHERE r.library_id = ?1
                 ORDER BY f.id, e.episode_id",
            )?;
            let mut rows = statement.query([library.0])?;
            let mut files: Vec<KnownFile> = Vec::new();
            while let Some(row) = rows.next()? {
                let id = MediaFileId(row.get("id")?);
                let owner = owner(row)?;
                match files.last_mut() {
                    Some(last) if last.id == id => last.owners.extend(owner),
                    _ => files.push(KnownFile {
                        id,
                        root_id: RootId(row.get("root_id")?),
                        path: path(row, "path")?,
                        role: json(row, "role")?,
                        size: size(row, "size")?,
                        modified: Timestamp(row.get("modified")?),
                        missing: row.get("missing")?,
                        owners: owner.into_iter().collect(),
                    }),
                }
            }
            Ok(files)
        })
    }

    /// The folders of all shows and albums of a library, and those the user said something about.
    pub fn known_folders(&self, library: LibraryId) -> Result<Vec<KnownFolder>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT root_id, folder, 1 AS is_show FROM shows WHERE library_id = ?1
                 UNION ALL
                 SELECT a.root_id, a.folder, 0 FROM albums a WHERE a.library_id = ?1 AND EXISTS
                     (SELECT 1 FROM tracks t JOIN media_files f ON f.track_id = t.id
                      WHERE t.album_id = a.id AND NOT f.missing)
                 UNION ALL
                 SELECT k.root_id, k.folder, k.is_show
                 FROM library_roots r JOIN folder_kinds k ON k.root_id = r.id WHERE r.library_id = ?1",
            )?;
            let folders = statement.query_map([library.0], |row| {
                Ok(KnownFolder {
                    root_id: RootId(row.get("root_id")?),
                    folder: path(row, "folder")?,
                    is_show: row.get("is_show")?,
                })
            })?;
            Ok(folders.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Remembers what the user said about folders, which replaces what was said about those below, and forgets the items
    /// that were something else.
    pub fn set_folder_kinds(&self, folders: &[KnownFolder], former: &[ItemRef]) -> Result<()> {
        self.write(|tx| {
            // `0` is the character behind `/`.
            let mut forget = tx.prepare_cached(
                "DELETE FROM folder_kinds
                 WHERE root_id = ?1 AND (folder = ?2 OR folder > ?2 || '/' AND folder < ?2 || '0')",
            )?;
            for folder in folders {
                forget.execute(params![folder.root_id.0, path_text(&folder.folder)?])?;
            }
            let mut insert =
                tx.prepare_cached("INSERT INTO folder_kinds (root_id, folder, is_show) VALUES (?1, ?2, ?3)")?;
            for folder in folders {
                insert.execute(params![folder.root_id.0, path_text(&folder.folder)?, folder.is_show])?;
            }
            remove(tx, former)
        })
    }

    pub fn set_files_missing(&self, files: &[MediaFileId], missing: bool) -> Result<()> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("UPDATE media_files SET missing = ?1 WHERE id = ?2")?;
            for file in files {
                statement.execute(params![missing, file.0])?;
            }
            Ok(())
        })
    }

    /// Videos that wait for `ffprobe`, with their absolute paths. Leaves out what cannot be reached.
    pub fn unprobed_videos(&self, library: LibraryId) -> Result<Vec<(MediaFileId, PathBuf)>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT f.id, r.path AS root, f.path
                 FROM library_roots r JOIN media_files f ON f.root_id = r.id
                 WHERE r.library_id = ?1 AND NOT r.offline AND f.role = ?2 AND NOT f.missing AND f.info IS NULL
                 ORDER BY f.id",
            )?;
            let files = statement
                .query_map(params![library.0, VIDEO], |row| Ok((MediaFileId(row.get("id")?), absolute_path(row)?)))?;
            Ok(files.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Videos that belong to no item, with their absolute paths, sorted by root and path.
    pub fn unassigned_videos(&self, library: LibraryId) -> Result<Vec<PathBuf>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT r.path AS root, v.path
                 FROM library_roots r JOIN unassigned_videos v ON v.root_id = r.id
                 WHERE r.library_id = ?1
                 ORDER BY r.id, v.path",
            )?;
            let videos = statement.query_map([library.0], absolute_path)?;
            Ok(videos.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Replaces those of one root; the paths are relative to it. `true` when others were stored before.
    pub fn set_unassigned_videos(&self, root: RootId, videos: &BTreeSet<PathBuf>) -> Result<bool> {
        self.write(|tx| {
            let stored: BTreeSet<String> = tx
                .prepare_cached("SELECT path FROM unassigned_videos WHERE root_id = ?1")?
                .query_map([root.0], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            // Only for people to read, so a name that is no Unicode does not stop the scan.
            let videos: BTreeSet<String> = videos.iter().map(|video| video.to_string_lossy().into_owned()).collect();
            if stored == videos {
                return Ok(false);
            }
            tx.execute("DELETE FROM unassigned_videos WHERE root_id = ?1", [root.0])?;
            let mut statement = tx.prepare_cached("INSERT INTO unassigned_videos (root_id, path) VALUES (?1, ?2)")?;
            for video in &videos {
                statement.execute(params![root.0, video])?;
            }
            Ok(true)
        })
    }

    /// Stores the results of `ffprobe`. A file it can read is readable, but its end may still be missing. Files that are gone by now are skipped.
    pub fn save_media_infos(&self, infos: &[(MediaFileId, MediaInfo)]) -> Result<()> {
        self.write(|tx| {
            let mut statement =
                tx.prepare_cached("UPDATE media_files SET info = ?1, problem = nullif(problem, ?3) WHERE id = ?2")?;
            for (file, info) in infos {
                statement.execute(params![Json(info), file.0, Json(FileProblem::Unreadable)])?;
            }
            Ok(())
        })
    }

    /// Absolute path of a file, e.g. to make the thumbnail of an [`mm_domain::rows::ImageRef`].
    pub fn file_path(&self, file: MediaFileId) -> Result<Option<PathBuf>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT r.path AS root, f.path FROM media_files f JOIN library_roots r ON r.id = f.root_id
                 WHERE f.id = ?1",
            )?;
            Ok(statement.query_row([file.0], absolute_path).optional()?)
        })
    }

    /// The images that the app shows for titles, without additional backdrops and those of drives that lost them.
    pub fn shown_images(&self) -> Result<Vec<ShownImage>> {
        self.read(|tx| {
            let mut statement = tx.prepare(
                "SELECT f.id, f.modified, f.role, r.path AS root, f.path FROM media_files f
                 JOIN library_roots r ON r.id = f.root_id
                 WHERE NOT f.missing AND f.role LIKE '{\"artwork\":%' ORDER BY f.id",
            )?;
            let mut rows = statement.query([])?;
            let mut images = Vec::new();
            while let Some(row) = rows.next()? {
                let FileRole::Artwork(kind) = json(row, "role")? else { continue };
                if kind != ArtworkKind::Extrafanart {
                    let image =
                        ImageRef { file_id: MediaFileId(row.get("id")?), modified: Timestamp(row.get("modified")?) };
                    images.push(ShownImage { image, kind, root: path(row, "root")?, path: absolute_path(row)? });
                }
            }
            Ok(images)
        })
    }

    /// Remembers for NFO files whether their content was damaged when they were read. Paths are relative to the root.
    pub fn set_files_damaged(&self, root: RootId, files: &[(PathBuf, bool)]) -> Result<()> {
        self.write(|tx| {
            let mut statement =
                tx.prepare_cached("UPDATE media_files SET damaged = ?1 WHERE root_id = ?2 AND path = ?3")?;
            for (file, damaged) in files {
                statement.execute(params![damaged, root.0, path_text(file)?])?;
            }
            Ok(())
        })
    }

    /// The album with the track that a file belongs to.
    pub fn album_of_file(&self, root: RootId, file: &Path) -> Result<Option<AlbumId>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT t.album_id FROM media_files f JOIN tracks t ON t.id = f.track_id
                 WHERE f.root_id = ?1 AND f.path = ?2",
            )?;
            let id = statement.query_row(params![root.0, path_text(file)?], |row| row.get::<_, Option<i64>>(0));
            Ok(id.optional()?.flatten().map(AlbumId))
        })
    }

    /// The next scan takes the file for changed and reads it again.
    pub fn forget_file_time(&self, root: RootId, file: &Path) -> Result<()> {
        self.write(|tx| {
            tx.prepare_cached("UPDATE media_files SET modified = 0 WHERE root_id = ?1 AND path = ?2")?
                .execute(params![root.0, path_text(file)?])?;
            Ok(())
        })
    }

    /// Whether something in the file would get lost when it is rewritten. False for a file that is not known.
    pub fn is_file_damaged(&self, file: MediaFileId) -> Result<bool> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT damaged FROM media_files WHERE id = ?1")?;
            Ok(statement.query_row([file.0], |row| row.get(0)).optional()?.unwrap_or(false))
        })
    }
}

fn absolute_path(row: &Row<'_>) -> rusqlite::Result<PathBuf> {
    Ok(path(row, "root")?.join(path(row, "path")?))
}

fn owner(row: &Row<'_>) -> rusqlite::Result<Option<ItemRef>> {
    let id = |column| row.get::<_, Option<i64>>(column);
    Ok(id("movie_id")?
        .map(|id| ItemRef::Movie(MovieId(id)))
        .or(id("set_id")?.map(|id| ItemRef::MovieSet(MovieSetId(id))))
        .or(id("show_id")?.map(|id| ItemRef::Show(ShowId(id))))
        .or(id("season_id")?.map(|id| ItemRef::Season(SeasonId(id))))
        .or(id("artist_id")?.map(|id| ItemRef::Artist(ArtistId(id))))
        .or(id("album_id")?.map(|id| ItemRef::Album(AlbumId(id))))
        .or(id("track_id")?.map(|id| ItemRef::Track(TrackId(id))))
        .or(id("episode_id")?.map(|id| ItemRef::Episode(EpisodeId(id)))))
}

/// Loads files grouped by the item they belong to. `owner` is the column with its id, `source` the rest of the query
/// after FROM; the files are `f` in it.
pub fn load(
    tx: &Connection,
    owner: &str,
    source: &str,
    params: impl Params,
) -> rusqlite::Result<HashMap<i64, Vec<MediaFile>>> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT {owner} AS owner, f.id, f.root_id, f.path, f.role, f.size, f.modified, f.part, f.version, f.missing,
                f.info
         FROM {source}
         ORDER BY f.path"
    ))?;
    let mut rows = statement.query(params)?;
    let mut files: HashMap<i64, Vec<MediaFile>> = HashMap::new();
    while let Some(row) = rows.next()? {
        files.entry(row.get("owner")?).or_default().push(media_file(row)?);
    }
    Ok(files)
}

fn media_file(row: &Row<'_>) -> rusqlite::Result<MediaFile> {
    Ok(MediaFile {
        id: MediaFileId(row.get("id")?),
        root_id: RootId(row.get("root_id")?),
        path: path(row, "path")?,
        role: json(row, "role")?,
        size: size(row, "size")?,
        modified: Timestamp(row.get("modified")?),
        part: row.get("part")?,
        version: row.get("version")?,
        missing: row.get("missing")?,
        info: json(row, "info")?,
    })
}

/// Makes `files` the files of `owner`. A path another item had goes to this one. Files keep their id when they are
/// renamed, and their technical data as long as they do not change.
pub fn save(tx: &Connection, owner: ItemRef, files: &[MediaFile]) -> Result<()> {
    make_room(tx, files)?;
    let mut kept = HashSet::new();
    for file in files {
        let id = save_file(tx, Some(owner), file)?;
        if let ItemRef::Episode(episode) = owner {
            tx.prepare_cached("INSERT OR IGNORE INTO episode_files (episode_id, file_id) VALUES (?1, ?2)")?
                .execute([episode.0, id])?;
        } else {
            tx.prepare_cached("DELETE FROM episode_files WHERE file_id = ?1")?.execute([id])?;
        }
        kept.insert(id);
    }
    // Deleting the last link of an episode file deletes the file, through a trigger.
    let (table, file_column, owner_column) = match owner {
        ItemRef::Movie(_) => ("media_files", "id", "movie_id"),
        ItemRef::MovieSet(_) => ("media_files", "id", "set_id"),
        ItemRef::Show(_) => ("media_files", "id", "show_id"),
        ItemRef::Season(_) => ("media_files", "id", "season_id"),
        ItemRef::Episode(_) => ("episode_files", "file_id", "episode_id"),
        ItemRef::Artist(_) => ("media_files", "id", "artist_id"),
        ItemRef::Album(_) => ("media_files", "id", "album_id"),
        ItemRef::Track(_) => ("media_files", "id", "track_id"),
    };
    let stored: Vec<i64> = tx
        .prepare_cached(&format!("SELECT {file_column} FROM {table} WHERE {owner_column} = ?1"))?
        .query_map([raw_id(owner)], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let new: Vec<&MediaFile> = files.iter().filter(|file| file.id == MediaFileId::NEW && !file.missing).collect();
    let missing: HashSet<i64> = files.iter().filter(|file| file.missing).map(|file| file.id.0).collect();
    for id in stored.iter().filter(|id| !kept.contains(id) || missing.contains(id)) {
        take_over_problem(tx, *id, &new)?;
    }
    for id in stored.into_iter().filter(|id| !kept.contains(id)) {
        tx.prepare_cached(&format!("DELETE FROM {table} WHERE {file_column} = ?1 AND {owner_column} = ?2"))?
            .execute([id, raw_id(owner)])?;
    }
    Ok(())
}

/// A video that was moved or renamed outside of the app is a new file with the size and time of the one that is gone.
fn take_over_problem(tx: &Connection, gone: i64, new: &[&MediaFile]) -> Result<()> {
    let mut statement = tx.prepare_cached(
        "UPDATE media_files AS new SET problem = old.problem FROM media_files AS old
         WHERE old.id = ?1 AND old.problem IS NOT NULL AND new.root_id = ?2 AND new.path = ?3
               AND new.role = old.role AND new.size = old.size AND new.modified = old.modified",
    )?;
    for file in new {
        statement.execute(params![gone, file.root_id.0, path_text(&file.path)?])?;
    }
    Ok(())
}

fn raw_id(item: ItemRef) -> i64 {
    match item {
        ItemRef::Movie(id) => id.0,
        ItemRef::MovieSet(id) => id.0,
        ItemRef::Show(id) => id.0,
        ItemRef::Season(id) => id.0,
        ItemRef::Episode(id) => id.0,
        ItemRef::Artist(id) => id.0,
        ItemRef::Album(id) => id.0,
        ItemRef::Track(id) => id.0,
    }
}

/// Moves renamed files out of the way first, so files can swap their names.
fn make_room(tx: &Connection, files: &[MediaFile]) -> Result<()> {
    let mut park =
        tx.prepare_cached("UPDATE media_files SET path = '//' || id WHERE id = ?1 AND (root_id <> ?2 OR path <> ?3)")?;
    for file in files.iter().filter(|file| file.id != MediaFileId::NEW) {
        park.execute(params![file.id.0, file.root_id.0, path_text(&file.path)?])?;
    }
    Ok(())
}

/// Stores one file. Only a hint of a music library belongs to nobody.
pub fn save_file(tx: &Connection, owner: Option<ItemRef>, file: &MediaFile) -> Result<i64> {
    let owned_by = |is_it: fn(&ItemRef) -> bool| owner.filter(is_it).map(raw_id);
    let path = path_text(&file.path)?;
    if file.id != MediaFileId::NEW {
        tx.prepare_cached("DELETE FROM media_files WHERE root_id = ?1 AND path = ?2 AND id <> ?3")?
            .execute(params![file.root_id.0, path, file.id.0])?;
        tx.prepare_cached("UPDATE media_files SET root_id = ?1, path = ?2 WHERE id = ?3")?.execute(params![
            file.root_id.0,
            path,
            file.id.0
        ])?;
    }
    let mut statement = tx.prepare_cached(
        "INSERT INTO media_files (root_id, movie_id, set_id, show_id, season_id, artist_id, album_id, track_id, path,
                                  role, size, modified, part, version, missing, info)
         VALUES (:root, :movie, :set, :show, :season, :artist, :album, :track, :path, :role, :size, :modified, :part,
                 :version, :missing, :info)
         ON CONFLICT (root_id, path) DO UPDATE SET
             movie_id = excluded.movie_id, set_id = excluded.set_id, show_id = excluded.show_id,
             season_id = excluded.season_id, artist_id = excluded.artist_id, album_id = excluded.album_id,
             track_id = excluded.track_id, role = excluded.role, size = excluded.size,
             modified = excluded.modified, part = excluded.part, version = excluded.version,
             missing = excluded.missing,
             damaged = damaged AND size = excluded.size AND modified = excluded.modified,
             problem = CASE WHEN size = excluded.size AND modified = excluded.modified THEN problem END,
             info = CASE WHEN excluded.info IS NOT NULL THEN excluded.info
                         WHEN size = excluded.size AND modified = excluded.modified THEN info END
         RETURNING id",
    )?;
    Ok(statement.query_row(
        named_params! {
            ":root": file.root_id.0,
            ":movie": owned_by(|owner| matches!(owner, ItemRef::Movie(_))),
            ":set": owned_by(|owner| matches!(owner, ItemRef::MovieSet(_))),
            ":show": owned_by(|owner| matches!(owner, ItemRef::Show(_))),
            ":season": owned_by(|owner| matches!(owner, ItemRef::Season(_))),
            ":artist": owned_by(|owner| matches!(owner, ItemRef::Artist(_))),
            ":album": owned_by(|owner| matches!(owner, ItemRef::Album(_))),
            ":track": owned_by(|owner| matches!(owner, ItemRef::Track(_))),
            ":path": path,
            ":role": Json(&file.role),
            ":size": size_to_sql(file.size),
            ":modified": file.modified.0,
            ":part": file.part,
            ":version": file.version,
            ":missing": file.missing,
            ":info": file.info.as_ref().map(Json),
        },
        |row| row.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use mm_domain::artwork::ArtworkKind;
    use mm_domain::files::FileRole;

    use super::*;

    #[test]
    fn role_constants_match_what_is_stored() {
        let roles = [
            (FileRole::Video, VIDEO),
            (FileRole::Audio, AUDIO),
            (FileRole::Nfo, NFO),
            (FileRole::Artwork(ArtworkKind::Poster), POSTER),
            (FileRole::Artwork(ArtworkKind::Fanart), FANART),
            (FileRole::Artwork(ArtworkKind::Thumb), THUMB),
        ];
        for (role, expected) in roles {
            assert_eq!(serde_json::to_string(&role).unwrap(), expected);
        }
    }
}
