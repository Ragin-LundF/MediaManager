//! A generated library through everything the app does, with real videos and the real `ffprobe`. Run by hand:
//!
//! `cargo test --release -p mm-app --test end_to_end -- --ignored --nocapture`
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;
#[path = "../examples/generate_library.rs"]
#[allow(dead_code, reason = "`main` is for the command line")]
mod generate_library;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use common::{Fixture, fixture, wait};
use generate_library::{Counts, generate};
use mm_app::{App, DownloadedImage, FileError, Files, ImageChoice, ImageError, ScrapeOptions, Services};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::JobState;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::rows::{MovieRow, ShowRow};
use mm_files::{ImageDownloader, LibraryRoot};
use mm_providers::{MovieProvider, MovieSetProvider, ShowProvider, TvMaze};

struct World {
    fixture: Fixture,
    counts: Counts,
    movies: LibraryId,
    series: LibraryId,
    kids: LibraryId,
}

const FOLDERS: [&str; 3] = ["media/Filme", "media/Serien", "media/Kinderserien"];

fn world(movies: usize, shows: usize, episodes: usize) -> World {
    let fixture = fixture();
    let counts = generate(&fixture.path("media"), movies, shows, episodes).unwrap();
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.scan.ffprobe_path = None;
    wait(fixture.app.save_settings(settings)).unwrap();
    let add = |folder: &str, kind| {
        let library = fixture.add_library(folder, kind);
        assert_eq!(fixture.scan(library), (JobState::Done, vec![]), "{folder}");
        library
    };
    let movies = add(FOLDERS[0], LibraryKind::Movies);
    let [series, kids] = [FOLDERS[1], FOLDERS[2]].map(|folder| add(folder, LibraryKind::Tv));
    World { fixture, counts, movies, series, kids }
}

impl World {
    fn shows(&self, library: LibraryId) -> Vec<ShowRow> {
        let mut shows = wait(self.fixture.app.shows(Some(library))).unwrap();
        shows.sort_by_key(|show| show.id.0);
        shows
    }

    fn rows(&self) -> (Vec<MovieRow>, Vec<ShowRow>) {
        let mut movies = self.fixture.movies(self.movies);
        let mut shows = [self.shows(self.series), self.shows(self.kids)].concat();
        // Compared in the background, so it can be old here.
        for movie in &mut movies {
            movie.name_differs = false;
        }
        for show in &mut shows {
            show.name_differs = false;
        }
        (movies, shows)
    }

    fn libraries(&self) -> [LibraryId; 3] {
        [self.movies, self.series, self.kids]
    }

    fn scan_all(&self) {
        for library in self.libraries() {
            assert_eq!(self.fixture.scan(library), (JobState::Done, vec![]));
        }
    }

    fn items(&self, library: LibraryId) -> Vec<ItemRef> {
        let (movies, shows) = (self.fixture.movies(library), self.shows(library));
        let movies = movies.into_iter().map(|movie| ItemRef::Movie(movie.id));
        movies.chain(shows.into_iter().map(|show| ItemRef::Show(show.id))).collect()
    }

    fn disk(&self) -> BTreeMap<String, Vec<u8>> {
        let files = self.fixture.files("media").into_iter();
        files.map(|file| (file.clone(), fs::read(self.fixture.path("media").join(file)).unwrap())).collect()
    }
}

