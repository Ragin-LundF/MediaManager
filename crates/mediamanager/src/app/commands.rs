//! The one place where the UI asks `mm-app` to do something. Views build a [`Command`], show [`obstacle`] on a control
//! that cannot work now, and call [`run`]. What comes of it arrives through `LibraryData` or as a toast.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Task, Window};
use mm_app::names::actor_image;
use mm_app::{
    BulkChange, Files, ItemWork, KindChange, Patience, Reply, Retry, ScanFolder, ScrapeOptions, check_command,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::commands::UserCommand;
use mm_domain::ids::{EpisodeId, ItemRef, JobId, LibraryId, MediaFileId, MovieId, RenameRunId, RootId};
use mm_domain::library::LibraryKind;
use mm_domain::profile::Profile;
use mm_domain::rename::RenamePlan;

use super::backend::{Backend, error_text, show_jobs};
use super::i18n::{number, t, tr};
use super::library_data::{LibraryData, Trouble};
use super::library_look::Looks;
use super::settings_model::SettingsModel;
use super::title::{Gap, Title};
use crate::ui::confirm::{Asked, Question, ask, ask_plainly};
use crate::ui::user_commands;
use crate::ui::widgets::{confirm, problem_anywhere, toast_problem, toast_with_undo};

/// How long nothing changes before media servers look at the changed folders.
const SERVER_PAUSE: Duration = Duration::from_secs(5);

/// How long nothing changes before the offline library gets it, and the shortest time between two updates.
const OFFLINE_QUIET: Duration = Duration::from_mins(2);
const OFFLINE_PAUSE: Duration = Duration::from_mins(10);

/// How long after the start the weekly backup looks for a moment in which nothing runs.
const BACKUP_QUIET: Duration = Duration::from_secs(30);

/// The items of a command belong to its library.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Reads the folders of a library again.
    Scan(LibraryId),
    /// Reads some folders of a library again.
    ScanFolders(LibraryId, Vec<ScanFolder>),
    /// The same for the folders of movies and shows.
    ScanTitles(LibraryId, Vec<ItemRef>),
    WriteNfo(LibraryId, Vec<ItemRef>),
    /// Like [`Self::WriteNfo`], also over files that cannot be read as a whole; those go to the trash.
    ReplaceNfo(LibraryId, Vec<ItemRef>),
    /// Does the work of an ended job again, for what it had problems with.
    Retry(JobId),
    /// Matches what is clear and gets the metadata. The rest waits for the user. Asks nothing: the page where it starts
    /// did, see [`match_writes`].
    Match(LibraryId, Vec<ItemRef>, ScrapeOptions, WithFiles),
    /// Downloads the best artwork: one kind, or all that the library lacks.
    GetArtwork(LibraryId, Vec<ItemRef>, Option<ArtworkKind>),
    /// Downloads a trailer for each title that has none.
    GetTrailers(LibraryId, Vec<ItemRef>),
    /// Downloads the subtitles that are missing in the languages of the settings.
    GetSubtitles(LibraryId, Vec<ItemRef>),
    /// Gets new ratings and changes nothing else.
    UpdateRatings(LibraryId, Vec<ItemRef>),
    /// Looks whether the end of videos is missing: of these items, or of the whole library.
    CheckVideos(LibraryId, Option<Vec<ItemRef>>),
    Change(LibraryId, Vec<ItemRef>, Vec<BulkChange>),
    /// Forgets the items; their files stay, so the next scan finds them again.
    Remove(Vec<ItemRef>),
    /// Keeps movies and shows out of sight for good, or shows them again.
    Hide(Vec<ItemRef>, bool),
    /// Moves the items with their files to the trash.
    Trash(LibraryId, Vec<ItemRef>),
    /// Moves the version of a movie or episode that a video belongs to to the trash, never the last one.
    TrashVersion(LibraryId, ItemRef, MediaFileId),
    /// Names the version a video belongs to; without a name its file decides.
    NameVersions(LibraryId, MovieId, Vec<(MediaFileId, String)>),
    /// Makes the version a video belongs to a movie of its own.
    Split(LibraryId, MovieId, MediaFileId),
    /// Makes the videos of the others versions of the first movie.
    Merge(LibraryId, MovieId, Vec<MovieId>),
    /// Makes series of movies or movies of series, see [`change_kind`].
    ChangeKind(LibraryId, Vec<ItemRef>),
    /// Runs a program of the user, who allows it first if it is new or has changed.
    RunProgram(LibraryId, Vec<ItemRef>, UserCommand),
}

