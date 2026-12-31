//! Whatever happens to a music library, another scan must end where a first one would.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

#[path = "../../mm-probe/tests/common/audio.rs"]
mod audio;
mod common;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{Fixture, fixture, wait};
use mm_app::{Error, FileChangeKind, Files, ImageChoice, ScanFolder, WritePreview};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId, Timestamp};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;
use mm_domain::music::{Album, AlbumMetadata, Artist, TagProblem, Track};
use mm_domain::rename::{ConflictReason, RenameOperation, RenamePlan};
use mm_domain::rows::AttentionFlag;
use mm_scan::music::artist_key;

struct Music {
    fixture: Fixture,
    library: LibraryId,
    /// Each file gets its own time, as moved files are known by it.
    clock: Cell<u64>,
}

type Said<'a> = &'a [(&'a str, &'a str)];

impl Music {
    fn new(tracks: &[(&str, Said<'_>)]) -> Self {
        let fixture = fixture();
        let library = fixture.add_library("Music", LibraryKind::Music);
        let music = Self { fixture, library, clock: Cell::new(1_000_000_000) };
        for (path, tags) in tracks {
            music.track(path, tags);
        }
        // An empty library folder looks like a drive that is away.
        music.write("readme.md", b"x");
        music.scan();
        music
    }

    fn path(&self, path: &str) -> PathBuf {
        self.fixture.path("Music").join(path)
    }

    fn write(&self, path: &str, content: &[u8]) {
        self.fixture.write_bytes(&format!("Music/{path}"), content);
        self.clock.set(self.clock.get() + 1);
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(self.clock.get());
        fs::File::options().write(true).open(self.path(path)).unwrap().set_modified(time).unwrap();
    }

    fn track(&self, path: &str, tags: Said<'_>) {
        let content = if path.ends_with("flac") { audio::flac(tags, 9) } else { audio::mp3(tags, 5) };
        self.write(path, &content);
    }

    fn rename(&self, from: &str, to: &str) {
        fs::create_dir_all(self.path(to).parent().unwrap()).unwrap();
        fs::rename(self.path(from), self.path(to)).unwrap();
    }

    fn scan(&self) -> Vec<(String, ErrorCode)> {
        let (state, errors) = self.fixture.scan(self.library);
        assert_eq!(state, JobState::Done);
        errors
    }

    fn scan_folder(&self, folder: &str) -> Vec<(String, ErrorCode)> {
        let folder = ScanFolder { path: self.path(folder), is_loose: folder.is_empty() };
        self.fixture.finish(self.fixture.app.start_folder_scan(self.library, vec![folder]))
    }

    fn albums(&self) -> BTreeMap<PathBuf, (Album, Vec<Track>)> {
        let rows = wait(self.fixture.app.albums(Some(self.library))).unwrap().into_iter().filter(|row| !row.gone);
        let albums = rows.map(|row| wait(self.fixture.app.album(row.id)).unwrap().unwrap());
        let mut found = BTreeMap::new();
        for (album, tracks) in albums {
            let twin = found.insert(album.folder.clone(), (album, tracks));
            assert!(twin.is_none(), "two albums in one folder: {twin:?}");
        }
        found
    }

    fn album(&self, folder: &str) -> Album {
        self.albums().remove(Path::new(folder)).unwrap().0
    }

    fn save(&self, album: &Album) {
        let store = self.fixture.store();
        store.save_albums(&[(album.clone(), store.tracks(album.id).unwrap())]).unwrap();
    }

    fn artists(&self) -> BTreeMap<String, Artist> {
        let rows = wait(self.fixture.app.artists(Some(self.library))).unwrap();
        let artists = rows.iter().map(|row| self.fixture.store().artist(row.id).unwrap().unwrap());
        artists.map(|artist| (artist_key(&artist.metadata.name), artist)).collect()
    }

    /// The content of all audio files, in no order that depends on their names.
    fn audio(&self) -> Vec<Vec<u8>> {
        let is_audio =
            |file: &&String| file.rsplit_once('.').is_some_and(|(_, ending)| ["mp3", "flac"].contains(&ending));
        let mut found: Vec<_> = self
            .fixture
            .files("Music")
            .iter()
            .filter(is_audio)
            .map(|file| fs::read(self.path(file)).unwrap())
            .collect();
        found.sort();
        found
    }

    /// Each lyrics file with the tracks of its name, all by their content.
    fn lyrics(&self) -> BTreeMap<Vec<u8>, Vec<Vec<u8>>> {
        let files = self.fixture.files("Music");
        let read = |file: &str| fs::read(self.path(file)).unwrap();
        let tracks = |file: &str| {
            let names = ["mp3", "flac"].map(|ending| format!("{file}{ending}"));
            files.iter().filter(|file| names.contains(file)).map(|file| read(file)).collect()
        };
        files.iter().filter_map(|file| Some((read(file), tracks(file.strip_suffix("lrc")?)))).collect()
    }

    /// `before`: the [`Self::lyrics`] before files moved.
    fn assert_lyrics(&self, before: &BTreeMap<Vec<u8>, Vec<Vec<u8>>>, context: &str) {
        let now = self.lyrics();
        for (lyrics, tracks) in before {
            let now = now.get(lyrics).unwrap_or_else(|| panic!("lyrics are lost, {context}"));
            let is_same = tracks.is_empty() || now.is_empty() || now.iter().any(|track| tracks.contains(track));
            assert!(is_same, "{:?} is beside another track, {context}", String::from_utf8_lossy(lyrics));
        }
    }

    fn write_nfo(&self, items: Vec<ItemRef>) -> Vec<(String, ErrorCode)> {
        let audio = self.audio();
        let errors = self.fixture.finish(self.fixture.app.start_nfo_write(self.library, items, false, Files::Write));
        assert!(audio == self.audio(), "an audio file changed");
        errors
    }

    fn set_image(&self, item: ItemRef, kind: ArtworkKind, files: Files) -> mm_app::Result<()> {
        let image = ImageChoice::Url(format!("https://images.test/{kind:?}.jpg"));
        let audio = self.audio();
        let done = wait(self.fixture.app.set_artwork(item, kind, image, files));
        assert!(audio == self.audio(), "an audio file changed");
        done
    }

    fn plan(&self, items: Vec<ItemRef>) -> RenamePlan {
        wait(self.fixture.app.preview_rename(self.library, items)).unwrap()
    }

    fn run(&self, plan: RenamePlan) -> Vec<(String, ErrorCode)> {
        self.fixture.finish(self.fixture.app.start_rename(self.library, plan))
    }

    /// Takes the newest rename back.
    fn undo(&self) -> Vec<(String, ErrorCode)> {
        let run = wait(self.fixture.app.rename_runs()).unwrap()[0].id;
        self.fixture.finish(self.fixture.app.undo_rename(run))
    }

    fn all_items(&self) -> Vec<ItemRef> {
        let albums = self.albums().into_values().map(|(album, _)| ItemRef::Album(album.id));
        albums.chain(self.artists().into_values().map(|artist| ItemRef::Artist(artist.id))).collect()
    }

    /// What the app wrote itself is no news.
    #[track_caller]
    fn assert_quiet(&self, context: &str) {
        let before = (self.albums(), self.artists());
        self.scan();
        assert_eq!(before, (self.albums(), self.artists()), "{context}");
    }

    /// The same folder in the library of another app.
    fn fresh(&self) -> Self {
        let fixture = fixture();
        let library = common::library("Music", LibraryKind::Music, &[&self.path("")]);
        let library = wait(fixture.app.save_library(library)).unwrap();
        let fresh = Self { fixture, library, clock: self.clock.clone() };
        fresh.scan();
        fresh
    }

    #[track_caller]
    fn assert_like_fresh(&self, context: &str) {
        let fresh = self.fresh();
        let (found, wanted) = (self.albums(), fresh.albums());
        let folders = |albums: &BTreeMap<PathBuf, _>| albums.keys().cloned().collect::<Vec<_>>();
        assert_eq!(folders(&found), folders(&wanted), "{context}");
        for ((folder, (album, tracks)), (wanted, wanted_tracks)) in found.iter().zip(wanted.values()) {
            let context = format!("{}: {context}", folder.display());
            assert_eq!(shown(tracks), shown(wanted_tracks), "{context}");
            assert_eq!(files(&album.files), files(&wanted.files), "{context}");
            assert_eq!(album.tag_problems, wanted.tag_problems, "{context}");
            // Allowed: what an NFO said stays when it is gone, as for movies. Here each NFO has a review.
            if album.metadata.review.is_none() || wanted.metadata.review.is_some() {
                assert_eq!(sorted(&album.metadata), sorted(&wanted.metadata), "{context}");
            }
        }

        let (found, wanted) = (self.artists(), fresh.artists());
        // Allowed: an artist keeps the spelling of its first album.
        assert_eq!(found.keys().collect::<Vec<_>>(), wanted.keys().collect::<Vec<_>>(), "{context}");
        for (artist, wanted) in found.values().zip(wanted.values()) {
            // Allowed: one with several folders keeps the first it had.
            if artist.home.is_some() && wanted.home.is_some() && folder_of(artist) != folder_of(wanted) {
                continue;
            }
            assert_eq!(folder_of(artist), folder_of(wanted), "{context}");
            assert_eq!(files(&artist.files), files(&wanted.files), "{context}");
            if wanted.metadata.biography.is_some() {
                assert_eq!(artist.metadata.biography, wanted.metadata.biography, "{context}");
            }
        }
        let loose = |music: &Self| wait(music.fixture.app.unassigned_videos(music.library)).unwrap();
        assert_eq!(loose(self), loose(&fresh), "{context}");
        assert_eq!(self.known(), fresh.known(), "{context}");
    }

    /// All files, and whether each belongs to an album. Allowed: a file of an artist can also be of nobody, see above, and
    /// an album whose tracks were all deleted keeps its other files, as a movie does.
    fn known(&self) -> Vec<(PathBuf, bool)> {
        let store = self.fixture.store();
        let files = store.known_files(self.library).unwrap().into_iter().filter(|file| !file.missing);
        let albums = store.stored_albums(self.library).unwrap().into_iter();
        let gone: Vec<_> = albums.filter(|album| album.is_gone).map(|album| album.id).collect();
        let album_of = store.albums_of_tracks(self.library).unwrap();
        let is_there = |owner: &ItemRef| match owner {
            ItemRef::Album(album) => !gone.contains(album),
            ItemRef::Track(track) => album_of[track].is_none_or(|album| !gone.contains(&album)),
            _ => false,
        };
        let is_owned = |owners: &[ItemRef]| owners.iter().any(is_there);
        let mut files: Vec<_> = files.map(|file| (file.path, is_owned(&file.owners))).collect();
        files.sort();
        files
    }
}

fn folder_of(artist: &Artist) -> Option<&Path> {
    artist.home.as_ref().map(|(_, folder)| folder.as_path())
}

fn files(files: &[MediaFile]) -> Vec<String> {
    let there = files.iter().filter(|file| !file.missing);
    there.map(|file| format!("{} {:?} {:?}", file.path.display(), file.role, file.part)).collect()
}

fn shown(tracks: &[Track]) -> Vec<String> {
    let shown = |track: &Track| {
        let Track { disc, number, title, tags, audio, .. } = track;
        format!("{:?} {disc:?} {number:?} {title} {tags:?} {audio:?}", files(&track.files))
    };
    tracks.iter().map(shown).collect()
}

fn sorted(metadata: &AlbumMetadata) -> AlbumMetadata {
    let mut metadata = metadata.clone();
    metadata.ids.sort_by(|a, b| a.provider.cmp(&b.provider));
    metadata
}

const DAWN: Said<'_> = &[("ARTIST", "Foxes"), ("ALBUM", "Dawn"), ("TRACKNUMBER", "1")];
const DUSK: Said<'_> = &[("ARTIST", "Foxes"), ("ALBUM", "Dusk"), ("TRACKNUMBER", "1")];
const HOWL: Said<'_> = &[("ARTIST", "Wolves"), ("ALBUM", "Howl"), ("TRACKNUMBER", "2")];
const ID: &str = "11111111-2222-3333-4444-555555555555";
const OTHER_ID: &str = "21111111-2222-3333-4444-555555555555";

fn with<'a>(tags: Said<'a>, more: Said<'a>) -> Vec<(&'a str, &'a str)> {
    [tags, more].concat()
}

#[test]
fn a_disc_that_moved_takes_no_track_of_the_others_along() {
    let music = Music::new(&[("Foxes/Dawn/CD1/1.mp3", DAWN), ("Foxes/Dawn/CD2/1.mp3", DAWN)]);
    let mut dawn = music.album("Foxes/Dawn");
    dawn.metadata.review = Some("Mine".to_owned());
    music.save(&dawn);
    music.rename("Foxes/Dawn/CD2", "Live/Dawn Live");
    music.scan_folder("Live");
    let stays = music.album("Foxes/Dawn");
    assert_eq!((stays.id, stays.metadata.review.as_deref()), (dawn.id, Some("Mine")));
    music.assert_like_fresh("after the folder");
    music.scan();
    music.assert_like_fresh("after all");
}

#[test]
fn an_album_that_moves_to_another_folder_of_the_library_keeps_its_data() {
    for (from, to) in [("B", "A"), ("A", "B")] {
        let fixture = fixture();
        let write = |path: &str, tags: Said<'_>, frames| fixture.write_bytes(path, &audio::mp3(tags, frames));
        for (root, frames) in [("A", 20), ("B", 30)] {
            write(&format!("{root}/Howl {root}/1.mp3"), &with(HOWL, &[("GENRE", root)]), frames);
        }
        for number in 1..=3 {
            write(&format!("{from}/Dawn/CD{number}/1.mp3"), DAWN, number);
        }
        let roots = [fixture.path("A"), fixture.path("B")];
        let library = common::library("Music", LibraryKind::Music, &[&roots[0], &roots[1]]);
        let library = wait(fixture.app.save_library(library)).unwrap();
        let music = Music { fixture, library, clock: Cell::new(0) };
        music.scan();
        let mut dawn = music.album("Dawn");
        dawn.metadata.review = Some("Mine".to_owned());
        music.save(&dawn);

        // One disc goes, and the album stays with the others.
        let path = |root: &str, disc: &str| music.fixture.path(&format!("{root}/{disc}"));
        fs::rename(path(from, "Dawn/CD3"), path(to, "Bonus")).unwrap();
        music.scan();
        let (stays, tracks) = music.albums().remove(Path::new("Dawn")).unwrap();
        assert_eq!((stays.id, stays.metadata.review.as_deref(), tracks.len()), (dawn.id, Some("Mine"), 2), "{from}");

        // The rest goes too, and one track gets new tags on the way.
        fs::rename(path(from, "Dawn"), path(to, "Dawn")).unwrap();
        let retagged = audio::mp3(&with(DAWN, &[("GENRE", "Jazz")]), 9);
        music.fixture.write_bytes(&format!("{to}/Dawn/CD2/1.mp3"), &retagged);
        music.scan();
        music.scan();
        let (moved, tracks) = music.albums().remove(Path::new("Dawn")).unwrap();
        assert_eq!((moved.id, moved.metadata.review.as_deref(), tracks.len()), (dawn.id, Some("Mine"), 2), "{from}");
        assert_ne!(moved.root_id, dawn.root_id);
        assert_eq!(music.albums().len(), 4);
    }
}

#[test]
fn a_neighbour_changes_what_an_album_is() {
    let music = Music::new(&[("Rock/Foxes/Vol. 4/1.mp3", DUSK), ("Rock/1.mp3", DUSK), ("Rock/2.mp3", HOWL)]);
    assert_eq!(music.albums().len(), 1, "the volume is a disc");
    music.track("Rock/Foxes/Dawn/1.mp3", DAWN);
    music.scan_folder("Rock/Foxes/Dawn");
    music.assert_like_fresh("after the folder");

    let music = Music::new(&[("Rock/Foxes/Vol. 4/1.mp3", DUSK)]);
    music.track("Rock/Foxes/Dawn/1.mp3", DAWN);
    music.scan();
    music.assert_like_fresh("after all");

    let music = Music::new(&[("Rock/1.mp3", DUSK), ("Rock/2.mp3", HOWL), ("Rock/cover.jpg", DUSK)]);
    assert_eq!(music.albums().len(), 1);
    music.track("Rock/Bears/1.mp3", DAWN);
    music.scan_folder("Rock/Bears");
    music.assert_like_fresh("with loose tracks");
}

#[test]
fn a_scan_that_was_cut_off_before_the_artists_is_made_good() {
    let music = Music::new(&[("Foxes/Dawn/1.mp3", DAWN)]);
    music.write("Foxes/artist.nfo", b"<artist><title>Foxes</title><biography>Old.</biography></artist>");
    music.write("Foxes/folder.jpg", b"x");
    music.scan();
    let store = music.fixture.store();
    let foxes = music.artists().remove("foxes").unwrap();
    assert_eq!(foxes.metadata.biography.as_deref(), Some("Old."));
    // As the store was just before the artist was saved.
    let mut cut = foxes.clone();
    (cut.home, cut.files) = (None, Vec::new());
    cut.metadata.biography = None;
    store.save_artists(&[cut]).unwrap();
    store.save_files_of_nobody(&foxes.files).unwrap();
    music.scan();
    music.assert_like_fresh("after the next scan");
    assert_eq!(music.artists()["foxes"].metadata.biography, foxes.metadata.biography);
}

#[test]
fn new_tags_count_in_whatever_order_the_files_are() {
    let second = [("ARTIST", "Foxes"), ("ALBUM", "Dawn"), ("TRACKNUMBER", "2")];
    let music = Music::new(&[
        ("Dawn/a.mp3", &with(&second, &[("GENRE", "Metal")])[..]),
        ("Dawn/b.mp3", &with(DAWN, &[("GENRE", "Rock")])[..]),
    ]);
    // The first track decides, whatever its file is called.
    assert_eq!(music.album("Dawn").metadata.genres, ["Rock", "Metal"]);
    music.track("Dawn/a.mp3", &with(&second, &[("GENRE", "Jazz")]));
    music.track("Dawn/b.mp3", &with(DAWN, &[("GENRE", "Jazz")]));
    music.scan();
    assert_eq!(music.album("Dawn").metadata.genres, ["Jazz"]);
}

#[test]
fn ids_of_the_tags_are_followed_beside_those_of_the_nfo() {
    let music = Music::new(&[("Dawn/1.flac", DAWN)]);
    music.write("Dawn/album.nfo", b"<album><title>Dawn</title><audiodbalbumid>77</audiodbalbumid></album>");
    music.scan();
    for id in [ID, OTHER_ID] {
        music.track("Dawn/1.flac", &with(DAWN, &[("MUSICBRAINZ_ALBUMID", id)]));
        music.scan();
        let ids = sorted(&music.album("Dawn").metadata).ids;
        let ids: Vec<_> = ids.iter().map(|id| (&id.provider, id.value.as_str())).collect();
        assert_eq!(ids, [(&Provider::MusicBrainzAlbum, id), (&Provider::AudioDbAlbum, "77")]);
    }
}

#[test]
fn the_nfo_wins_over_new_tags_and_the_user_over_both() {
    let music = Music::new(&[("Dawn/1.mp3", &with(DAWN, &[("GENRE", "Rock"), ("DATE", "2001")])[..])]);
    music.write("Dawn/album.nfo", b"<album><title>Dawn</title><genre>Rock</genre></album>");
    music.scan();
    let mut album = music.album("Dawn");
    album.metadata.genres = vec!["Mine".to_owned()];
    music.save(&album);
    let new = [("ARTIST", "Foxes"), ("ALBUM", "Morning"), ("TRACKNUMBER", "1"), ("GENRE", "Jazz"), ("DATE", "2002")];
    music.track("Dawn/1.mp3", &new);
    music.scan();
    let metadata = music.album("Dawn").metadata;
    assert_eq!((metadata.title.as_str(), metadata.year), ("Dawn", Some(2002)));
    assert_eq!(metadata.genres, ["Mine"]);

    // What the user locked empty stays empty, also when the NFO changes.
    let mut album = music.album("Dawn");
    album.metadata.genres.clear();
    album.locked.fields.insert(LockableField::Genres);
    music.save(&album);
    music.write("Dawn/album.nfo", b"<album><title>Daybreak</title></album>");
    music.scan();
    let metadata = music.album("Dawn").metadata;
    assert_eq!((metadata.title.as_str(), metadata.genres.len()), ("Daybreak", 0));
}

#[test]
fn edits_and_locks_stay_and_an_artist_keeps_its_name() {
    let music = Music::new(&[("Foxes/Dawn/1.mp3", DAWN), ("Foxes/Dusk/1.mp3", DUSK)]);
    let app = &music.fixture.app;
    let before = music.album("Foxes/Dawn");
    let mut after = before.clone();
    (after.metadata.title, after.metadata.year) = ("Daybreak".to_owned(), Some(1999));
    after.locked.fields.insert(LockableField::Title);
    // A scan saw something else meanwhile.
    let mut other = before.clone();
    other.metadata.review = Some("Old.".to_owned());
    music.save(&other);
    let saved = wait(app.save_album(before, after, Files::Write)).unwrap();
    assert_eq!(saved.item.metadata.review.as_deref(), Some("Old."));

    let before = music.artists().remove("foxes").unwrap();
    let mut after = before.clone();
    after.metadata.name = "Wolves".to_owned();
    let refused = wait(app.save_artist(before.clone(), after.clone(), Files::Write));
    assert!(matches!(refused, Err(Error::OtherArtist)));
    (after.metadata.name, after.metadata.formed) = ("The FOXES".to_owned(), Some("1994".to_owned()));
    wait(app.save_artist(before.clone(), after, Files::Write)).unwrap();

    music.track("Foxes/Dawn/1.mp3", &with(DAWN, &[("GENRE", "Jazz")]));
    music.scan();
    let album = music.album("Foxes/Dawn");
    assert_eq!((album.metadata.title.as_str(), album.metadata.year), ("Daybreak", Some(1999)));
    assert_eq!((album.artist_id, music.artists().len()), (before.id, 1));
    let artist = &music.artists()["foxes"].metadata;
    assert_eq!((artist.name.as_str(), artist.formed.as_deref()), ("The FOXES", Some("1994")));
}

#[test]
fn an_nfo_of_jellyfin_keeps_what_only_jellyfin_knows() {
    let music = Music::new(&[("Foxes/Dawn/1.mp3", DAWN), ("Foxes/Dusk/1.mp3", DUSK)]);
    let kept = "<lockdata>false</lockdata>
  <dateadded>2026-01-02 10:00:00</dateadded>
  <art>
    <poster>/music/folder.jpg</poster>
  </art>
  <artist>The Foxes</artist>
  <albumartist>The Foxes</albumartist>
  <track>
    <position>1</position>
    <title>One</title>
    <duration>04:12</duration>
  </track>";
    music.write("Foxes/Dawn/Album.nfo", format!("<album><title>Dawn (CD 1)</title>{kept}</album>").as_bytes());
    let own = ["<album><title>Long Night</title><year>2003</year></album>", "<lockdata>true</lockdata>"];
    music.write("Foxes/artist.nfo", format!("<artist><title>Foxes</title>{}</artist>", own.concat()).as_bytes());
    music.scan();
    let mut after = music.album("Foxes/Dawn");
    after.metadata.review = Some("Loud & fast.".to_owned());
    let saved = wait(music.fixture.app.save_album(music.album("Foxes/Dawn"), after, Files::Write)).unwrap();
    assert_eq!(saved.problems, []);
    let written = fs::read_to_string(music.path("Foxes/Dawn/Album.nfo")).unwrap();
    for line in kept.lines().chain(["<title>Dawn</title>", "<review>Loud &amp; fast.</review>"]) {
        assert!(written.contains(line.trim()), "{line} is missing in {written}");
    }
    assert_eq!(fs::read_dir(music.path("Foxes/Dawn")).unwrap().count(), 2, "one NFO file, whatever its case");
    music.assert_quiet("after an edit");

    assert_eq!(music.write_nfo(music.all_items()), []);
    let artist = fs::read_to_string(music.path("Foxes/artist.nfo")).unwrap();
    let artist = artist.split_whitespace().collect::<String>();
    assert!(own.iter().all(|own| artist.contains(&own.replace(' ', ""))), "{artist}");
    let times = || {
        ["Foxes/artist.nfo", "Foxes/Dawn/Album.nfo", "Foxes/Dusk/album.nfo"]
            .map(|path| fs::metadata(music.path(path)).unwrap().modified().unwrap())
    };
    let before = times();
    music.assert_quiet("after a job");
    assert_eq!(music.write_nfo(music.all_items()), []);
    assert_eq!(times(), before, "nothing new, nothing written");
    music.assert_like_fresh("with files of the app");
}

#[test]
fn no_nfo_goes_into_a_folder_of_several() {
    let music = Music::new(&[
        ("Rock/Dawn/1.mp3", DAWN),
        ("Rock/Howl/1.mp3", HOWL),
        ("Mix/1.mp3", DUSK),
        ("Mix/Live/1.mp3", &[("ARTIST", "Bears"), ("ALBUM", "Live"), ("TRACKNUMBER", "1")]),
        ("Bears/Honey/1.mp3", &[("ARTIST", "Bears"), ("ALBUM", "Honey"), ("TRACKNUMBER", "1")]),
        ("Bears/Split/1.mp3", HOWL),
        ("1.mp3", &[("ARTIST", "Owls"), ("ALBUM", "Night"), ("TRACKNUMBER", "1")]),
    ]);
    let is_flagged = || {
        let app = &music.fixture.app;
        let albums = wait(app.albums(Some(music.library))).unwrap().into_iter();
        let artists = wait(app.artists(Some(music.library))).unwrap().into_iter();
        let albums = albums.map(|row| (ItemRef::Album(row.id), row.attention));
        let flagged = albums.chain(artists.map(|row| (ItemRef::Artist(row.id), row.attention)));
        let flagged = flagged.filter(|(_, attention)| attention.contains(&AttentionFlag::MissingNfo));
        flagged.map(|(item, _)| item).collect::<Vec<_>>()
    };
    let flagged = is_flagged();
    let mut refused = music.write_nfo(music.all_items());
    refused.sort_by(|(one, _), (other, _)| one.cmp(other));
    let refused: Vec<_> = refused.iter().map(|(label, code)| (label.as_str(), *code)).collect();
    let no_folder = |label| (label, ErrorCode::NoOwnFolder);
    // Two albums are not alone in their folder, and no artist has one.
    assert_eq!(refused, ["Bears", "Dusk", "Foxes", "Night", "Owls", "Wolves"].map(no_folder));
    for folder in ["", "Rock", "Mix", "Bears"] {
        let files = fs::read_dir(music.path(folder)).unwrap().map(|entry| entry.unwrap().path());
        assert_eq!(files.filter(|file| file.extension().is_some_and(|end| end == "nfo")).count(), 0, "{folder}");
    }
    assert_eq!((flagged.len(), is_flagged().len()), (5, 0), "only what can be written is missing");
    for item in music.all_items().into_iter().filter(|item| !flagged.contains(item)) {
        let refused = music.set_image(item, ArtworkKind::Poster, Files::Write);
        assert!(matches!(refused, Err(Error::File(ErrorCode::NoOwnFolder))), "{item:?}");
    }
    music.assert_quiet("after the job");
}

#[test]
fn a_new_cover_takes_the_place_of_the_old_ones() {
    let music = Music::new(&[("Foxes/Dawn/1.mp3", DAWN), ("Foxes/Dawn/CD2/1.mp3", DUSK), ("Foxes/Dusk/1.mp3", DUSK)]);
    for path in ["Dawn/Cover.jpg", "Dawn/albumart.png", "Dawn/scan.jpg", "Dawn/CD2/cover.jpg", "Dusk/Folder.JPG"] {
        music.write(&format!("Foxes/{path}"), b"x");
    }
    music.scan();
    let audio = music.audio();
    let album = |folder| ItemRef::Album(music.album(folder).id);
    let (dawn, dusk) = (album("Foxes/Dawn"), album("Foxes/Dusk"));
    let preview = WritePreview::default();
    music.set_image(dawn, ArtworkKind::Poster, Files::Preview(preview.clone())).unwrap();
    let mut changes: Vec<_> = preview.changes().into_iter().map(|change| (change.path, change.kind)).collect();
    changes.sort_by(|(one, _), (other, _)| one.cmp(other));
    let changes: Vec<_> = changes.iter().map(|(path, kind)| (path.to_str().unwrap(), kind)).collect();
    let trashed = &FileChangeKind::Trashed;
    assert_eq!(
        changes,
        [
            ("Foxes/Dawn/Cover.jpg", trashed),
            ("Foxes/Dawn/albumart.png", trashed),
            ("Foxes/Dawn/folder.jpg", &FileChangeKind::New)
        ]
    );
    for (item, kind) in [
        (dawn, ArtworkKind::Poster),
        (dawn, ArtworkKind::Fanart),
        (dawn, ArtworkKind::Clearlogo),
        (dawn, ArtworkKind::Disc),
        (dusk, ArtworkKind::Poster),
        (ItemRef::Artist(music.artists()["foxes"].id), ArtworkKind::Poster),
    ] {
        music.set_image(item, kind, Files::Write).unwrap();
    }
    assert_eq!(
        music.fixture.files("Music/Foxes/Dawn"),
        ["1.mp3", "CD2/1.mp3", "CD2/cover.jpg", "backdrop.jpg", "cdart.jpg", "folder.jpg", "logo.jpg", "scan.jpg"]
    );
    assert_eq!(music.fixture.files("Music/Foxes/Dusk").len(), 2, "one cover, whatever its case");
    assert_eq!(music.fixture.world.trash(), ["Cover.jpg", "albumart.png"]);
    assert!(music.path("Foxes/folder.jpg").is_file());
    music.assert_quiet("after new images");
    music.assert_like_fresh("with images of the app");

    wait(music.fixture.app.remove_artwork(dawn, ArtworkKind::Poster, Files::Write)).unwrap();
    assert!(!music.path("Foxes/Dawn/folder.jpg").exists());
    music.assert_quiet("without the cover");
    let no_use = music.set_image(dawn, ArtworkKind::Banner, Files::Write);
    assert!(matches!(no_use, Err(Error::UnusedArtwork)));
    assert!(audio == music.audio(), "an audio file changed");
}

#[test]
fn an_unreadable_file_beside_loose_tracks_does_not_end_their_album() {
    let music = Music::new(&[("Mix/1.mp3", DUSK), ("Mix/Howl/1.mp3", HOWL)]);
    let mut dusk = music.album("Mix");
    dusk.metadata.review = Some("Mine".to_owned());
    music.save(&dusk);
    music.write("Mix/3.mp3", b"no audio");
    assert_eq!(music.scan(), [("Mix/3.mp3".to_owned(), ErrorCode::InvalidData)]);
    let album = music.album("Mix");
    assert_eq!((album.id, album.metadata.review.as_deref()), (dusk.id, Some("Mine")));
    assert!(album.tag_problems.contains(&TagProblem::Unreadable));

    music.write("Dawn/1.wma", b"x");
    assert_eq!(music.scan(), []);
    assert!(music.album("Dawn").tag_problems.contains(&TagProblem::Unreadable));
}

#[test]
fn a_damaged_file_is_read_again_when_the_user_asks() {
    let music = Music::new(&[("Dawn/1.mp3", DAWN)]);
    let whole = audio::mp3(DUSK, 5);
    music.write("Dawn/2.mp3", &vec![0; whole.len()]);
    assert_eq!(music.scan().len(), 1);
    // The share gives the real content now, with the same size and time.
    let file = music.path("Dawn/2.mp3");
    let time = fs::metadata(&file).unwrap().modified().unwrap();
    fs::write(&file, whole).unwrap();
    fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
    let readable = || music.albums()[Path::new("Dawn")].1.iter().filter(|track| track.audio.is_some()).count();
    assert_eq!((music.scan(), readable()), (Vec::new(), 1));
    assert_eq!((music.scan_folder("Dawn"), readable()), (Vec::new(), 2));
    music.assert_like_fresh("read again");
}

#[test]
fn a_folder_that_becomes_a_category_is_told_once() {
    let music = Music::new(&[("Foxes/Dawn/1.mp3", DAWN)]);
    let hint = [("Pack/artist.nfo".to_owned(), ErrorCode::NotAnArtist)];
    music.track("Pack/One/1.mp3", DAWN);
    music.track("Pack/Two/1.mp3", DUSK);
    music.write("Pack/artist.nfo", b"<artist><title>Foxes</title></artist>");
    fs::remove_dir_all(music.path("Foxes")).unwrap();
    assert_eq!(music.scan(), [], "both albums are by the same artist");
    music.track("Pack/Three/1.mp3", HOWL);
    assert_eq!(music.scan(), hint);
    let job = music.fixture.app.jobs().into_iter().max_by_key(|job| job.progress.id).unwrap();
    assert_eq!(job.progress.error_count, 0, "only a hint");
    music.write("Pack/artist.nfo", b"<artist><title>Pack</title></artist>");
    assert_eq!(music.scan(), []);
}

#[test]
fn dots_at_the_start_of_an_album_hide_nothing() {
    let music = Music::new(&[("...And Foxes/...Dawn/...1.mp3", DAWN), (".hidden/1.mp3", HOWL)]);
    assert_eq!(music.albums().len(), 1);
}

#[test]
fn files_beside_albums_are_kept_while_their_artist_comes_and_goes() {
    let music = Music::new(&[]);
    let nfo = b"<artist><title>Foxes</title><biography>Old.</biography></artist>";
    music.write("Foxes/artist.nfo", nfo);
    music.write("Foxes/folder.jpg", b"x");
    music.scan();
    music.track("Foxes/Dawn/1.mp3", DAWN);
    music.scan();
    assert_eq!(music.artists()["foxes"].metadata.biography.as_deref(), Some("Old."));
    music.assert_like_fresh("with the first album");
    music.track("Foxes/Dawn/1.mp3", HOWL);
    music.track("Foxes/Dusk/1.mp3", &with(HOWL, &[("ARTIST", "Bears")]));
    music.scan();
    music.assert_like_fresh("with albums of others");

    // The volume is a disc beside the loose tracks, and its lyrics have none.
    let music = Music::new(&[("Mix/1.mp3", DUSK), ("Mix/Vol. 4/1.mp3", HOWL), ("Mix/Dawn/1.mp3", DAWN)]);
    music.write("Mix/Vol. 4/9.lrc", b"x");
    music.scan();
    let files = music.known();
    assert!(files.contains(&(PathBuf::from("Mix/Vol. 4/9.lrc"), false)), "{files:?}");
}

fn said<'a>(artist: &'a str, album: &'a str, title: &'a str, number: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("ARTIST", artist),
        ("ALBUMARTIST", artist),
        ("ALBUM", album),
        ("TITLE", title),
        ("TRACKNUMBER", number),
        ("DATE", "2001"),
    ]
}