#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn a_library_goes_through_everything_and_nothing_is_lost() {
    let mut world = world(60, 8, 160);
    let (movies, shows) = world.rows();
    let found = Counts {
        movies: movies.len(),
        shows: world.shows(world.series).len(),
        kids_shows: world.shows(world.kids).len(),
        episodes: shows.iter().map(|show| show.episode_count as usize).sum(),
    };
    assert_eq!(found, world.counts);
    let without_facts: Vec<_> = movies.iter().filter(|movie| movie.video_codec.as_deref() != Some("h264")).collect();
    assert!(without_facts.is_empty(), "not probed: {without_facts:?}");
    assert!(movies.iter().all(|movie| movie.audio_languages == ["de"]), "{:?}", movies[0]);

    let untouched = world.disk();
    world.scan_all();
    assert_eq!(world.rows(), (movies.clone(), shows.clone()), "an unchanged rescan changes nothing");
    assert!(world.disk() == untouched, "scans do not write");

    // Edit, with the element of another app in the NFO.
    let nfo_of = |movie: &mm_domain::movies::Movie| {
        let nfo = movie.files.iter().find(|file| file.path.extension().is_some_and(|extension| extension == "nfo"));
        nfo.map(|nfo| fs::read_to_string(world.fixture.path(FOLDERS[0]).join(&nfo.path)).unwrap())
    };
    for row in &movies {
        let before = wait(world.fixture.app.movie(row.id)).unwrap().unwrap();
        let had_nfo = nfo_of(&before);
        let mut after = before.clone();
        after.metadata.title = format!("{} neu", before.metadata.title);
        let saved = wait(world.fixture.app.save_movie(before, after, Files::Write)).unwrap();
        assert_eq!(saved.problems, []);
        let nfo = nfo_of(&saved.item).expect("every edited movie has an NFO");
        assert!(nfo.contains(&format!("<title>{} neu</title>", row.title)), "{nfo}");
        assert_eq!(nfo.contains("<myskin>keep me"), had_nfo.is_some_and(|old| old.contains("<myskin>")), "{nfo}");
    }
    assert_eq!(world.rows().0.len(), movies.len());

    // Artwork from a file.
    let image = world.fixture.path("own.jpg");
    fs::copy(world.fixture.path(&first_jpg(&untouched)), &image).unwrap();
    for item in world.items(world.movies) {
        let choice = ImageChoice::File(image.clone());
        wait(world.fixture.app.set_artwork(item, ArtworkKind::Landscape, choice, Files::Write)).unwrap();
    }

    // Rename all, and back.
    let before = (world.rows(), world.disk());
    let mut runs = Vec::new();
    for library in world.libraries() {
        let plan = wait(world.fixture.app.preview_rename(library, world.items(library))).unwrap();
        let conflicts: Vec<_> = plan.items.iter().flat_map(|item| &item.conflicts).collect();
        assert!(conflicts.is_empty() && !plan.items.is_empty(), "{conflicts:?}");
        assert_eq!(world.fixture.finish(world.fixture.app.start_rename(library, plan)), []);
        runs.push(wait(world.fixture.app.rename_runs()).unwrap().into_iter().map(|run| run.id).max_by_key(|id| id.0));
        let again = wait(world.fixture.app.preview_rename(library, world.items(library))).unwrap();
        assert_eq!(again.items, [], "every name is right now");
    }
    let renamed = world.disk();
    let contents = |disk: &BTreeMap<String, Vec<u8>>| {
        let mut contents: Vec<_> = disk.values().cloned().collect();
        contents.sort();
        contents
    };
    assert!(contents(&renamed) == contents(&before.1), "a rename loses and changes no file");
    assert!(renamed.keys().ne(before.1.keys()));

    // The names are read back as the same items, also after a restart.
    world.fixture = world.fixture.reopen();
    let after_rename = world.rows();
    world.scan_all();
    assert_eq!(world.rows(), after_rename);
    assert_eq!(world.disk(), renamed);

    for run in runs.into_iter().rev().flatten() {
        assert_eq!(world.fixture.finish(world.fixture.app.undo_rename(run)), []);
    }
    let undone = world.disk();
    assert_eq!(undone.keys().collect::<Vec<_>>(), before.1.keys().collect::<Vec<_>>());
    let same_contents = undone == before.1;
    assert!(same_contents, "undo changed the contents of a file");
    world.scan_all();
    assert_eq!(world.rows(), before.0);
}

fn first_jpg(disk: &BTreeMap<String, Vec<u8>>) -> String {
    let jpg = disk.keys().find(|file| Path::new(file).extension().is_some_and(|extension| extension == "jpg"));
    format!("media/{}", jpg.unwrap())
}