/// Whether files in the media folders follow a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithFiles {
    Yes,
    /// Only the library of the app changes.
    No,
}

/// Why `command` cannot run on titles of `library` now, for a tooltip. `None` when it can.
pub fn obstacle(command: &Command, library: LibraryId, cx: &App) -> Option<&'static str> {
    match command {
        // Finds out whether the drive is back.
        Command::Scan(_)
        | Command::ScanFolders(..)
        | Command::ScanTitles(..)
        | Command::Remove(_)
        | Command::Hide(..) => locked(cx),
        Command::CheckVideos(library, _) if has_no_videos(*library, cx) => Some(t("command.no_videos")),
        Command::RunProgram(_, _, command) if check_command(command).is_err() => Some(t("command.unfinished")),
        _ => no_changes(library, cx),
    }
}

fn has_no_videos(library: LibraryId, cx: &App) -> bool {
    LibraryData::global(cx).library(library).is_some_and(|library| library.kind == LibraryKind::Music)
}

/// Why this app changes nothing and asks nobody else to: it is the demo or an offline library.
pub fn locked(cx: &App) -> Option<&'static str> {
    if Backend::app(cx).is_none() { Some(t("command.demo")) } else { read_only(cx) }
}

/// The same for an offline library only. The demo shows the pages for changes, too.
pub fn read_only(cx: &App) -> Option<&'static str> {
    Backend::app(cx)?.offline_since().map(|_| t("command.read_only"))
}

/// Why nothing of `library` can be changed now.
pub fn no_changes(library: LibraryId, cx: &App) -> Option<&'static str> {
    if let Some(reason) = locked(cx) {
        return Some(reason);
    }
    let trouble = LibraryData::global(cx).trouble(library);
    let is_offline = matches!(trouble, Some(Trouble::DriveMissing { is_whole_library: true, .. }));
    is_offline.then(|| t("command.offline"))
}

/// Starts `command`, after a question if it changes files. Progress shows in the activity, problems as a toast.
pub fn run(command: Command, window: &mut Window, cx: &mut App) {
    if let Some(reason) = read_only(cx) {
        return toast_problem(reason, window, cx);
    }
    let question = match &command {
        Command::WriteNfo(_, items) => {
            Question::new(about(items, ["confirm.nfo", "confirm.nfo_one", "confirm.nfo_many"], cx))
        }
        Command::ReplaceNfo(..) => Question::new(t("job.replace_nfo_title"))
            .about(t("job.replace_nfo_text"))
            .button(t("job.replace_nfo_do"))
            .always(),
        Command::Change(_, items, _) => change_question(items, cx),
        Command::Trash(_, items) => {
            Question::new(about(items, ["movie.trash_ask", "tv.trash_ask_one", "confirm.trash_many"], cx))
        }
        Command::TrashVersion(..) => Question::new(t("versions.trash_ask")).about(t("versions.trash_text")),
        Command::RunProgram(library, items, wanted) if !wanted.is_allowed => {
            let (library, items) = (*library, items.clone());
            let run = move |allowed, window: &mut Window, cx: &mut App| {
                start(Command::RunProgram(library, items.clone(), allowed), window, cx);
            };
            return user_commands::ask_to_allow(wanted, run, window, cx);
        }
        _ => return start(command, window, cx),
    };
    run_after(question, command, |_, _| {}, window, cx);
}

/// The question before `items` change; it can be answered with a change in the app only.
pub fn change_question(items: &[ItemRef], cx: &App) -> Question {
    Question::new(about(items, ["confirm.save", "confirm.save_one", "confirm.save_many"], cx)).can_keep_files()
}