#[test]
fn a_rename_moves_everything_and_nothing_is_new_afterwards() {
    let dawn = |title, number| said("The Foxes", "Dawn", title, number);
    let (one, two) = (dawn("Sun: Rise?", "1"), dawn("Moon", "1"));
    let (one, two) = (with(&one, &[("DISCNUMBER", "1")]), with(&two, &[("DISCNUMBER", "2")]));
    let (dusk, howl) = (said("The Foxes", "Dusk", "Night", "3"), said("Wolves", "Howl", "Moon", "1"));
    let music = Music::new(&[
        ("[Rock]/foxes/[2001] dawn/CD 1/a.flac", &one),
        ("[Rock]/foxes/[2001] dawn/CD 2/a.flac", &two),
        ("[Rock]/foxes/Live/dusk/x.mp3", &dusk),
        ("[Rock]/howl/h.mp3", &howl),
        ("[Rock]/bark/01.mp3", &said("Dogs", "Bark", "Woof", "1")),
    ]);
    for (path, content) in [
        ("[Rock]/foxes/artist.nfo", "<artist><title>The Foxes</title><biography>B</biography></artist>"),
        ("[Rock]/foxes/folder.jpg", "x"),
        ("[Rock]/foxes/[2001] dawn/cover.jpg", "x"),
        ("[Rock]/foxes/[2001] dawn/rip.log", "x"),
        ("[Rock]/foxes/[2001] dawn/CD 1/a.lrc", "x"),
        ("[Rock]/foxes/[2001] dawn/Scans/1.tiff", "x"),
        // It names its files, so they keep their names.
        ("[Rock]/howl/howl.cue", "FILE \"h.mp3\" MP3"),
    ] {
        music.write(path, content.as_bytes());
    }
    music.scan();
    let mut edited = music.album("[Rock]/foxes/[2001] dawn");
    let before = edited.clone();
    edited.metadata.review = Some("Mine".to_owned());
    edited.locked.fields.insert(LockableField::Plot);
    wait(music.fixture.app.save_album(before, edited, Files::AppOnly)).unwrap();
    let ids = |music: &Music| {
        let albums = music.albums().into_values().map(|(album, tracks)| {
            let tracks: Vec<_> = tracks.iter().map(|track| (track.id, track.title.clone())).collect();
            (album.id, album.artist_id, album.metadata, album.locked, tracks)
        });
        let mut albums: Vec<_> = albums.collect();
        albums.sort_by_key(|album| album.0);
        albums
    };
    let (audio, old_files, old_ids) = (music.audio(), music.fixture.files("Music"), ids(&music));
    let (old_albums, old_artists) = (music.albums(), music.artists());

    let plan = music.plan(music.all_items());
    assert!(plan.items.iter().all(|item| item.conflicts.is_empty()), "{plan:#?}");
    assert_eq!(music.run(plan), []);
    assert_eq!(
        music.fixture.files("Music"),
        [
            "[Rock]/Dogs/Bark (2001)/01 - Woof.mp3",
            "[Rock]/The Foxes/Dawn (2001)/CD 1/01 - Sun - Rise.flac",
            "[Rock]/The Foxes/Dawn (2001)/CD 1/01 - Sun - Rise.lrc",
            "[Rock]/The Foxes/Dawn (2001)/CD 2/01 - Moon.flac",
            "[Rock]/The Foxes/Dawn (2001)/Scans/1.tiff",
            "[Rock]/The Foxes/Dawn (2001)/cover.jpg",
            "[Rock]/The Foxes/Dawn (2001)/rip.log",
            "[Rock]/The Foxes/Live/Dusk (2001)/03 - Night.mp3",
            "[Rock]/The Foxes/artist.nfo",
            "[Rock]/The Foxes/folder.jpg",
            "[Rock]/Wolves/Howl (2001)/h.mp3",
            "[Rock]/Wolves/Howl (2001)/howl.cue",
            "readme.md",
        ]
    );
    assert!(audio == music.audio(), "an audio file changed");
    assert!(!music.path("[Rock]/howl").exists(), "an empty folder is left");
    assert_eq!(ids(&music), old_ids, "ids, edits and locks stay");
    assert_eq!(folder_of(&music.artists()["wolves"]), Some(Path::new("[Rock]/Wolves")), "without a scan");
    music.assert_quiet("after the rename");
    assert_eq!(music.plan(music.all_items()).items, [], "all names are right now");

    assert_eq!(music.undo(), []);
    assert_eq!((music.albums(), music.artists()), (old_albums, old_artists));
    music.assert_quiet("after the undo");

    // What is new since then comes along.
    assert_eq!(music.run(music.plan(music.all_items())), []);
    music.fixture.write("Music/[Rock]/The Foxes/Dawn (2001)/CD 2/01 - Moon.lrc", "x");
    music.scan();
    assert_eq!(music.undo(), []);
    let mut files = music.fixture.files("Music");
    files.retain(|file| file != "[Rock]/foxes/[2001] dawn/CD 2/a.lrc");
    assert_eq!((files.len() + 1, files), (music.fixture.files("Music").len(), old_files));
    music.assert_quiet("after the second undo");
}

