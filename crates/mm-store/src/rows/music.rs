use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use mm_domain::ids::{AlbumId, ArtistId, LibraryId, MediaFileId, RootId, Timestamp};
use mm_domain::metadata::ExternalId;
use mm_domain::music::{ALBUM_NFO, ARTIST_NFO, AudioFormat, TagProblem, VARIOUS_ARTISTS, cover_rank, is_folder_of};
use mm_domain::rows::{AlbumRow, ArtistRow, AttentionFlag, Home, ImageRef};
use rusqlite::{Connection, Row};

use super::flags;
use crate::files::{AUDIO, NFO, POSTER, gone_albums};
use crate::sql::{json, path, size};
use crate::{Result, Store};

impl Store {
    /// The albums of one library, or of all, in no particular order.
    pub fn album_rows(&self, library: Option<LibraryId>) -> Result<Vec<AlbumRow>> {
        self.read(|tx| {
            let library = library.map(|id| id.0);
            let source = "albums a JOIN media_files f ON f.album_id = a.id WHERE (?1 IS NULL OR a.library_id = ?1)";
            let mut files = images_and_nfo(tx, source, library)?;
            let gone = gone_albums(tx)?;
            let mut tracks = sum_tracks(tx, library, &gone)?;
            let holders = holders(tx, &gone)?;
            let mut statement = tx.prepare_cached(
                "SELECT a.id, a.library_id, a.artist_id, n.metadata ->> '$.name' AS artist,
                        a.metadata ->> '$.title' AS title, a.metadata ->> '$.sort_title' AS sort_title,
                        a.metadata ->> '$.year' AS year, a.metadata -> '$.genres' AS genres,
                        a.metadata -> '$.labels' AS labels, a.metadata -> '$.ids' AS ids,
                        (a.metadata ->> '$.ratings[0].value') * 10.0 / (a.metadata ->> '$.ratings[0].max') AS rating,
                        a.tag_problems, a.added, a.needs_review, a.root_id, a.folder, r.offline
                 FROM albums a JOIN artists n ON n.id = a.artist_id JOIN library_roots r ON r.id = a.root_id
                 WHERE ?1 IS NULL OR a.library_id = ?1",
            )?;
            let albums = statement.query_map([library], |row| {
                let id = row.get("id")?;
                let files = files.remove(&id).unwrap_or_default();
                album_row(row, &files, tracks.remove(&id).unwrap_or_default(), gone.contains(&AlbumId(id)), &holders)
            })?;
            Ok(albums.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The artists of one library, or of all, in no particular order. Without those whose albums are all gone.
    pub fn artist_rows(&self, library: Option<LibraryId>) -> Result<Vec<ArtistRow>> {
        let mut albums: HashMap<ArtistId, Vec<AlbumRow>> = HashMap::new();
        for album in self.album_rows(library)?.into_iter().filter(|album| !album.gone) {
            albums.entry(album.artist_id).or_default().push(album);
        }
        self.read(|tx| {
            let holders = holders(tx, &gone_albums(tx)?)?;
            let library = library.map(|id| id.0);
            let source = "artists a JOIN media_files f ON f.artist_id = a.id WHERE (?1 IS NULL OR a.library_id = ?1)";
            let mut files = images_and_nfo(tx, source, library)?;
            let mut statement = tx.prepare_cached(
                "SELECT id, library_id, root_id, folder, added, needs_review, metadata ->> '$.name' AS name,
                        metadata ->> '$.sort_name' AS sort_name, metadata -> '$.genres' AS genres,
                        metadata -> '$.ids' AS ids
                 FROM artists WHERE ?1 IS NULL OR library_id = ?1",
            )?;
            let mut rows = statement.query([library])?;
            let mut artists = Vec::new();
            while let Some(row) = rows.next()? {
                let id = row.get("id")?;
                if let Some(albums) = albums.get(&ArtistId(id)) {
                    artists.push(artist_row(row, albums, &files.remove(&id).unwrap_or_default(), &holders)?);
                }
            }
            Ok(artists)
        })
    }
}

type Holders = HashMap<(i64, PathBuf), (Option<i64>, usize)>;

/// The folders of albums that are not gone and those above, with the artist and number of the albums in or below them.
/// `None` when there are several artists.
fn holders(tx: &Connection, gone: &HashSet<AlbumId>) -> rusqlite::Result<Holders> {
    let mut statement = tx.prepare_cached("SELECT id, root_id, folder, artist_id FROM albums")?;
    let mut rows = statement.query([])?;
    let mut holders = Holders::new();
    while let Some(row) = rows.next()? {
        if gone.contains(&AlbumId(row.get("id")?)) {
            continue;
        }
        let (root, artist): (i64, i64) = (row.get("root_id")?, row.get("artist_id")?);
        for folder in path(row, "folder")?.ancestors() {
            let (only, count) = holders.entry((root, folder.to_owned())).or_insert((Some(artist), 0));
            *only = only.filter(|only| *only == artist);
            *count += 1;
        }
    }
    Ok(holders)
}

#[derive(Default)]
struct Files {
    cover: Option<(usize, ImageRef)>,
    has_nfo: bool,
}

fn images_and_nfo(tx: &Connection, source: &str, library: Option<i64>) -> rusqlite::Result<HashMap<i64, Files>> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT a.id AS owner, f.id, f.path, f.role, f.modified FROM {source}
             AND f.role IN ('{NFO}', '{POSTER}') AND NOT f.missing ORDER BY f.id"
    ))?;
    let mut rows = statement.query([library])?;
    let mut all: HashMap<i64, Files> = HashMap::new();
    while let Some(row) = rows.next()? {
        let files = all.entry(row.get("owner")?).or_default();
        let name = super::name_of(&path(row, "path")?);
        if row.get_ref("role")?.as_str()? == NFO {
            // Media servers read no others.
            files.has_nfo |= [ALBUM_NFO, ARTIST_NFO].iter().any(|nfo| name.eq_ignore_ascii_case(nfo));
            continue;
        }
        let rank = cover_rank(&name);
        if files.cover.is_none_or(|(best, _)| rank < best) {
            let image = ImageRef { file_id: MediaFileId(row.get("id")?), modified: Timestamp(row.get("modified")?) };
            files.cover = Some((rank, image));
        }
    }
    Ok(all)
}

#[derive(Default)]
struct Tracks {
    count: u32,
    discs: HashSet<u32>,
    seconds: u32,
    size: u64,
    formats: BTreeSet<String>,
    is_lossy: bool,
}

/// Of an album that is gone all tracks count, else only those that are there.
fn sum_tracks(
    tx: &Connection,
    library: Option<i64>,
    gone: &HashSet<AlbumId>,
) -> rusqlite::Result<HashMap<i64, Tracks>> {
    let mut statement = tx.prepare_cached(
        "SELECT t.album_id, t.disc, t.audio, f.size, f.missing
         FROM albums a JOIN tracks t ON t.album_id = a.id JOIN media_files f ON f.track_id = t.id
         WHERE (?1 IS NULL OR a.library_id = ?1) AND f.role = ?2",
    )?;
    let mut rows = statement.query(rusqlite::params![library, AUDIO])?;
    let mut albums: HashMap<i64, Tracks> = HashMap::new();
    while let Some(row) = rows.next()? {
        let album = row.get("album_id")?;
        if row.get("missing")? && !gone.contains(&AlbumId(album)) {
            continue;
        }
        let tracks = albums.entry(album).or_default();
        tracks.count += 1;
        tracks.discs.extend(row.get::<_, Option<u32>>("disc")?);
        tracks.size += size(row, "size")?;
        let audio: Option<AudioFormat> = json(row, "audio")?;
        tracks.is_lossy |= audio.as_ref().is_none_or(|audio| !audio.lossless);
        if let Some(audio) = audio {
            tracks.seconds = tracks.seconds.saturating_add(audio.duration_seconds);
            tracks.formats.insert(audio.name);
        }
    }
    Ok(albums)
}

fn album_row(
    row: &Row<'_>,
    files: &Files,
    tracks: Tracks,
    gone: bool,
    holders: &Holders,
) -> rusqlite::Result<AlbumRow> {
    let ids: Vec<ExternalId> = json(row, "ids")?;
    // The id of the artist does not say which album it is.
    let is_of_album = |id: &ExternalId| !id.provider.is_artist();
    let tag_problems: Vec<TagProblem> = json(row, "tag_problems")?;
    let folder: PathBuf = path(row, "folder")?;
    // Without a folder of its own there is no place for its files, so they are not missing.
    let is_own = !folder.as_os_str().is_empty()
        && holders.get(&(row.get("root_id")?, folder.clone())).is_none_or(|(_, count)| *count == 1);
    let mut attention = flags([
        (AttentionFlag::Unidentified, !ids.iter().any(is_of_album)),
        (AttentionFlag::NeedsReview, row.get("needs_review")?),
        (AttentionFlag::MissingNfo, is_own && !files.has_nfo),
        (AttentionFlag::MissingPoster, is_own && files.cover.is_none()),
        (AttentionFlag::IncompleteTags, !tag_problems.is_empty()),
        (AttentionFlag::MissingVideo, gone || row.get("offline")?),
    ]);
    super::calm(&mut attention, false, gone);
    Ok(AlbumRow {
        id: AlbumId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        artist_id: ArtistId(row.get("artist_id")?),
        artist: row.get("artist")?,
        title: row.get("title")?,
        sort_title: row.get("sort_title")?,
        year: row.get("year")?,
        cover: files.cover.map(|(_, image)| image),
        genres: json(row, "genres")?,
        labels: json(row, "labels")?,
        rating: row.get("rating")?,
        formats: tracks.formats.into_iter().collect(),
        lossless: !tracks.is_lossy,
        disc_count: u32::try_from(tracks.discs.len()).unwrap_or(u32::MAX).max(1),
        track_count: tracks.count,
        duration_seconds: tracks.seconds,
        size: tracks.size,
        home: Home { root: RootId(row.get("root_id")?), folder, is_shared: false },
        name_differs: false,
        added: Timestamp(row.get("added")?),
        gone,
        tag_problems,
        attention,
    })
}

fn artist_row(row: &Row<'_>, albums: &[AlbumRow], files: &Files, holders: &Holders) -> rusqlite::Result<ArtistRow> {
    let name: String = row.get("name")?;
    let id: i64 = row.get("id")?;
    let root: Option<i64> = row.get("root_id")?;
    let is_one = name != VARIOUS_ARTISTS;
    let home = root.map(|root| Ok::<_, rusqlite::Error>((root, path(row, "folder")?))).transpose()?;
    let home = home.filter(|(_, folder)| is_folder_of(folder, &name));
    let has_folder = home.is_some();
    let is_own = home.is_some_and(|home| holders.get(&home).is_none_or(|(artist, _)| *artist == Some(id)));
    let mut genres: Vec<String> = json(row, "genres")?;
    if genres.is_empty() {
        genres =
            albums.iter().flat_map(|album| album.genres.iter().cloned()).collect::<BTreeSet<_>>().into_iter().collect();
    }
    Ok(ArtistRow {
        id: ArtistId(id),
        library_id: LibraryId(row.get("library_id")?),
        name,
        sort_name: row.get("sort_name")?,
        picture: files.cover.map(|(_, image)| image),
        genres,
        album_count: u32::try_from(albums.len()).unwrap_or(u32::MAX),
        track_count: albums.iter().map(|album| album.track_count).sum(),
        size: albums.iter().map(|album| album.size).sum(),
        has_folder,
        name_differs: false,
        added: Timestamp(row.get("added")?),
        attention: flags([
            (AttentionFlag::Unidentified, is_one && json::<Vec<ExternalId>>(row, "ids")?.is_empty()),
            (AttentionFlag::NeedsReview, is_one && row.get("needs_review")?),
            (AttentionFlag::MissingNfo, is_own && !files.has_nfo),
            (AttentionFlag::MissingPoster, is_own && files.cover.is_none()),
        ]),
    })
}