/// The first text for a title with a known name, the second for one item, the last for several.
fn about(items: &[ItemRef], [named, one, many]: [&'static str; 3], cx: &App) -> String {
    let [item] = items else { return tr(many, &[("n", &number(items.len()))]) };
    match LibraryData::global(cx).find(*item) {
        Some((_, title)) => tr(named, &[("name", &title.name())]),
        None => t(one).to_owned(),
    }
}

/// Runs a command that changes files after `question`, and `then` once it has started.
pub fn run_after(
    question: Question,
    command: Command,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    after(start_after(question, command, window, cx), |(), window, cx| then(window, cx), window, cx);
}

/// Runs `then` with what came of the work, or says what went wrong.
pub fn after<T: 'static>(
    asked: Asked<T>,
    then: impl FnOnce(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) {
    window
        .spawn(cx, async move |cx| {
            let Some(result) = asked.await else { return };
            let _ = cx.update(|window, cx| match result {
                Ok(done) => then(done, window, cx),
                Err(error) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
}

/// Like [`run_after`], for who needs the answer. It ends when the work has started.
pub fn start_after(question: Question, command: Command, window: &Window, cx: &App) -> Asked<()> {
    let (Some(app), Some((library, items, work))) = (Backend::app(cx), work_of(command)) else {
        return Task::ready(Some(Err(mm_app::Error::Internal)));
    };
    // The trash is asked about even by those who do not want questions.
    let is_trash = matches!(work, ItemWork::Trash | ItemWork::TrashVersion(_));
    let question = if is_trash { question.button(t("movie.trash")).always().dangerous() } else { question };
    let question = question.of(items.len());
    ask(
        question,
        move |files, cx| {
            let items = items.clone();
            match (&work, files) {
                (_, Files::Preview(preview)) => {
                    let previewed = app.preview_work(library, items, work.clone(), preview);
                    return cx.background_spawn(previewed);
                }
                (ItemWork::Nfo { replace_damaged }, files) => {
                    app.start_nfo_write(library, items, *replace_damaged, files);
                }
                (ItemWork::Change(changes), files) => {
                    app.start_change(library, items, changes.clone(), files);
                }
                (ItemWork::Trash, files) => {
                    app.start_trash(library, items, files);
                }
                (ItemWork::TrashVersion(video), files) => {
                    for item in items {
                        app.start_version_trash(library, item, *video, files.clone());
                    }
                }
            }
            Task::ready(Ok(()))
        },
        window,
        cx,
    )
}

fn work_of(command: Command) -> Option<(LibraryId, Vec<ItemRef>, ItemWork)> {
    Some(match command {
        Command::WriteNfo(library, items) => (library, items, ItemWork::Nfo { replace_damaged: false }),
        Command::ReplaceNfo(library, items) => (library, items, ItemWork::Nfo { replace_damaged: true }),
        Command::Change(library, items, changes) => (library, items, ItemWork::Change(changes)),
        Command::Trash(library, items) => (library, items, ItemWork::Trash),
        Command::TrashVersion(library, item, video) => (library, vec![item], ItemWork::TrashVersion(video)),
        _ => return None,
    })
}

fn command_of(library: LibraryId, items: Vec<ItemRef>, work: ItemWork) -> Option<Command> {
    Some(match work {
        ItemWork::Nfo { replace_damaged: false } => Command::WriteNfo(library, items),
        ItemWork::Nfo { replace_damaged: true } => Command::ReplaceNfo(library, items),
        ItemWork::Change(changes) => Command::Change(library, items, changes),
        ItemWork::Trash => Command::Trash(library, items),
        ItemWork::TrashVersion(video) => Command::TrashVersion(library, *items.first()?, video),
    })
}

/// What a match writes into the folders of `library`, in words. `None` if the library writes nothing.
pub fn match_writes(library: LibraryId, options: &ScrapeOptions, cx: &App) -> Option<String> {
    let library = LibraryData::global(cx).library(library)?;
    let settings = &cx.global::<SettingsModel>().0;
    let profile = library.effective_profile(&settings.default_profile);
    let has_servers = !profile.servers.is_empty();
    let has_sets = library.kind.has_movies() && library.set_info_folder.is_some();
    let has_images = has_servers && options.artwork && !profile.artwork.is_empty();
    let kinds = [
        (has_servers && profile.write_nfo, "confirm.kind_nfo"),
        (has_images, "confirm.kind_images"),
        (has_servers && options.artwork && writes_actors(profile), "confirm.kind_actors"),
        (has_servers && has_sets, "confirm.kind_sets"),
        // Every server reads the same names.
        (settings.trailers.after_match, "confirm.kind_trailers"),
    ];
    let kinds: Vec<&str> = kinds.into_iter().filter(|(writes, _)| *writes).map(|(_, key)| t(key)).collect();
    let mut text = tr("confirm.match_writes", &[("kinds", &kinds.join(", "))]);
    if has_images && !options.only_empty {
        text = format!("{text} {}", t("confirm.images_former"));
    }
    text = format!("{text} {}", t("confirm.match_exactly"));
    if settings.delete_without_trash {
        text = format!("{text} {}", t("confirm.may_delete"));
    }
    (!kinds.is_empty()).then_some(text)
}

/// Whether a server of the profile reads images of actors, and it wants them.
fn writes_actors(profile: &Profile) -> bool {
    profile.actor_images && actor_image(profile, "A", "jpg").is_some()
}

/// Whether the user wants to see what happens to files before it happens.
pub fn asks_before_writing(cx: &App) -> bool {
    cx.global::<SettingsModel>().0.ask_before_writing
}

fn retry(job: JobId, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else { return };
    let question = match app.retry_of(job) {
        None => {
            toast_problem(t("error.not_found"), window, cx);
            return;
        }
        Some(Retry::Harmless) => None,
        Some(Retry::Match(library, count)) => match_writes(library, &ScrapeOptions::default(), cx).map(|text| {
            Question::about_titles("confirm.match_one", "confirm.match_many", count)
                .about(text)
                .button(t("confirm.match_do"))
                .can_keep_files()
        }),
        Some(Retry::Ratings(library, count)) => ratings_question(library, count, cx),
        Some(Retry::Work(library, items, work)) => {
            if let Some(command) = command_of(library, items, work) {
                run(command, window, cx);
            }
            return;
        }
        Some(Retry::Artwork { count, replaces }) => Some(images_question(count, replaces)),
        Some(Retry::Trailers(count)) => Some(trailers_question(count)),
        Some(Retry::Subtitles(count)) => Some(subtitles_question(count)),
    };
    let files = question.map_or(Task::ready(Some(Files::Write)), |question| ask_plainly(question, window, cx));
    cx.spawn(async move |_| files.await.map(|files| app.retry_job(job, files))).detach();
}

/// `None` if the library writes no NFO files.
fn ratings_question(library: LibraryId, count: usize, cx: &App) -> Option<Question> {
    let writes = LibraryData::global(cx).library(library).is_some_and(|library| {
        let profile = library.effective_profile(&cx.global::<SettingsModel>().0.default_profile);
        profile.write_nfo && !profile.servers.is_empty()
    });
    writes.then(|| {
        Question::about_titles("confirm.ratings_one", "confirm.ratings_many", count)
            .about(t("confirm.ratings_text"))
            .may_lose_files(true)
            .button(t("confirm.ratings_do"))
            .can_keep_files()
    })
}

/// `replaces`: images of a former match go to the trash.
fn images_question(count: usize, replaces: bool) -> Question {
    let question = Question::about_titles("confirm.images_one", "confirm.images", count);
    let others = t(if replaces { "confirm.images_former" } else { "confirm.images_stay" });
    question
        .about(format!("{} {others}", t("confirm.images_text")))
        .button(t("confirm.images_do"))
        .may_lose_files(replaces)
}

fn trailers_question(count: usize) -> Question {
    let question = Question::about_titles("trailer.ask_one", "trailer.ask_many", count);
    question.about(t("trailer.ask_text")).button(t("trailer.do_many"))
}

fn subtitles_question(count: usize) -> Question {
    let question = Question::about_titles("subtitle.ask_one", "subtitle.ask_many", count);
    question.about(t("subtitle.ask_text")).button(t("subtitle.do_many"))
}

fn start(command: Command, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else {
        toast_problem(t("command.demo"), window, cx);
        return;
    };
    match command {
        Command::Scan(library) => {
            app.start_scan(library);
        }
        Command::ScanFolders(library, folders) => {
            app.start_folder_scan(library, folders);
        }
        Command::ScanTitles(library, items) => {
            let folders = folders_of(library, &items, cx);
            // None of them would mean the whole library.
            if !folders.is_empty() {
                app.start_folder_scan(library, folders);
            }
        }
        Command::Retry(job) => retry(job, window, cx),
        Command::Match(library, items, options, with_files) => {
            let files = if with_files == WithFiles::Yes { Files::Write } else { Files::AppOnly };
            app.start_scrape(library, items, options, files);
        }
        Command::GetArtwork(library, items, kind) => {
            let files = ask_plainly(images_question(items.len(), false), window, cx);
            cx.spawn(async move |_| {
                if files.await.is_some() {
                    app.start_artwork(library, items, kind.map(|kind| vec![kind]));
                }
            })
            .detach();
        }
        Command::GetTrailers(library, items) => {
            let files = ask_plainly(trailers_question(items.len()), window, cx);
            cx.spawn(async move |_| files.await.map(|_| app.start_trailers(library, items))).detach();
        }
        Command::GetSubtitles(library, items) => {
            let files = ask_plainly(subtitles_question(items.len()), window, cx);
            cx.spawn(async move |_| files.await.map(|_| app.start_subtitles(library, items))).detach();
        }
        Command::UpdateRatings(library, items) => {
            let files = ratings_question(library, items.len(), cx)
                .map_or(Task::ready(Some(Files::Write)), |question| ask_plainly(question, window, cx));
            cx.spawn(async move |_| files.await.map(|files| app.start_rating_update(library, items, files))).detach();
        }
        Command::CheckVideos(library, items) => {
            app.start_video_check(library, items);
        }
        Command::WriteNfo(..)
        | Command::ReplaceNfo(..)
        | Command::Change(..)
        | Command::Trash(..)
        | Command::TrashVersion(..) => {}
        Command::NameVersions(library, movie, names) => {
            app.start_name_versions(library, movie, names);
        }
        Command::Split(library, movie, video) => {
            app.start_split(library, movie, video);
        }
        Command::Merge(library, movie, others) => {
            app.start_merge(library, movie, others);
        }
        Command::ChangeKind(library, items) => change_kind(library, items, |_, _| {}, window, cx),
        Command::RunProgram(library, items, command) => {
            app.start_command(library, items, command);
        }
        Command::Remove(items) => {
            tell_failure(app.remove_items(items), cx);
        }
        Command::Hide(items, hidden) => {
            tell_failure(app.set_hidden(items.clone(), hidden), cx);
            if hidden {
                let undo =
                    move |window: &mut Window, cx: &mut App| run(Command::Hide(items.clone(), false), window, cx);
                toast_with_undo(t("bulk.hidden"), undo, window, cx);
            }
        }
    }
}

/// The folders that `items` lie in, each once. An artist has those of the albums.
fn folders_of(library: LibraryId, items: &[ItemRef], cx: &App) -> Vec<ScanFolder> {
    let data = LibraryData::global(cx);
    let (Some(library), Some(shelf)) = (data.library(library), data.shelf(library)) else { return Vec::new() };
    let items: HashSet<ItemRef> = items.iter().copied().collect();
    let homes: HashSet<_> = shelf
        .titles
        .iter()
        .filter(|title| {
            let artist = title.artist().map(|(id, _)| ItemRef::Artist(id));
            items.contains(&title.item()) || artist.is_some_and(|artist| items.contains(&artist))
        })
        .map(|title| (title.home().root, &title.home().folder))
        .collect();
    let folder = |(root, folder): (RootId, &PathBuf)| {
        let root = library.roots.iter().find(|known| known.id == root)?;
        let is_loose = folder.as_os_str().is_empty();
        Some(ScanFolder { path: if is_loose { root.path.clone() } else { root.path.join(folder) }, is_loose })
    };
    homes.into_iter().filter_map(folder).collect()
}

/// The other kind that `items` can be made: when all are movies or all are series, in a library that has both.
pub fn other_kind(library: LibraryId, items: &[ItemRef], cx: &App) -> Option<LibraryKind> {
    let is_mixed = LibraryData::global(cx).library(library).is_some_and(|library| library.kind == LibraryKind::Mixed);
    match items.first().filter(|_| is_mixed)? {
        ItemRef::Movie(_) if items.iter().all(|item| matches!(item, ItemRef::Movie(_))) => Some(LibraryKind::Tv),
        ItemRef::Show(_) if items.iter().all(|item| matches!(item, ItemRef::Show(_))) => Some(LibraryKind::Movies),
        _ => None,
    }
}

/// Makes series of movies or movies of series, after a question that says for which folders. `then`: once it has started.
pub fn change_kind(
    library: LibraryId,
    items: Vec<ItemRef>,
    then: impl Fn(&mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) {
    let (Some(app), Some(kind)) = (Backend::app(cx), other_kind(library, &items, cx)) else { return };
    let preview = app.preview_kind_change(library, items.clone());
    let question = move |change: KindChange, window: &mut Window, cx: &mut App| {
        let (one, many, button) = match kind {
            LibraryKind::Movies => ("kind.movie_one", "kind.movie_many", "kind.movie_do"),
            _ => ("kind.series_one", "kind.series_many", "kind.series_do"),
        };
        let folders: Vec<String> = change.folders.iter().map(|folder| folder.display().to_string()).collect();
        let title = match &folders[..] {
            [] => return toast_problem(t("kind.no_folder"), window, cx),
            [folder] => tr(one, &[("folder", folder)]),
            folders => tr(many, &[("folders", &folders.join(", "))]),
        };
        let text = if change.titles == 1 { "kind.text_one" } else { "kind.text" };
        let text = tr(text, &[("n", &number(change.titles))]);
        let on_confirm = move |window: &mut Window, cx: &mut App| {
            app.start_kind_change(library, items.clone());
            then(window, cx);
        };
        confirm(title, text, t(button), true, on_confirm, window, cx);
    };
    after(cx.background_spawn(async move { Some(preview.await) }), question, window, cx);
}

/// For work whose result shows by itself.
fn tell_failure(work: Reply<()>, cx: &App) {
    cx.spawn(async move |cx| {
        if let Err(error) = work.await {
            cx.update(|cx| problem_anywhere(error_text(&error), cx));
        }
    })
    .detach();
}

/// Gets new ratings of all titles of a library that are identified.
pub fn update_ratings(library: LibraryId, window: &mut Window, cx: &mut App) {
    let shelf = LibraryData::global(cx).shelf(library);
    let known =
        shelf.iter().flat_map(|shelf| shelf.titles.iter()).filter(|title| title.is_listed() && !title.has(Gap::Match));
    run_if_possible(Command::UpdateRatings(library, known.map(Title::item).collect()), library, window, cx);
}

/// Looks for videos of a library whose end is missing.
pub fn check_videos(library: LibraryId, window: &mut Window, cx: &mut App) {
    run_if_possible(Command::CheckVideos(library, None), library, window, cx);
}

fn run_if_possible(command: Command, library: LibraryId, window: &mut Window, cx: &mut App) {
    match obstacle(&command, library, cx) {
        Some(reason) => toast_problem(reason, window, cx),
        None => run(command, window, cx),
    }
}

/// Runs exactly this preview; only the rename page calls it, with the preview on screen. `None` in demo mode.
pub fn start_rename(library: LibraryId, plan: RenamePlan, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.start_rename(library, plan))
}

pub fn undo_rename(run: RenameRunId, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.undo_rename(run))
}

/// Looks for new files in all libraries, unless the user does not want it.
pub fn scan_at_start(cx: &App) {
    if let Some(app) = Backend::app(cx).filter(|_| cx.global::<SettingsModel>().0.scan.at_start) {
        for library in LibraryData::global(cx).libraries() {
            app.start_scan(library.id);
        }
    }
}

/// Goes on with matching music where the last run of the app stopped.
pub fn resume_matches(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        tell_failure(app.resume_matches(), cx);
    }
}

/// From now on libraries are scanned when their folders change, and in the interval of the settings.
pub fn scan_by_itself(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        let libraries = LibraryData::global(cx).libraries().iter();
        let last = libraries.filter_map(|library| Some((library.id, Looks::last_scan(library.id, cx)?)));
        app.scan_by_itself(last.collect(), Patience::default());
    }
}

/// From now on the media servers of the settings hear of changed files.
pub fn refresh_servers(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.refresh_servers(SERVER_PAUSE);
    }
}

/// From now on the offline library of the settings follows the library.
pub fn keep_offline_library(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.keep_offline_library(OFFLINE_QUIET, OFFLINE_PAUSE);
    }
}