#[test]
fn the_list_forgets_a_wrong_name_after_the_rename() {
    let tags = |album| said("The Foxes", album, "Dawn", "1");
    let (den, sea) = (tags("Den"), tags("Sea"));
    let music = Music::new(&[("Foxes/[1999] Den/1.flac", &den), ("Foxes/[2001] Sea/1.flac", &sea)]);
    // Asks for nothing but music, as the app does with a music library.
    let becomes = |albums: &[&str], artists: &[&str]| {
        let wrong = || {
            let app = &music.fixture.app;
            let rows = wait(app.albums(Some(music.library))).unwrap().into_iter().filter(|row| row.name_differs);
            let mut names: Vec<_> = rows.map(|row| row.title).collect();
            names.sort();
            let rows = wait(app.artists(Some(music.library))).unwrap().into_iter().filter(|row| row.name_differs);
            (names, rows.map(|row| row.name).collect::<Vec<_>>())
        };
        for _ in 0..500 {
            if wrong()
                == (albums.iter().map(ToString::to_string).collect(), artists.iter().map(ToString::to_string).collect())
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{:?} instead of {albums:?}, {artists:?}", wrong());
    };
    becomes(&["Den", "Sea"], &["The Foxes"]);
    let album = music.album("Foxes/[1999] Den");
    assert_eq!(music.run(music.plan(vec![ItemRef::Album(album.id)])), []);
    becomes(&["Sea"], &["The Foxes"]);
    let artist = ItemRef::Artist(album.artist_id);
    assert_eq!(music.run(music.plan(vec![artist])), []);
    becomes(&[], &[]);
}

#[test]
fn no_disc_loses_its_folder_or_number() {
    let one = |album| said("Foxes", album, "Song", "1");
    let music = Music::new(&[
        ("Foxes/[2001] Dawn/CD1/a.mp3", &one("Dawn")),
        ("Foxes/[2001] Dawn/CD2/a.mp3", &one("Dawn - Bonus CD")),
        ("Foxes/[2001] Two/CD1/a.mp3", &one("Dusk")),
        ("Foxes/[2001] Two/CD2/a.mp3", &one("Night")),
        ("Foxes/Howl/Howl CD1/a.mp3", &one("Howl")),
        ("Foxes/Howl/Howl CD2 [Bonus]/a.mp3", &one("Howl")),
    ]);
    let albums = music.albums().into_values().map(|(album, _)| ItemRef::Album(album.id)).collect();
    let plan = music.plan(albums);
    let mut conflicts: Vec<_> = plan.items.iter().flat_map(|item| &item.conflicts).collect();
    conflicts.sort_by_key(|conflict| conflict.path.clone());
    let reasons: Vec<_> = conflicts.iter().map(|conflict| conflict.reason).collect();
    let (lost, several) = (ConflictReason::LosesDisc, ConflictReason::NotOneAlbum);
    assert_eq!(reasons.iter().filter(|reason| **reason == lost).count(), 2, "{conflicts:?}");
    assert!(reasons.contains(&several));
    let _refused = music.run(plan);
    assert_eq!(
        music.fixture.files("Music"),
        [
            "Foxes/Dawn (2001)/CD1/01 - Song.mp3",
            "Foxes/Dawn (2001)/CD2/01 - Song.mp3",
            "Foxes/Howl/Howl CD1/a.mp3",
            "Foxes/Howl/Howl CD2 [Bonus]/a.mp3",
            "Foxes/[2001] Two/CD1/a.mp3",
            "Foxes/[2001] Two/CD2/a.mp3",
            "readme.md",
        ]
    );
}

#[test]
fn only_what_is_clear_gets_another_folder() {
    let one = |artist, album| said(artist, album, "A", "1");
    let music = Music::new(&[
        ("Mix/loose.mp3", &one("Bears", "Honey")),
        ("Mix/dawn/a.mp3", &one("Foxes", "Dawn")),
        ("Mix/two/a.mp3", &one("Foxes", "Two")),
        ("Mix/two/b.mp3", &one("Foxes", "Three")),
        ("Foxes, The/dusk/a.mp3", &one("The Foxes", "Dusk")),
        ("Wolves/guest/a.mp3", &one("Foxes & Wolves", "Guest")),
        ("Wolves/howl/a.mp3", &one("Wolves", "Howl")),
        ("Hits/one/a.mp3", &said("A", "Hits", "A", "1")[..4]),
        ("Hits/one/b.mp3", &said("B", "Hits", "B", "2")),
    ]);
    // Without an album artist, it is one of several artists.
    music.track("Hits/one/a.mp3", &[("ARTIST", "A"), ("ALBUM", "Hits"), ("TITLE", "A"), ("TRACKNUMBER", "1")]);
    music.track("Hits/one/b.mp3", &[("ARTIST", "B"), ("ALBUM", "Hits"), ("TITLE", "B"), ("TRACKNUMBER", "2")]);
    music.scan();
    let plan = music.plan(music.all_items());
    let conflicts: Vec<_> =
        plan.items.iter().flat_map(|item| &item.conflicts).map(|conflict| conflict.reason).collect();
    assert_eq!(conflicts, [ConflictReason::NotOneAlbum; 2], "{plan:#?}");
    let _refused = music.run(plan);
    assert_eq!(
        music.fixture.files("Music"),
        [
            "Foxes, The/Dusk (2001)/01 - A.mp3",
            "Hits/Hits/01 - A.mp3",
            "Hits/Hits/02 - B.mp3",
            "Mix/The Foxes/Dawn (2001)/01 - A.mp3",
            "Mix/loose.mp3",
            "Mix/two/a.mp3",
            "Mix/two/b.mp3",
            "Wolves/Guest (2001)/01 - A.mp3",
            "Wolves/Howl (2001)/01 - A.mp3",
            "readme.md",
        ]
    );
    music.assert_quiet("after the rename");
}

/// What the disk holds under other rules than the library: only the case differs, or somebody else was faster.
#[test]
fn nothing_is_overwritten_and_the_case_alone_can_change() {
    let music = Music::new(&[
        ("FOXES/dawn (2001)/01 - a.MP3", &said("Foxes", "Dawn", "A", "1")),
        ("Wolves/howl/a.mp3", &said("Wolves", "Howl", "A", "1")),
    ]);
    let (audio, plan) = (music.audio(), music.plan(music.all_items()));
    // The library does not know of it.
    music.write("Wolves/Howl (2001)/mine.xyz", b"mine");
    let errors = music.run(plan);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        music.fixture.files("Music"),
        ["Foxes/Dawn (2001)/01 - A.MP3", "Wolves/Howl (2001)/mine.xyz", "Wolves/howl/a.mp3", "readme.md"]
    );
    assert!(audio == music.audio(), "an audio file changed");
    music.assert_quiet("after the rename");
    assert_eq!(music.undo(), []);
    assert!(music.fixture.files("Music").contains(&"FOXES/dawn (2001)/01 - a.MP3".to_owned()));
    music.assert_quiet("after the undo");
}

