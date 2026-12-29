//! Demo mode: `MEDIAMANAGER_DEMO=<link>` runs the app on invented titles and painted posters. Nothing is read from or
//! written to the disk. The link picks page and look, as in the design prototype:
//! `lib/movies?theme=videothek&mode=dark&lang=de&layout=shelf&gap=poster`, see [`link::Link`].

mod art;
pub mod confirm;
pub mod link;
pub mod movie;
pub mod rename;
pub mod scrape;
mod titles;
pub mod tv;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::App;
use mm_app::{ChangedFile, ChangedFiles, EndedJob, FileChangeKind, Record, Recorded};
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId, ShowId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind, JobProgress, JobState};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};

use super::backend::{has_ended, online};
use super::i18n::t;
use super::library_data::{ImageBytes, Job, LibraryData, LoadImage, Shelf, Trouble};
use super::library_look::Looks;
use super::logbook::Logbook;
use titles::DemoTitle;

pub const MOVIES: LibraryId = LibraryId(1);
pub const SERIES: LibraryId = LibraryId(2);
const KIDS: LibraryId = LibraryId(3);
const DOCUMENTARIES: LibraryId = LibraryId(4);
const MOVIE_COUNT: usize = 5214;
const DOCUMENTARY_COUNT: usize = 640;

/// Fills the app with demo data. `german` picks the names of the libraries, which are user data otherwise. `state` puts
/// the movies into one of the states of [`link::Link::state`].
pub fn install(german: bool, state: Option<&str>, cx: &mut App) {
    let shelves = [
        (MOVIES, titles::movies(MOVIES, MOVIE_COUNT, titles::MOVIES)),
        (SERIES, titles::shows(SERIES, 412, titles::SERIES)),
        (KIDS, titles::shows(KIDS, 86, titles::KIDS)),
        (DOCUMENTARIES, titles::movies(DOCUMENTARIES, DOCUMENTARY_COUNT, &[])),
    ];
    let mut art = HashMap::new();
    let mut titles = Vec::new();
    for (library, shelf) in shelves {
        let mut rows = Vec::with_capacity(shelf.len());
        for DemoTitle { title, art: poster } in shelf {
            // Items have the ids of their posters.
            let id = match title.item() {
                ItemRef::Movie(id) => id.0,
                ItemRef::Show(id) => id.0,
                _ => continue,
            };
            art.insert(id, poster);
            rows.push(title);
        }
        titles.push((library, rows));
    }
    let load: LoadImage = Arc::new(move |image, _| {
        if let Some(source) = online::source_of(image) {
            return scrape::picture(&source, &art);
        }
        if let Some(backdrop) = movie::backdrop_owner(image) {
            return art.get(&backdrop.file_id.0).map(|poster| ImageBytes::Svg(poster.backdrop_svg()));
        }
        if let Some((show, number)) = tv::still_owner(image) {
            return art.get(&show).map(|poster| ImageBytes::Svg(tv::still(poster, number).backdrop_svg()));
        }
        art.get(&image.file_id.0).map(|poster| ImageBytes::Svg(poster.svg()))
    });
    let mut data = LibraryData::new(load);
    data.set_libraries(libraries(german));
    for (library, rows) in titles {
        match state.filter(|_| library == MOVIES) {
            Some("loading") => {}
            Some("empty") => data.set_shelf(library, Shelf::new(Vec::new())),
            Some("error") => data.set_trouble(library, Some(Trouble::NotLoaded)),
            Some("offline") => {
                let folder = PathBuf::from("/Volumes/Archive/Movies");
                let missing = Trouble::DriveMissing { folder, is_whole_library: true };
                data.set_shelf(library, Shelf::new(rows));
                data.set_trouble(library, Some(missing));
            }
            Some("unassigned") => data.set_shelf(library, Shelf::new(rows).with_unassigned(unassigned())),
            _ => data.set_shelf(library, Shelf::new(rows)),
        }
    }
    data.set_jobs(jobs());
    cx.set_global(data);
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    Looks::note_scan(MOVIES, Timestamp(now), cx);
    Looks::note_scan(DOCUMENTARIES, Timestamp(now - 3 * 86_400), cx);
    fill_log(now, cx);
    cx.set_global(scrape::State(state.map(str::to_owned)));
}