/// Makes the weekly backup later, if it is due.
pub fn back_up_weekly(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.back_up_weekly(BACKUP_QUIET);
    }
}

/// Leaves an interrupted rename as it is.
pub fn keep_rename(run: RenameRunId, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        let work = app.keep_rename(run);
        cx.spawn(async move |cx| {
            let text = match work.await {
                Ok(missing) if missing.is_empty() => return,
                Ok(missing) => tr("rename.kept_missing", &[("names", &missing.join("; "))]),
                Err(error) => error_text(&error),
            };
            cx.update(|cx| problem_anywhere(text, cx));
        })
        .detach();
    }
}

/// Whether the user wants to have these episodes.
pub fn set_not_collecting(episodes: Vec<EpisodeId>, not_collecting: bool, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        tell_failure(app.set_not_collecting(episodes, not_collecting), cx);
    }
}

pub fn cancel_job(job: JobId, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.cancel_job(job);
    }
}

/// Forgets jobs that ended, with their errors.
pub fn dismiss_jobs(jobs: &[JobId], cx: &mut App) {
    if let Some(app) = Backend::app(cx) {
        for job in jobs {
            app.dismiss_job(*job);
        }
        show_jobs(cx);
    } else {
        LibraryData::update(cx, |data| data.forget_jobs(jobs));
    }
}