#[test]
fn a_rename_that_was_cut_off_is_undone_from_the_history() {
    let music = Music::new(&[
        ("foxes/dawn/a.mp3", &said("Foxes", "Dawn", "A", "1")),
        ("foxes/dawn/b.mp3", &said("Foxes", "Dawn", "B", "2")),
    ]);
    let before = (music.fixture.files("Music"), music.albums());
    let plan = music.plan(music.all_items());
    let store = music.fixture.store();
    let run = store.begin_rename(&plan, Timestamp(1)).unwrap();
    // The app dies after it moved the folders and one track, before it noted the last of them.
    let steps = store.rename_operations(run).unwrap().into_iter().filter_map(|step| match step.operation {
        RenameOperation::Move { from, to } => Some((step.id, from, to)),
        _ => None,
    });
    let steps: Vec<_> = steps.collect();
    assert_eq!(steps.len(), 4, "{steps:?}");
    for (index, (id, from, to)) in steps[..3].iter().enumerate() {
        fs::rename(music.path(from.to_str().unwrap()), music.path(to.to_str().unwrap())).unwrap();
        if index < 2 {
            store.note_rename_operation(*id, true).unwrap();
        }
    }
    drop(store);
    let Music { fixture, library, clock } = music;
    let music = Music { fixture: fixture.reopen(), library, clock };
    assert_eq!(wait(music.fixture.app.interrupted_renames()).unwrap().len(), 1);
    assert_eq!(music.undo(), []);
    assert_eq!((music.fixture.files("Music"), music.albums()), before);
    music.assert_quiet("after the undo");
}