/// The jobs that have ended, a file and a message.
fn fill_log(now: i64, cx: &mut App) {
    let file = |kind, path: &str| ChangedFile { path: Path::new("/Volumes/Archive/Movies").join(path), kind };
    let moved = |from: &str, to: &str| file(FileChangeKind::Moved(Path::new("/Volumes/Archive/Movies").join(from)), to);
    let ended = jobs().into_iter().filter(has_ended).zip(1..).map(|(status, minutes)| {
        let mut files = ChangedFiles::default();
        if status.progress.kind == JobKind::Rename {
            files.list = vec![
                moved("night.ferry.1961.mkv", "Night Ferry (1961)/Night Ferry (1961).mkv"),
                moved("night.ferry.1961.nfo", "Night Ferry (1961)/Night Ferry (1961).nfo"),
                file(FileChangeKind::Trashed, "night.ferry.sample.mkv"),
            ];
            files.more = 79;
        }
        let errors = job_errors(status.progress.id);
        let time = Timestamp(now - 60 * (10 - minutes));
        Record { time, what: Recorded::Job(EndedJob { status, errors, files }) }
    });
    let mut records: Vec<Record> = ended.collect();
    let saved = file(FileChangeKind::Replaced, "Salt Road (1998)/Salt Road (1998).nfo");
    records.push(Record { time: Timestamp(now - 45), what: Recorded::File(saved) });
    Logbook::add_records(records, cx);
    Logbook::note(t("backup.done").to_owned(), false, cx);
}

fn unassigned() -> Vec<PathBuf> {
    let names = ["Night Ferry making of.mkv", "Interview.mp4", "Lighthouse Keepers deleted scenes.mkv"];
    names.into_iter().map(|name| PathBuf::from("/Volumes/Archive/Movies/Extras").join(name)).collect()
}

#[cfg(test)]
pub fn movies() -> Vec<super::title::Title> {
    titles::movies(MOVIES, MOVIE_COUNT, titles::MOVIES).into_iter().map(|movie| movie.title).collect()
}

#[cfg(test)]
pub fn show() -> super::title::Title {
    titles::shows(SERIES, 1, &["Tidewatch"]).remove(0).title
}

fn libraries(german: bool) -> Vec<Library> {
    let library = |id: LibraryId, names: [&str; 2], kind, color: &str, icon: &str, path: &str| Library {
        id,
        name: names[usize::from(german)].to_owned(),
        kind,
        color: color.to_owned(),
        icon: icon.to_owned(),
        roots: vec![LibraryRoot { id: RootId(id.0), path: PathBuf::from(path) }],
        metadata_language: "de".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    };
    vec![
        library(MOVIES, ["Movies", "Filme"], LibraryKind::Movies, "red", "film", "/Volumes/Archive/Movies"),
        library(SERIES, ["Series", "Serien"], LibraryKind::Tv, "teal", "tv", "/Volumes/Archive/Series"),
        library(KIDS, ["Kids series", "Kinderserien"], LibraryKind::Tv, "orange", "baby", "/Volumes/Family/Kids"),
        library(
            DOCUMENTARIES,
            ["Documentaries", "Dokus"],
            LibraryKind::Movies,
            "graphite",
            "globe",
            "/Volumes/Archive/Docs",
        ),
    ]
}

/// What went wrong in a job.
pub fn job_errors(id: JobId) -> Vec<ItemError> {
    let error = |index, label: &str, code| ItemError {
        item: Some(ItemRef::Show(ShowId(titles::item_id(KIDS, index)))),
        label: label.to_owned(),
        code,
    };
    if id == JobId(5) {
        return vec![error(3, "Paper Boats", ErrorCode::InvalidData)];
    } else if id != JobId(3) {
        return Vec::new();
    }
    vec![
        error(0, "Pip and the Kite", ErrorCode::NoMatch),
        error(1, "Moss Hollow", ErrorCode::Network),
        error(2, "The Button Boat", ErrorCode::RateLimited),
    ]
}

fn jobs() -> Vec<Job> {
    let job = |id, kind, state, done, total, error_count, library| Job {
        progress: JobProgress { id: JobId(id), kind, state, done, total: Some(total), current: None, error_count },
        library: Some(library),
        is_quiet: false,
        folders: Vec::new(),
        has_news: false,
        wants_answer: false,
    };
    vec![
        job(1, JobKind::Scan, JobState::Running, 255, 412, 0, SERIES),
        job(2, JobKind::Artwork, JobState::Queued, 0, 112, 0, MOVIES),
        job(3, JobKind::Scrape, JobState::Failed, 12, 86, 3, KIDS),
        job(4, JobKind::Rename, JobState::Done, 41, 41, 0, MOVIES),
        job(5, JobKind::Nfo, JobState::Done, 86, 86, 1, KIDS),
    ]
}