/// The names of the media servers, for a movie, one on a disc, one that shares its folder, and a show.
#[test]
#[ignore = "needs ffmpeg and ffprobe"]
fn every_server_gets_the_files_it_reads() {
    const RELEASE: &str = "Baerenklau.ueber.Muehlrad.1957.German.DL.1080p.BluRay.x264-DEMO";
    const DISC: &str = "Glühwurm über Hafenlicht (1971)";
    const SHARED: &str = "Kurzfilme/Ziegeldach über Moorhuhn (1992)";
    const SHOW: &str = "Villa Drehorgel für Kohlmeise (1957)";
    const EPISODE: &str = "Season 1/Villa.Drehorgel.fuer.Kohlmeise.S01E02.German.720p.WEB.h264-DEMO";
    // New files; `<base>` is the name of the video.
    let servers = [
        (
            MediaServer::Plex,
            ["<base>.nfo", "clearlogo.jpg", "fanart.jpg", "poster.jpg"].as_slice(),
            ["Season 1/Season01.jpg"].as_slice(),
            "<base>.jpg",
        ),
        (
            MediaServer::Emby,
            &["<base>-clearlogo.jpg", "<base>-poster.jpg", "<base>.nfo", "fanart.jpg"],
            &["Season 1/season.nfo"],
            "<base>-thumb.jpg",
        ),
        (
            MediaServer::Jellyfin,
            &["<base>-clearlogo.jpg", "<base>-fanart.jpg", "<base>-poster.jpg", "<base>.nfo"],
            &["Season 1/poster.jpg", "Season 1/season.nfo"],
            "<base>-thumb.jpg",
        ),
    ];
    for (server, movie_files, season_files, still) in servers {
        let world = world(20, 4, 40);
        let original: BTreeSet<_> = world.fixture.files("media").into_iter().collect();
        let mut settings = wait(world.fixture.app.settings()).unwrap();
        settings.default_profile.servers = [server].into();
        wait(world.fixture.app.save_settings(settings)).unwrap();

        let image = world.fixture.path("own.jpg");
        fs::copy(world.fixture.path(FOLDERS[1]).join(SHOW).join("poster.jpg"), &image).unwrap();
        let set = |item, kind| {
            wait(world.fixture.app.set_artwork(item, kind, ImageChoice::File(image.clone()), Files::Write)).unwrap();
        };
        for library in world.libraries() {
            for item in world.items(library) {
                for kind in [ArtworkKind::Poster, ArtworkKind::Fanart, ArtworkKind::Clearlogo] {
                    set(item, kind);
                }
            }
        }
        let show = world.shows(world.series).into_iter().find(|show| SHOW.starts_with(&show.title)).unwrap();
        let season = wait(world.fixture.app.show(show.id)).unwrap().unwrap().seasons.remove(0);
        set(ItemRef::Season(season.id), ArtworkKind::Poster);
        for episode in wait(world.fixture.app.episodes(show.id)).unwrap() {
            set(ItemRef::Episode(episode.id), ArtworkKind::Thumb);
        }
        for library in world.libraries() {
            let write = world.fixture.app.start_nfo_write(library, world.items(library), false, Files::Write);
            assert_eq!(world.fixture.finish(write), []);
        }

        let new_below = |library: &str, folder: &str| -> Vec<String> {
            let files = world.fixture.files("media").into_iter().filter(|file| !original.contains(file));
            files.filter_map(|file| Some(file.strip_prefix(&format!("{library}/{folder}"))?.to_owned())).collect()
        };
        let video = RELEASE.to_lowercase();
        let mut expected: Vec<_> =
            movie_files.iter().map(|name| format!("/{}", name.replace("<base>", &video))).collect();
        expected.sort();
        assert_eq!(new_below("Filme", RELEASE), expected, "{server:?}");
        assert_eq!(new_below("Filme", DISC), ["/clearlogo.jpg", "/fanart.jpg", "/movie.nfo"], "{server:?}");
        let disc = world.fixture.read(&format!("{}/{DISC}/movie.nfo", FOLDERS[0]));
        assert!(disc.contains("<source>DVD</source>") && disc.contains("<codec>h264</codec>"), "{disc}");
        assert_eq!(new_below("Filme", SHARED), ["-clearlogo.jpg", "-fanart.jpg"], "{server:?}");
        assert_eq!(
            new_below("Serien", &format!("{SHOW}/{EPISODE}")),
            [still.trim_start_matches("<base>"), ".nfo"],
            "{server:?}"
        );
        let mut others = new_below("Serien", &format!("{SHOW}/"));
        others.retain(|file| !file.contains("S01E"));
        let mut expected = [&["clearlogo.jpg", "fanart.jpg"], season_files].concat();
        expected.sort_unstable();
        assert_eq!(others, expected, "{server:?}");
    }
}

/// Everything real but the trash.
struct Internet(common::world::World, ImageDownloader);

#[async_trait]
impl Services for Internet {
    fn movies(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        None
    }

    fn movie_sets(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        None
    }

    fn shows(&self, provider: &Provider, _: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        (*provider == Provider::Tvmaze).then(|| Arc::new(TvMaze::default()) as _)
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        self.1.download(url).await
    }

    async fn download_subtitle(&self, _: &str) -> Result<Vec<u8>, ImageError> {
        Err(ImageError::InvalidUrl)
    }

    fn write(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        self.0.write(root, path, content)
    }

    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        self.0.move_to_trash(root, path)
    }
}

/// `cargo test --release -p mm-app --test end_to_end tvmaze -- --ignored --nocapture`
#[test]
#[ignore = "asks the real TVmaze"]
fn tvmaze_fills_a_real_show() {
    let Fixture { app, secrets, world, folder, .. } = fixture();
    drop(app);
    let services = Internet(world.clone(), ImageDownloader::new().unwrap());
    let (app, events) = App::open_with(
        &folder.path().join("data"),
        &folder.path().join("config"),
        Box::new(secrets.clone()),
        Box::new(services),
    )
    .unwrap();
    let fixture = Fixture { app, events, secrets, world, folder };
    for file in ["S01E01-E02", "S01E03", "S01E04", "S01E05"] {
        fixture.write(&format!("Series/Chernobyl (2019)/Season 01/Chernobyl - {file}.mkv"), file);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let show = wait(fixture.app.shows(Some(library))).unwrap().remove(0);
    let scrape =
        fixture.app.start_scrape(library, vec![ItemRef::Show(show.id)], ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.finish(scrape), []);

    let files = fixture.files("Series");
    let nfo = fixture.read("Series/Chernobyl (2019)/tvshow.nfo");
    let double = fixture.read("Series/Chernobyl (2019)/Season 01/Chernobyl - S01E01-E02.nfo");
    println!("{files:#?}\n{nfo}\n{double}");
    assert!(files.contains(&"Chernobyl (2019)/poster.jpg".to_owned()));
    assert!(nfo.contains("<uniqueid type=\"tvmaze\"") && nfo.contains("<status>Ended</status>"));
    assert!(double.matches("<episodedetails>").count() == 2 && double.contains("<title>1:23:45</title>"));
    assert_eq!(wait(fixture.app.episodes(show.id)).unwrap().len(), 5);
}