/// The undo as well: an album that was deleted meanwhile leaves nothing at the path the other one gets.
#[test]
fn a_deleted_album_never_takes_part_again_in_its_old_place() {
    let dawn = said("Bears", "Dawn", "A", "1");
    let music = Music::new(&[("Bears/Dawn (2001)/old.flac", &dawn), ("Bears/Dawn (2001)/01 - A.mp3", &dawn)]);
    fs::remove_dir_all(music.path("Bears/Dawn (2001)")).unwrap();
    music.track("Bears/dawn flac/a.mp3", &dawn);
    music.scan();
    assert_eq!(music.run(music.plan(music.all_items())), []);
    assert_eq!(music.albums().keys().collect::<Vec<_>>(), [Path::new("Bears/Dawn (2001)")]);
    music.assert_quiet("after the rename");
    assert_eq!(music.plan(music.all_items()).items, [], "nothing is unclear");

    music.track("Bears/dawn flac/a.mp3", &with(&dawn, &[("GENRE", "Rock")]));
    music.scan();
    fs::remove_dir_all(music.path("Bears/dawn flac")).unwrap();
    music.scan();
    assert_eq!(music.undo(), []);
    assert_eq!(music.albums().keys().collect::<Vec<_>>(), [Path::new("Bears/dawn flac")]);
    music.assert_quiet("after the undo");
}

