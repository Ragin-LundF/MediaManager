//! Artists, albums and tracks.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::MediaFile;
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, LibraryId, RootId, Timestamp, TrackId};
use mm_domain::music::{Album, Artist, Track, is_folder_of};
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use crate::files::AUDIO;
use crate::sql::{Json, json, path, path_text};
use crate::{Result, Store, files, items};

/// Where an album lies and whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAlbum {
    pub id: AlbumId,
    pub root_id: RootId,
    pub folder: PathBuf,
    pub artist_id: ArtistId,
    pub is_gone: bool,
}

impl Store {
    pub fn artist(&self, id: ArtistId) -> Result<Option<Artist>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM artists WHERE id = ?1")?;
            let Some(mut artist) = statement.query_row([id.0], artist_without_files).optional()? else {
                return Ok(None);
            };
            let mut files = files::load(tx, "f.artist_id", "media_files f WHERE f.artist_id = ?1", [id.0])?;
            artist.files = files.remove(&id.0).unwrap_or_default();
            Ok(Some(artist))
        })
    }

    /// All artists of a library.
    pub fn artists(&self, library: LibraryId) -> Result<Vec<Artist>> {
        self.read(|tx| {
            let source = "artists a JOIN media_files f ON f.artist_id = a.id WHERE a.library_id = ?1";
            let mut files = files::load(tx, "a.id", source, [library.0])?;
            let mut statement = tx.prepare_cached("SELECT * FROM artists WHERE library_id = ?1 ORDER BY id")?;
            let artists = statement.query_map([library.0], |row| {
                let artist = artist_without_files(row)?;
                Ok(Artist { files: files.remove(&artist.id.0).unwrap_or_default(), ..artist })
            })?;
            Ok(artists.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores artists with their files and returns their ids in the same order.
    pub fn save_artists(&self, artists: &[Artist]) -> Result<Vec<ArtistId>> {
        self.write(|tx| artists.iter().map(|artist| save_artist(tx, artist)).collect())
    }

    pub fn album(&self, id: AlbumId) -> Result<Option<Album>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM albums WHERE id = ?1")?;
            let Some(mut album) = statement.query_row([id.0], album_without_files).optional()? else {
                return Ok(None);
            };
            let mut files = files::load(tx, "f.album_id", "media_files f WHERE f.album_id = ?1", [id.0])?;
            album.files = files.remove(&id.0).unwrap_or_default();
            Ok(Some(album))
        })
    }

    pub fn stored_albums(&self, library: LibraryId) -> Result<Vec<StoredAlbum>> {
        self.read(|tx| {
            let gone = files::gone_albums(tx)?;
            let mut statement = tx.prepare_cached(
                "SELECT id, root_id, folder, artist_id FROM albums WHERE library_id = ?1 ORDER BY id",
            )?;
            let albums = statement.query_map([library.0], |row| {
                let id = AlbumId(row.get("id")?);
                Ok(StoredAlbum {
                    id,
                    root_id: RootId(row.get("root_id")?),
                    folder: path(row, "folder")?,
                    artist_id: ArtistId(row.get("artist_id")?),
                    is_gone: gone.contains(&id),
                })
            })?;
            Ok(albums.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The tracks of an album in their order: by disc and number, those without one last.
    pub fn tracks(&self, album: AlbumId) -> Result<Vec<Track>> {
        self.read(|tx| {
            let source = "tracks t JOIN media_files f ON f.track_id = t.id WHERE t.album_id = ?1";
            let mut files = files::load(tx, "t.id", source, [album.0])?;
            let mut statement = tx.prepare_cached("SELECT * FROM tracks WHERE album_id = ?1")?;
            let tracks = statement.query_map([album.0], |row| track(row, &mut files))?;
            let mut tracks = tracks.collect::<rusqlite::Result<Vec<_>>>()?;
            let place = |track: &Track| (track.disc.is_none(), track.disc, track.number.is_none(), track.number);
            let path = |track: &Track| track.files.first().map(|file| file.path.clone());
            tracks.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| path(a).cmp(&path(b))));
            Ok(tracks)
        })
    }

    pub fn track(&self, id: TrackId) -> Result<Option<Track>> {
        self.read(|tx| {
            let mut files = files::load(tx, "f.track_id", "media_files f WHERE f.track_id = ?1", [id.0])?;
            let mut statement = tx.prepare_cached("SELECT * FROM tracks WHERE id = ?1")?;
            Ok(statement.query_row([id.0], |row| track(row, &mut files)).optional()?)
        })
    }

    /// The album of each track of a library; `None` for loose ones.
    pub fn albums_of_tracks(&self, library: LibraryId) -> Result<HashMap<TrackId, Option<AlbumId>>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT t.id, t.album_id FROM tracks t JOIN library_roots r ON r.id = t.root_id WHERE r.library_id = ?1",
            )?;
            let tracks = statement
                .query_map([library.0], |row| Ok((TrackId(row.get(0)?), row.get::<_, Option<i64>>(1)?.map(AlbumId))))?;
            Ok(tracks.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Loose audio files that make no album, relative to their root.
    pub fn loose_tracks(&self, root: RootId) -> Result<Vec<PathBuf>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT f.path FROM tracks t JOIN media_files f ON f.track_id = t.id
                 WHERE t.root_id = ?1 AND t.album_id IS NULL AND f.role = ?2 AND NOT f.missing",
            )?;
            let paths = statement.query_map(params![root.0, AUDIO], |row| path(row, "path"))?;
            Ok(paths.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The next scan takes damaged files for changed and reads them again. `folders`: only below these, relative to the
    /// root; an empty one stands for the files directly in it.
    pub fn forget_damaged_tracks(&self, root: RootId, folders: Option<&[PathBuf]>) -> Result<()> {
        let is_wanted = |file: &Path| {
            let is_in = |folder: &PathBuf| {
                if folder.as_os_str().is_empty() { file.parent() == Some(folder) } else { file.starts_with(folder) }
            };
            folders.is_none_or(|folders| folders.iter().any(is_in))
        };
        self.write(|tx| {
            let damaged = tx
                .prepare_cached(
                    "SELECT f.id, f.path FROM tracks t JOIN media_files f ON f.track_id = t.id
                     WHERE t.root_id = ?1 AND t.audio IS NULL AND f.role = ?2",
                )?
                .query_map(params![root.0, AUDIO], |row| Ok((row.get::<_, i64>("id")?, path(row, "path")?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (file, _) in damaged.iter().filter(|(_, file)| is_wanted(file)) {
                tx.prepare_cached("UPDATE media_files SET modified = 0 WHERE id = ?1")?.execute([file])?;
            }
            Ok(())
        })
    }

    /// Stores albums with all their tracks, and forgets tracks that are not among them. The `album_id` of the tracks does
    /// not matter.
    pub fn save_albums(&self, albums: &[(Album, Vec<Track>)]) -> Result<Vec<AlbumId>> {
        self.write(|tx| albums.iter().map(|(album, tracks)| save_album(tx, album, tracks)).collect())
    }

    /// Whether its folder holds nothing but this album: no library folder, and no other album lies below it.
    pub fn album_has_own_folder(&self, album: &Album) -> Result<bool> {
        Ok(!album.folder.as_os_str().is_empty()
            && !self.holds_album(album.root_id, &album.folder, "id <> ?3", album.id.0)?)
    }

    /// Whether the artist has a folder with their name and without albums by others.
    pub fn artist_has_own_folder(&self, artist: &Artist) -> Result<bool> {
        let named = artist.home.as_ref().filter(|(_, folder)| is_folder_of(folder, &artist.metadata.name));
        let Some((root, folder)) = named else { return Ok(false) };
        Ok(!self.holds_album(*root, folder, "artist_id <> ?3", artist.id.0)?)
    }

    /// Whether an album that is not gone and fits `which` lies in or below a folder.
    fn holds_album(&self, root: RootId, folder: &Path, which: &str, id: i64) -> Result<bool> {
        let folder = path_text(folder)?;
        self.read(|tx| {
            let mut statement = tx.prepare_cached(&format!(
                "SELECT EXISTS (SELECT 1 FROM albums WHERE root_id = ?1 AND {which}
                     AND (folder = ?2 OR substr(folder, 1, length(?2) + 1) = ?2 || '/')
                     AND EXISTS (SELECT 1 FROM tracks t JOIN media_files f ON f.track_id = t.id
                                 WHERE t.album_id = albums.id AND f.role = '{AUDIO}' AND NOT f.missing))"
            ))?;
            Ok(statement.query_row(params![root.0, folder, id], |row| row.get(0))?)
        })
    }

    /// Marks an album or artist whose automatic match was not certain, or clears the mark.
    pub fn set_music_needs_review(&self, item: ItemRef, needs_review: bool) -> Result<()> {
        let (sql, id) = match item {
            ItemRef::Album(id) => ("UPDATE albums SET needs_review = ?1 WHERE id = ?2", id.0),
            ItemRef::Artist(id) => ("UPDATE artists SET needs_review = ?1 WHERE id = ?2", id.0),
            _ => return Ok(()),
        };
        self.write(|tx| Ok(tx.prepare_cached(sql)?.execute(params![needs_review, id]).map(|_| ())?))
    }

    /// Remembers albums and artists that wait for a match, for the next start of the app. Those that are gone are left
    /// out. `options` belongs to the caller.
    pub fn add_waiting_matches(&self, items: &[ItemRef], options: &str) -> Result<()> {
        self.write(|tx| {
            for item in items {
                let (sql, id) = match item {
                    ItemRef::Album(id) => (
                        "INSERT INTO waiting_matches (album_id, options) SELECT id, ?2 FROM albums WHERE id = ?1
                         ON CONFLICT (album_id) DO UPDATE SET options = excluded.options",
                        id.0,
                    ),
                    ItemRef::Artist(id) => (
                        "INSERT INTO waiting_matches (artist_id, options) SELECT id, ?2 FROM artists WHERE id = ?1
                         ON CONFLICT (artist_id) DO UPDATE SET options = excluded.options",
                        id.0,
                    ),
                    _ => continue,
                };
                tx.prepare_cached(sql)?.execute(params![id, options])?;
            }
            Ok(())
        })
    }

    pub fn remove_waiting_matches(&self, items: &[ItemRef]) -> Result<()> {
        self.write(|tx| {
            for item in items {
                let (sql, id) = match item {
                    ItemRef::Album(id) => ("DELETE FROM waiting_matches WHERE album_id = ?1", id.0),
                    ItemRef::Artist(id) => ("DELETE FROM waiting_matches WHERE artist_id = ?1", id.0),
                    _ => continue,
                };
                tx.prepare_cached(sql)?.execute([id])?;
            }
            Ok(())
        })
    }

    /// In the order they were added, with their library and options.
    pub fn waiting_matches(&self) -> Result<Vec<(LibraryId, ItemRef, String)>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT w.album_id, w.artist_id, w.options, COALESCE(a.library_id, n.library_id) AS library_id
                 FROM waiting_matches w LEFT JOIN albums a ON a.id = w.album_id LEFT JOIN artists n ON n.id = w.artist_id
                 ORDER BY w.id",
            )?;
            let waiting = statement.query_map([], |row| {
                let album = row.get::<_, Option<i64>>("album_id")?.map(|id| ItemRef::Album(AlbumId(id)));
                let artist = || Ok::<_, rusqlite::Error>(ItemRef::Artist(ArtistId(row.get("artist_id")?)));
                Ok((LibraryId(row.get("library_id")?), album.map_or_else(artist, Ok)?, row.get("options")?))
            })?;
            Ok(waiting.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Stores tracks that belong to no album.
    pub fn save_loose_tracks(&self, tracks: &[Track]) -> Result<()> {
        self.write(|tx| tracks.iter().try_for_each(|track| save_track(tx, None, track).map(|_| ())))
    }

    /// Remembers files that belong to no item, so that a scan reports them only once.
    pub fn save_files_of_nobody(&self, files: &[MediaFile]) -> Result<()> {
        self.write(|tx| files.iter().try_for_each(|file| files::save_file(tx, None, file).map(|_| ())))
    }

    /// Files that belong to an artist or to nobody. All of them lie in folders above albums.
    pub fn files_above_albums(&self, library: LibraryId) -> Result<Vec<MediaFile>> {
        self.read(|tx| {
            let source = "library_roots r JOIN media_files f ON f.root_id = r.id
                          WHERE r.library_id = ?1 AND NOT f.missing AND f.album_id IS NULL AND f.track_id IS NULL";
            Ok(files::load(tx, "r.library_id", source, [library.0])?.remove(&library.0).unwrap_or_default())
        })
    }

    /// Forgets what has nothing left in it: loose tracks that are gone, albums without tracks, artists without albums.
    /// Albums whose tracks were all deleted stay. `true` when there was something.
    pub fn tidy_music(&self, library: LibraryId) -> Result<bool> {
        const ROOTS: &str = "(SELECT id FROM library_roots WHERE library_id = ?1)";
        self.write(|tx| {
            let mut removed = 0;
            for sql in [
                format!(
                    "DELETE FROM tracks WHERE root_id IN {ROOTS} AND album_id IS NULL AND NOT EXISTS
                         (SELECT 1 FROM media_files WHERE track_id = tracks.id AND role = '{AUDIO}' AND NOT missing)"
                ),
                "DELETE FROM albums WHERE library_id = ?1
                     AND NOT EXISTS (SELECT 1 FROM tracks WHERE album_id = albums.id)"
                    .to_owned(),
                // Their files are still there.
                "UPDATE media_files SET artist_id = NULL WHERE artist_id IN (SELECT id FROM artists WHERE library_id = ?1
                     AND NOT EXISTS (SELECT 1 FROM albums WHERE artist_id = artists.id))"
                    .to_owned(),
                "DELETE FROM artists WHERE library_id = ?1
                     AND NOT EXISTS (SELECT 1 FROM albums WHERE artist_id = artists.id)"
                    .to_owned(),
                format!(
                    "DELETE FROM media_files WHERE root_id IN {ROOTS} AND missing
                         AND COALESCE(artist_id, album_id, track_id) IS NULL"
                ),
            ] {
                removed += tx.prepare_cached(&sql)?.execute([library.0])?;
            }
            Ok(removed > 0)
        })
    }
}

fn artist_without_files(row: &Row<'_>) -> rusqlite::Result<Artist> {
    let root = row.get::<_, Option<i64>>("root_id")?.map(RootId);
    let folder = row.get::<_, Option<String>>("folder")?.map(PathBuf::from);
    Ok(Artist {
        id: ArtistId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        home: root.zip(folder),
        metadata: json(row, "metadata")?,
        locked: json(row, "locked")?,
        added: Timestamp(row.get("added")?),
        files: Vec::new(),
    })
}

fn album_without_files(row: &Row<'_>) -> rusqlite::Result<Album> {
    Ok(Album {
        id: AlbumId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        artist_id: ArtistId(row.get("artist_id")?),
        root_id: RootId(row.get("root_id")?),
        folder: path(row, "folder")?,
        metadata: json(row, "metadata")?,
        locked: json(row, "locked")?,
        tag_problems: json(row, "tag_problems")?,
        added: Timestamp(row.get("added")?),
        files: Vec::new(),
    })
}

fn track(row: &Row<'_>, files: &mut HashMap<i64, Vec<MediaFile>>) -> rusqlite::Result<Track> {
    let id = row.get("id")?;
    Ok(Track {
        id: TrackId(id),
        album_id: row.get::<_, Option<i64>>("album_id")?.map(AlbumId),
        root_id: RootId(row.get("root_id")?),
        disc: row.get("disc")?,
        number: row.get("number")?,
        title: row.get("title")?,
        tags: json(row, "tags")?,
        audio: json(row, "audio")?,
        files: files.remove(&id).unwrap_or_default(),
    })
}

fn save_artist(tx: &Connection, artist: &Artist) -> Result<ArtistId> {
    let id = tx
        .prepare_cached(
            "INSERT INTO artists (id, library_id, root_id, folder, added, locked, metadata)
             VALUES (:id, :library, :root, :folder, :added, :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, root_id = excluded.root_id,
                 folder = excluded.folder, added = excluded.added, locked = excluded.locked, metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "artists", artist.id.0, ItemRef::Artist(artist.id))?,
                ":library": artist.library_id.0,
                ":root": artist.home.as_ref().map(|(root, _)| root.0),
                ":folder": artist.home.as_ref().map(|(_, folder)| path_text(folder)).transpose()?,
                ":added": artist.added.0,
                ":locked": Json(&artist.locked),
                ":metadata": Json(&artist.metadata),
            },
            |row| row.get(0).map(ArtistId),
        )?;
    files::save(tx, ItemRef::Artist(id), &artist.files)?;
    Ok(id)
}

fn save_album(tx: &Connection, album: &Album, tracks: &[Track]) -> Result<AlbumId> {
    let id = tx
        .prepare_cached(
            "INSERT INTO albums (id, library_id, artist_id, root_id, folder, tag_problems, added, locked, metadata)
             VALUES (:id, :library, :artist, :root, :folder, :tag_problems, :added, :locked, :metadata)
             ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, artist_id = excluded.artist_id,
                 root_id = excluded.root_id, folder = excluded.folder, tag_problems = excluded.tag_problems,
                 added = excluded.added, locked = excluded.locked, metadata = excluded.metadata
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": items::upsert_id(tx, "albums", album.id.0, ItemRef::Album(album.id))?,
                ":library": album.library_id.0,
                ":artist": album.artist_id.0,
                ":root": album.root_id.0,
                ":folder": path_text(&album.folder)?,
                ":tag_problems": Json(&album.tag_problems),
                ":added": album.added.0,
                ":locked": Json(&album.locked),
                ":metadata": Json(&album.metadata),
            },
            |row| row.get(0).map(AlbumId),
        )?;
    files::save(tx, ItemRef::Album(id), &album.files)?;
    let kept = tracks.iter().map(|track| save_track(tx, Some(id), track)).collect::<Result<HashSet<_>>>()?;
    let stored: Vec<i64> = tx
        .prepare_cached("SELECT id FROM tracks WHERE album_id = ?1")?
        .query_map([id.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for track in stored.into_iter().filter(|track| !kept.contains(&TrackId(*track))) {
        tx.prepare_cached("DELETE FROM tracks WHERE id = ?1")?.execute([track])?;
    }
    Ok(id)
}

/// A track that lost its album since it was read is stored anew: it holds nothing that its file does not say.
fn save_track(tx: &Connection, album: Option<AlbumId>, track: &Track) -> Result<TrackId> {
    let is_stored = tx.prepare_cached("SELECT 1 FROM tracks WHERE id = ?1")?.exists([track.id.0])?;
    let id = tx
        .prepare_cached(
            "INSERT INTO tracks (id, root_id, album_id, disc, number, title, tags, audio)
             VALUES (:id, :root, :album, :disc, :number, :title, :tags, :audio)
             ON CONFLICT (id) DO UPDATE SET root_id = excluded.root_id, album_id = excluded.album_id,
                 disc = excluded.disc, number = excluded.number, title = excluded.title, tags = excluded.tags,
                 audio = excluded.audio
             RETURNING id",
        )?
        .query_row(
            named_params! {
                ":id": is_stored.then_some(track.id.0),
                ":root": track.root_id.0,
                ":album": album.map(|album| album.0),
                ":disc": track.disc,
                ":number": track.number,
                ":title": track.title,
                ":tags": Json(&track.tags),
                ":audio": track.audio.as_ref().map(Json),
            },
            |row| row.get(0).map(TrackId),
        )?;
    files::save(tx, ItemRef::Track(id), &track.files)?;
    Ok(id)
}
