//! Imports the albums of a music library. The tags of a file are read once, until the file changes.

mod albums;
mod artists;
mod tags;

use std::collections::{HashMap, HashSet};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, TrackId};
use mm_domain::locks::LockedFields;
use mm_domain::music::{Artist, ArtistMetadata, Track};
use mm_scan::music::artist_key;
use mm_scan::{AlbumGroup, FileChange, RootScan, ScannedFile, TrackGroup};
use mm_store::{Store, StoredAlbum};

pub(crate) use artists::{has_unknown_files, place_again};

use super::{Import, files};
use crate::jobs::Stop;

/// Albums per transaction. Their tags are read before it, so that nothing waits for a slow network drive.
const BATCH: usize = 25;

pub fn import(import: &Import, found: &RootScan) -> Result<(), Stop> {
    let (store, job) = (&import.core.store, import.job);
    if !found.albums.is_empty() {
        job.set_progress(0, u32::try_from(found.albums.len()).ok(), String::new);
        let mut known = Known::load(import)?;
        let albums = match_albums(import, &found.albums, &known);
        let reader = tags::Reader::new();
        for (groups, albums) in found.albums.chunks(BATCH).zip(albums.chunks(BATCH)) {
            let tracks = tags::read(import, &reader, groups, albums)?;
            let _changes = import.core.change_items();
            job.check()?;
            albums::store(import, &mut known, groups, albums, tracks)?;
        }
    }

    // Last, so that a scan that was cut off finds the same differences again.
    let changes = import.core.change_items();
    job.check()?;
    import.set_missing(&found.missing)?;
    drop(changes);
    // Always, as an earlier scan may have been cut off here.
    artists::arrange(import, &found.folders)?;
    let _changes = import.core.change_items();
    if store.set_unassigned_videos(import.root.id, &store.loose_tracks(import.root.id)?.into_iter().collect())? {
        import.note_change();
    }
    Ok(())
}

/// What the library has already.
struct Known {
    albums: Vec<StoredAlbum>,
    album_of: HashMap<TrackId, Option<AlbumId>>,
    /// By their key, with every artist this scan adds.
    artists: HashMap<String, ArtistId>,
}

impl Known {
    fn load(import: &Import) -> mm_store::Result<Self> {
        let (store, library) = (&import.core.store, import.library.id);
        let artists = store.artists(library)?.into_iter();
        Ok(Self {
            albums: store.stored_albums(library)?,
            album_of: store.albums_of_tracks(library)?,
            artists: artists.map(|artist| (artist_key(&artist.metadata.name), artist.id)).collect(),
        })
    }

    fn artist(&mut self, import: &Import, name: &str) -> mm_store::Result<ArtistId> {
        let key = artist_key(name);
        if let Some(id) = self.artists.get(&key) {
            return Ok(*id);
        }
        let artist = Artist {
            id: ArtistId::NEW,
            library_id: import.library.id,
            home: None,
            metadata: ArtistMetadata { name: name.to_owned(), ..ArtistMetadata::default() },
            locked: LockedFields::default(),
            added: import.now,
            files: Vec::new(),
        };
        let id = import.core.store.save_artists(&[artist])?[0];
        self.artists.insert(key, id);
        Ok(id)
    }
}

type Sign<'a> = dyn Fn(&AlbumGroup) -> Vec<AlbumId> + 'a;

/// Finds the stored album of each group. The surest signs count first, over all groups.
fn match_albums(import: &Import, groups: &[AlbumGroup], known: &Known) -> Vec<Option<AlbumId>> {
    let album_of = |item: &ItemRef| track_id(item).and_then(|track| known.album_of.get(&track).copied().flatten());
    let of_tracks = |group: &AlbumGroup, owners: &dyn Fn(&TrackGroup) -> Option<AlbumId>| {
        let mut counts: Vec<(AlbumId, usize)> = Vec::new();
        for album in group.tracks.iter().filter_map(owners) {
            match counts.iter_mut().find(|(known, _)| *known == album) {
                Some((_, count)) => *count += 1,
                None => counts.push((album, 1)),
            }
        }
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts.into_iter().map(|(album, _)| album).collect::<Vec<_>>()
    };
    // An album that is there wins over a gone one with the same folder.
    let (gone, present): (Vec<_>, Vec<_>) = known.albums.iter().partition(|album| album.is_gone);
    let places: HashMap<_, _> =
        gone.into_iter().chain(present).map(|album| ((album.root_id, album.folder.as_path()), album.id)).collect();
    let index = &import.index;
    // Some of their tracks lie where they were, so what moved is an album of its own.
    let staying: HashSet<AlbumId> = index.away().flat_map(|file| &file.owners).filter_map(album_of).collect();
    let signs: [&Sign; 3] = [
        &|group| of_tracks(group, &|track| index.owners(&track.audio).iter().find_map(album_of)),
        &|group| {
            let albums = of_tracks(group, &|track| index.former_owners(&track.audio).iter().find_map(album_of));
            albums.into_iter().filter(|album| !staying.contains(album)).collect()
        },
        // Other files in the same folder, e.g. in a better quality.
        &|group| places.get(&(import.root.id, group.folder.as_path())).copied().into_iter().collect(),
    ];
    let mut albums = vec![None; groups.len()];
    let mut taken = HashSet::new();
    for sign in signs {
        for (group, album) in groups.iter().zip(&mut albums).filter(|(_, album)| album.is_none()) {
            *album = sign(group).into_iter().find(|id| !taken.contains(id));
            taken.extend(*album);
        }
    }
    albums
}

fn audio_of(track: &Track) -> Option<&MediaFile> {
    track.files.iter().find(|file| file.role == FileRole::Audio)
}

/// Lyrics belong to the track that has their name, which can be another one after a rename. A scan only looks at albums
/// with new files.
pub(crate) fn place_lyrics(store: &Store, album: AlbumId) -> mm_store::Result<()> {
    let Some(mut album) = store.album(album)? else { return Ok(()) };
    let mut tracks = store.tracks(album.id)?;
    let before = (album.clone(), tracks.clone());
    let is_text = |file: &MediaFile| file.path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("txt"));
    let mut lyrics = Vec::new();
    for files in std::iter::once(&mut album.files).chain(tracks.iter_mut().map(|track| &mut track.files)) {
        lyrics.extend(files.extract_if(.., |file| file.role == FileRole::Lyrics || is_text(file)));
    }
    for mut file in lyrics {
        let name = file.path.with_extension("");
        let audio = |track: &Track| Some(audio_of(track)?.path.clone()).filter(|path| path.with_extension("") == name);
        let track = tracks.iter_mut().filter(|track| audio(track).is_some()).min_by_key(|track| audio(track));
        if is_text(&file) {
            file.role = if track.is_some() { FileRole::Lyrics } else { FileRole::Other };
        }
        track.map_or(&mut album.files, |track| &mut track.files).push(file);
    }
    files::sort(&mut album.files);
    for track in &mut tracks {
        files::sort(&mut track.files);
    }
    let after = (album, tracks);
    if after != before {
        store.save_albums(&[after])?;
    }
    Ok(())
}

fn is_new_or_changed(file: &ScannedFile) -> bool {
    !matches!(file.change, FileChange::Unchanged(_))
}

fn track_id(item: &ItemRef) -> Option<TrackId> {
    if let ItemRef::Track(id) = item { Some(*id) } else { None }
}