#[test]
fn discs_in_the_names_of_the_tracks_stay_apart() {
    for (names, expected) in [
        (["1-01 Sun", "1-02 Moon", "2-01 Star", "2-02 Sky"], ["1-01 - A", "1-02 - B", "2-01 - C", "2-02 - D"]),
        (["101 Sun", "102 Moon", "201 Star", "202 Sky"], ["1-01 - A", "1-02 - B", "2-01 - C", "2-02 - D"]),
        // The last one does not say its disc.
        (["1-01 Sun", "1-02 Moon", "2-01 Star", "Sky"], ["1-01 Sun", "1-02 Moon", "2-01 Star", "Sky"]),
    ] {
        let music = Music::new(&[]);
        for ((name, title), number) in names.iter().zip(["A", "B", "C", "D"]).zip(["1", "2", "1", "2"]) {
            music.track(&format!("dawn/{name}.mp3"), &said("Foxes", "Dawn", title, number));
        }
        music.scan();
        let before = shown(&music.albums()[Path::new("dawn")].1).len();
        assert_eq!(music.run(music.plan(music.all_items())), []);
        let (folder, (_, tracks)) = music.albums().pop_first().unwrap();
        assert!(folder.ends_with("Dawn (2001)"), "{folder:?}");
        let mut found: Vec<_> =
            tracks.iter().map(|track| track.files[0].path.file_stem().unwrap().to_owned()).collect();
        found.sort();
        assert_eq!((found.len(), found), (before, expected.map(Into::into).to_vec()));
        music.assert_quiet("after the rename");
        music.assert_like_fresh("after the rename");
        assert_eq!(music.undo(), []);
    }

    // The template drops the disc, which is nowhere else.
    let music = Music::new(&[]);
    let mut settings = wait(music.fixture.app.settings()).unwrap();
    "${trackNr2} - ${title}".clone_into(&mut settings.default_profile.templates.track_file);
    wait(music.fixture.app.save_settings(settings)).unwrap();
    for (name, title) in [("1-01 Sun", "Sun"), ("2-01 Star", "Star")] {
        music.track(&format!("Foxes/Dawn (2001)/{name}.mp3"), &said("Foxes", "Dawn", title, "1"));
    }
    music.scan();
    assert_eq!(music.plan(music.all_items()).items, []);
}

#[test]
fn an_undo_keeps_new_lyrics_with_their_track() {
    // The new name of one track is the old one of the other; in the second case also the other way round.
    for (second, own) in [("x", ""), ("02 - A", ", in a circle")] {
        let (a, b) = (said("Foxes", "Dawn", "A", "2"), said("Foxes", "Dawn", "B", "1"));
        let second = format!("Foxes/Dawn (2001)/{second}");
        let music = Music::new(&[("Foxes/Dawn (2001)/01 - B.mp3", &a), (&format!("{second}.mp3"), &b)]);
        music.write("Foxes/Dawn (2001)/01 - B.lrc", b"of a");
        music.write(&format!("{second}.lrc"), b"of b");
        music.scan();
        let before = music.fixture.files("Music");
        for is_edited in [false, true] {
            assert_eq!(music.run(music.plan(music.all_items())), []);
            assert_eq!(music.fixture.read("Music/Foxes/Dawn (2001)/02 - A.lrc"), "of a");
            if is_edited {
                music.fixture.write("Music/Foxes/Dawn (2001)/02 - A.lrc", "new words of a");
                music.scan();
            }
            assert_eq!(music.undo(), [], "{is_edited}{own}");
            assert_eq!(music.fixture.files("Music"), before);
            let of_a = if is_edited { "new words of a" } else { "of a" };
            assert_eq!(music.fixture.read("Music/Foxes/Dawn (2001)/01 - B.lrc"), of_a, "{is_edited}{own}");
            assert_eq!(music.fixture.read(&format!("Music/{second}.lrc")), "of b", "{is_edited}{own}");
            music.assert_quiet("after the undo");
        }
    }
}

#[test]
fn files_of_an_artist_go_only_into_a_folder_with_the_name() {
    let one = |artist, album| said(artist, album, "A", "1");
    let music = Music::new(&[
        ("Black/Dawn/1.mp3", &one("Foxes", "Dawn")),
        ("Black/Dusk/1.mp3", &one("Foxes", "Dusk")),
        ("X/Bears/[Albums]/Honey/1.mp3", &one("The Bears", "Honey")),
        ("X/Bears/[Albums]/Claw/1.mp3", &one("The Bears", "Claw")),
    ]);
    music.write("Black/folder.jpg", b"x");
    music.scan();
    let rows = wait(music.fixture.app.artists(Some(music.library))).unwrap();
    let foxes = rows.iter().find(|row| row.name == "Foxes").unwrap();
    assert_eq!((foxes.has_folder, foxes.attention.contains(&AttentionFlag::MissingNfo)), (false, false));
    let (foxes, bears) = (ItemRef::Artist(foxes.id), ItemRef::Artist(music.artists()["bears"].id));
    assert_eq!(music.write_nfo(vec![foxes, bears]), [("Foxes".to_owned(), ErrorCode::NoOwnFolder)]);
    let refused = music.set_image(foxes, ArtworkKind::Fanart, Files::Write);
    assert!(matches!(refused, Err(Error::File(ErrorCode::NoOwnFolder))));
    music.set_image(bears, ArtworkKind::Poster, Files::Write).unwrap();
    let mut others = music.fixture.files("Music");
    others.retain(|file| !file.contains("/1.mp3"));
    assert_eq!(others, ["Black/folder.jpg", "X/Bears/artist.nfo", "X/Bears/folder.jpg", "readme.md"]);
    music.assert_quiet("after writing");
}

#[test]
fn a_folder_with_the_name_wins_over_the_one_the_artist_has() {
    let music = Music::new(&[("Black/Dawn/1.mp3", DAWN), ("Black/Dusk/1.mp3", DUSK)]);
    music.track("Foxes/Night/1.mp3", &said("Foxes", "Night", "A", "1"));
    music.scan();
    assert_eq!(folder_of(&music.artists()["foxes"]), Some(Path::new("Foxes")));
    music.assert_like_fresh("with the new folder");
}

#[test]
fn what_names_the_tracks_keeps_working() {
    let one = |album| said("Foxes", album, "A", "1");
    // The library has not seen any of these files.
    for list in ["list.cue", "Scans/a.m3u", "a.pls", "a.XSPF", "a.wpl", "check.sfv", "a.md5", "a.par2"] {
        let music = Music::new(&[("Foxes/dawn/a.mp3", &one("Dawn"))]);
        music.write(&format!("Foxes/dawn/{list}"), b"a.mp3");
        assert_eq!(music.run(music.plan(music.all_items())), []);
        assert!(music.path("Foxes/Dawn (2001)/a.mp3").exists(), "{list}");
        // Nor does the library say later that the name is wrong.
        music.scan();
        assert_eq!(music.plan(music.all_items()).items, [], "{list}");
    }

    // One that comes after the preview counts too.
    let music = Music::new(&[("Foxes/dawn/a.mp3", &one("Dawn"))]);
    let plan = music.plan(music.all_items());
    music.write("Foxes/dawn/a.sfv", b"a.mp3 00000000");
    assert_eq!(music.run(plan), [("Dawn".to_owned(), ErrorCode::Changed)]);
    assert!(music.path("Foxes/dawn/a.mp3").exists());
}

#[test]
fn a_playlist_beside_the_album_holds_only_what_it_names() {
    let one = |album| said("The Foxes", album, "A", "1");
    let lists: [(&str, &[u8]); 5] = [
        ("Foxes/all.m3u", b"#EXTM3U\r\ndusk\\a.mp3\r\nd\xe4mmerung\\a.mp3\r\n"),
        ("Foxes/all.pls", b"[playlist]\nFile1=dusk/a.mp3\nFile2=d%C3%A4mmerung/a.mp3"),
        ("Foxes/all.wpl", "<media src=\"..\\Foxes\\DUSK\\a.mp3\"/><media src=\"da\u{308}mmerung\\a.mp3\"/>".as_bytes()),
        ("Foxes/all.xspf", b"<location>dusk/a.mp3</location><location>d%c3%a4mmerung/a.mp3</location>"),
        ("Foxes/all.m3u8", "Foxes/dusk/a.mp3\n/music/Foxes/dämmerung/a.mp3".as_bytes()),
    ];
    for (list, content) in lists {
        let music = Music::new(&[
            ("Foxes/dawn/a.mp3", &one("Dawn")),
            ("Foxes/dusk/a.mp3", &one("Dusk")),
            ("Foxes/dämmerung/a.mp3", &one("Night")),
        ]);
        music.write(list, content);
        let plan = music.plan(music.all_items());
        let conflicts: Vec<_> = plan.items.iter().flat_map(|item| &item.conflicts).map(|found| found.reason).collect();
        assert_eq!(conflicts, [ConflictReason::Listed; 2], "{list}: {plan:#?}");
        music.run(plan);
        // The list moves along with the folder of the artist.
        let files = music.fixture.files("Music/The Foxes");
        for file in ["Dawn (2001)/01 - A.mp3", "dusk/a.mp3"] {
            assert!(files.contains(&file.to_owned()), "{list}: {files:?}");
        }
        assert_eq!(files.len(), 4, "{list}: {files:?}");
        music.scan();
        assert!(!music.albums().keys().any(|folder| folder.starts_with("Foxes")));
    }

    // From above, it also names the folder of the artist.
    let music = Music::new(&[("Foxes/dawn/a.mp3", &one("Dawn")), ("Foxes/dusk/a.mp3", &one("Dusk"))]);
    music.write("best.m3u", b"Foxes/dusk/a.mp3");
    music.run(music.plan(music.all_items()));
    assert_eq!(
        music.fixture.files("Music"),
        ["Foxes/Dawn (2001)/01 - A.mp3", "Foxes/dusk/a.mp3", "best.m3u", "readme.md"]
    );
}

#[test]
fn albums_are_renamed_when_the_folder_of_their_artist_cannot() {
    let one = |album| said("The Foxes", album, "A", "1");
    let music = Music::new(&[("Foxes/dawn/a.mp3", &one("Dawn")), ("The Foxes/dusk/a.mp3", &one("Dusk"))]);
    let plan = music.plan(music.all_items());
    let conflicts: Vec<_> = plan.items.iter().filter(|item| !item.conflicts.is_empty()).map(|item| item.item).collect();
    assert_eq!(conflicts, [ItemRef::Artist(music.artists()["foxes"].id)], "{plan:#?}");
    assert_eq!(music.run(plan).len(), 1);
    let files = ["Foxes/Dawn (2001)/01 - A.mp3", "The Foxes/Dusk (2001)/01 - A.mp3", "readme.md"];
    assert_eq!(music.fixture.files("Music"), files);
    music.assert_quiet("after the rename");
}

#[test]
fn what_an_older_version_took_from_the_tags_still_follows_them() {
    let tags = |number, genre, year| {
        vec![("ALBUM", "Dawn"), ("ARTIST", "Foxes"), ("TRACKNUMBER", number), ("GENRE", genre), ("DATE", year)]
    };
    let music = Music::new(&[("Dawn/a.mp3", &tags("2", "Rock", "2002")), ("Dawn/b.mp3", &tags("1", "Jazz", "2001"))]);
    let mut dawn = music.album("Dawn");
    assert_eq!((dawn.metadata.year, &*dawn.metadata.genres), (Some(2001), &["Jazz".to_owned(), "Rock".to_owned()][..]));
    // By the names of the files.
    (dawn.metadata.year, dawn.metadata.genres) = (Some(2002), vec!["Rock".to_owned(), "Jazz".to_owned()]);
    music.save(&dawn);
    music.assert_quiet("before new tags");
    music.track("Dawn/a.mp3", &tags("2", "Metal", "2010"));
    music.track("Dawn/b.mp3", &tags("1", "Metal", "2010"));
    music.scan();
    let metadata = music.album("Dawn").metadata;
    assert_eq!((metadata.year, metadata.genres), (Some(2010), vec!["Metal".to_owned()]));
}

#[test]
fn a_folder_of_an_artist_that_is_an_album_too_keeps_their_file() {
    let music = Music::new(&[
        ("Rock/Bears/a.mp3", &said("Bears", "Bears", "A", "1")),
        ("Rock/howl/a.mp3", &said("Wolves", "Howl", "A", "1")),
    ]);
    music.write("Rock/Bears/artist.nfo", b"<artist><title>Bears</title></artist>");
    music.write("Rock/Bears/folder.jpg", b"x");
    music.scan();
    let before = music.fixture.files("Music");
    assert_eq!(music.run(music.plan(vec![ItemRef::Album(music.album("Rock/Bears").id)])), []);
    let bears = ["Bears (2001)/01 - A.mp3", "Bears (2001)/folder.jpg", "artist.nfo"];
    assert_eq!(music.fixture.files("Music/Rock/Bears"), bears);
    music.scan();
    music.assert_like_fresh("after the rename");
    assert_eq!(music.undo(), []);
    assert_eq!(music.fixture.files("Music"), before);
}

/// Those that no track had before too.
#[test]
fn lyrics_belong_to_the_track_with_their_name() {
    let music = Music::new(&[("Foxes/Dawn (2001)/x.mp3", &said("Foxes", "Dawn", "A", "1"))]);
    music.write("Foxes/Dawn (2001)/01 - A.lrc", b"words");
    music.write("Foxes/Dawn (2001)/x.txt", b"more words");
    music.scan();
    assert_eq!(music.run(music.plan(music.all_items())), []);
    assert_eq!(music.albums()[Path::new("Foxes/Dawn (2001)")].1[0].files.len(), 3);
    music.assert_like_fresh("after the rename");
    // It was there before, but could also have come later.
    assert_eq!(music.undo(), [("Dawn".to_owned(), ErrorCode::OthersLeft)]);
    music.assert_like_fresh("after the undo");
}

#[test]
fn an_undo_leaves_an_album_with_its_files() {
    let music = Music::new(&[("Foxes/dawn/a.mp3", &said("Bears", "Dawn", "A", "1"))]);
    music.write("Bears/readme.md", b"x");
    music.track("Mix/a.mp3", &said("Wolves", "Howl", "A", "1"));
    music.track("Mix/howl/a.mp3", &said("Foxes", "Howl", "A", "1"));
    music.scan();
    music.rename("Foxes/dawn", "Mix/dawn");
    music.scan();
    assert_eq!(music.run(music.plan(vec![ItemRef::Album(music.album("Mix/dawn").id)])), []);
    let folder = music.albums().into_keys().find(|folder| folder.ends_with("Dawn (2001)")).unwrap();
    let around = folder.parent().unwrap().to_str().unwrap().to_owned();
    assert_ne!(around, "Mix");
    music.track(&format!("{around}/b.mp3"), &said("Bears", "Honey", "A", "1"));
    music.write(&format!("{around}/folder.jpg"), b"x");
    music.scan();
    assert_eq!(music.undo(), []);
    music.scan();
    assert_eq!(files(&music.album(&around).files), [format!("{around}/folder.jpg Artwork(Poster) None")]);
    music.assert_like_fresh("after the undo");
}

/// The seed of a failure is in its message.
#[test]
fn random_changes_end_like_a_first_scan() {
    // One thread for some of the seeds each: most of the time goes into opening libraries.
    std::thread::scope(|scope| {
        for first in 0..6 {
            scope.spawn(move || (1..=2).for_each(|more| change_at_random(first * 2 + more)));
        }
    });
}

impl Music {
    /// Allowed: tracks came beside a renamed album meanwhile, so what they are takes a scan after the undo: a folder that
    /// is called `Vol. 4` again is a disc now, and the files beside those left behind belong to them.
    fn settle(&self) {
        let is_disc = |path: &str| {
            let beside = fs::read_dir(self.path(path).parent().unwrap()).into_iter().flatten().flatten();
            self.path(path).exists() && beside.map(|entry| entry.path()).any(|path| path.is_file())
        };
        let of_nobody = self.fixture.store().files_above_albums(self.library).unwrap();
        let has_files = |folder: &PathBuf| of_nobody.iter().any(|file| file.path.parent() == Some(folder));
        if ["Foxes/Vol. 4", "Bears/Vol. 1"].into_iter().any(is_disc) || self.albums().keys().any(has_files) {
            self.scan();
        }
    }

    /// Gives a review to every album without one. Of what the last scan has seen; some of it is gone by now.
    fn review_all(&self, review: &str) {
        for (before, _) in self.albums().into_values() {
            let mut after = before.clone();
            after.metadata.review.get_or_insert_with(|| review.to_owned());
            wait(self.fixture.app.save_album(before, after, Files::AppOnly)).unwrap();
        }
    }
}

fn content_of(name: &str, number: usize) -> String {
    match name {
        "artist.nfo" => format!("<artist><title>Foxes</title><biography>{number}</biography></artist>"),
        "album.nfo" => format!(
            "<album><title>N{number}</title><review>R{number}</review><year>199{number}</year>
                 <genre>G{number}</genre><audiodbalbumid>7{number}</audiodbalbumid></album>"
        ),
        _ => format!("{name} {number}"),
    }
}

const FOLDERS: [&str; 12] = [
    "Foxes",
    "Foxes/Dawn",
    "Foxes/Dawn/CD1",
    "Foxes/Dawn/CD2",
    "Foxes/Vol. 4",
    "Foxes/Live/Dusk",
    "Bears",
    "Bears/Howl",
    "Bears/Vol. 1",
    "Mix",
    "Mix/Dawn",
    "",
];

fn random_tags(path: &str, mut random: impl FnMut(usize) -> usize) -> Vec<(&'static str, &'static str)> {
    let mut tags = vec![
        ("ARTIST", ["Foxes", "The Foxes", "Wolves", "Bears"][random(4)]),
        ("ALBUM", ["Dawn", "Dusk", "Dawn (Disc 2)"][random(3)]),
        ("TRACKNUMBER", ["1", "2", "3"][random(3)]),
        ("GENRE", ["Rock", "Jazz", "Metal; Rock"][random(3)]),
        ("DATE", ["2001", "2002"][random(2)]),
    ];
    if random(3) > 0 {
        tags.push(("TITLE", ["Sun", "Moon"][random(2)]));
    }
    tags.extend([None, Some("1"), Some("2")][random(3)].map(|disc| ("DISCNUMBER", disc)));
    if path.ends_with("flac") {
        tags.push(("MUSICBRAINZ_ALBUMID", [ID, OTHER_ID][random(2)]));
    }
    tags
}

fn random_from(mut state: u64) -> impl FnMut(usize) -> usize {
    move |below| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % below
    }
}

fn change_at_random(seed: u64) {
    // Some already have the name of another track after a rename.
    let names = ["1.mp3", "2.mp3", "01 - Moon.mp3", "02 - Sun.mp3", "b.flac"];
    let others = [
        "1.lrc",
        "01 - Moon.lrc",
        "02 - Sun.lrc",
        "b.lrc",
        "folder.jpg",
        "artist.nfo",
        "album.nfo",
        "note.txt",
        "Photos/a.jpg",
    ];
    let mut random = random_from(seed);
    let music = Music::new(&[]);
    let mut done = Vec::new();
    for step in 0..6 {
        let mut touched = Vec::new();
        for _ in 0..if step == 0 { 8 } else { 1 + random(3) } {
            let folder = FOLDERS[random(FOLDERS.len())];
            let at = |name: &str| if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
            match random(if step == 0 { 6 } else { 14 }) {
                0..=3 => {
                    let path = at(names[random(names.len())]);
                    let tags = random_tags(&path, &mut random);
                    done.push(format!("{step}: {path} {tags:?}"));
                    music.track(&path, &tags);
                }
                4..=5 => {
                    let name = others[random(others.len())];
                    let number = if name.ends_with("lrc") { done.len() } else { random(3) };
                    let content = content_of(name, number);
                    done.push(format!("{step}: {} {content}", at(name)));
                    music.write(&at(name), content.as_bytes());
                }
                6 => {
                    let path = at(names[random(names.len())]);
                    done.push(format!("{step}: deletes {path}"));
                    let _ = fs::remove_file(music.path(&path));
                }
                7 if !folder.is_empty() => {
                    done.push(format!("{step}: deletes {folder}"));
                    let _ = fs::remove_dir_all(music.path(folder));
                }
                8 => {
                    let to = FOLDERS[random(FOLDERS.len())];
                    let (from, to) = (at(names[random(names.len())]), format!("{to}/{}", names[random(names.len())]));
                    if music.path(&from).is_file() {
                        done.push(format!("{step}: {from} to {to}"));
                        music.rename(&from, to.trim_start_matches('/'));
                    }
                }
                9 => {
                    done.push(format!("{step}: writes NFO files"));
                    music.review_all(&format!("Mine {step}"));
                    music.write_nfo(music.all_items());
                }
                10 => {
                    done.push(format!("{step}: adds images"));
                    for item in music.all_items() {
                        // Not all have a folder, and some of those are gone by now.
                        let _ = music.set_image(item, ArtworkKind::Poster, Files::Write);
                    }
                }
                kind @ 11..=12 => {
                    let (audio, lyrics) = (music.audio(), music.lyrics());
                    music.scan();
                    if kind == 11 {
                        let mut items = music.all_items();
                        items.retain(|_| random(3) > 0);
                        done.push(format!("{step}: renames {items:?}"));
                        done.push(format!("{:?}", music.run(music.plan(items))));
                    } else if !wait(music.fixture.app.rename_runs()).unwrap().is_empty() {
                        done.push(format!("{step}: takes a rename back: {:?}", music.undo()));
                        music.settle();
                    }
                    let context = format!("seed {seed}: {done:#?}");
                    assert!(audio == music.audio(), "an audio file changed, {context}");
                    music.assert_lyrics(&lyrics, &context);
                    music.assert_quiet(&context);
                }
                _ => {
                    let to = FOLDERS[random(FOLDERS.len())];
                    let is_free = !to.starts_with(folder) && !folder.starts_with(to) && !music.path(to).exists();
                    if is_free && music.path(folder).is_dir() {
                        done.push(format!("{step}: {folder} to {to}"));
                        music.rename(folder, to);
                        touched.push(to);
                    }
                }
            }
            touched.push(folder);
        }
        if random(3) > 0 {
            let folder = touched[random(touched.len())];
            done.push(format!("{step}: scans {folder:?}"));
            music.scan_folder(folder);
        }
        music.scan();
        music.assert_like_fresh(&format!("seed {seed}: {done:#?}"));
    }
}
