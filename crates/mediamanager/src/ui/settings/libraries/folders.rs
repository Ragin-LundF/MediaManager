//! Folders: the dialog of the system, what is probably in one, and whether one lies in a library.

use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext as _, PathPromptOptions, Task};
use mm_app::{classify, names_an_episode};
use mm_domain::files::FileRole;
use mm_domain::library::{LibraryKind, LibraryRoot};

use crate::app::i18n::t;

/// How many folders are looked at to guess the kind; a guess need not read a whole drive.
const PROBES: usize = 40;

/// `None` when the user cancels.
pub fn choose_folder(cx: &App) -> Task<Option<PathBuf>> {
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("add_library.choose").into()),
    };
    let chosen = cx.prompt_for_paths(options);
    cx.background_spawn(async move { chosen.await.ok()?.ok()??.into_iter().next() })
}

/// Series have season folders, or lie in a folder that says so. The same goes for movies, which have none. Reads the disk.
pub fn guess_kind(folder: &Path) -> LibraryKind {
    const SERIES: [&str; 6] = ["series", "serien", "shows", "tv", "anime", "episodes"];
    const MOVIES: [&str; 6] = ["movie", "movies", "film", "films", "filme", "spielfilme"];
    let has_seasons = |title: &Path| subfolders(title).take(PROBES).any(|folder| is_season(&folder));
    let says_series = says(folder, &SERIES);
    let (mut has_movies, mut has_series) = (says(folder, &MOVIES), says_series);
    for title in subfolders(folder).take(PROBES) {
        if has_seasons(&title) {
            has_series = true;
        } else if holds_movie(&title) {
            // Or episodes without numbers, where the name already said series.
            has_movies |= !says_series;
        } else {
            has_series |= says(&title, &SERIES);
            has_movies |= says(&title, &MOVIES);
        }
    }
    match (has_movies, has_series) {
        (true, true) => LibraryKind::Mixed,
        (false, true) => LibraryKind::Tv,
        _ => LibraryKind::Movies,
    }
}

fn says(folder: &Path, names: &[&str]) -> bool {
    let name = folder.file_name().map_or_default(|name| name.to_string_lossy().to_lowercase());
    name.split(|character: char| !character.is_alphanumeric())
        .any(|word| names.contains(&word) || names.contains(&"serien") && word.ends_with("serien"))
}

/// Whether a video that is no episode lies right in the folder.
fn holds_movie(folder: &Path) -> bool {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().take(PROBES);
    let mut names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.any(|name| classify(&name, LibraryKind::Movies) == FileRole::Video && !names_an_episode(&name))
}

fn is_season(folder: &Path) -> bool {
    let name = folder.file_name().map_or_default(|name| name.to_string_lossy().to_lowercase());
    ["season", "staffel"].iter().any(|word| name.starts_with(word))
}

fn subfolders(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path())
}

/// Whether `folder` is one of `roots` or lies in one. Links are resolved, so that none leads outside. Reads the disk.
pub fn lies_in(folder: &Path, roots: &[LibraryRoot]) -> bool {
    let real = |path: &Path| path.canonicalize().ok();
    let Some(folder) = real(folder) else { return false };
    roots.iter().filter_map(|root| real(&root.path)).any(|root| folder.starts_with(root))
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::RootId;

    use super::*;

    #[test]
    fn the_kind_is_guessed_from_name_or_season_folders() {
        let temp = tempfile::tempdir().unwrap();
        let folder = |path: &str| {
            let folder = temp.path().join(path);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        folder("Archive/Tidewater/Staffel 1");
        folder("Films/Halogen (2016)/Extras");
        assert_eq!(guess_kind(&temp.path().join("Archive")), LibraryKind::Tv);
        assert_eq!(guess_kind(&temp.path().join("Films")), LibraryKind::Movies);
        assert_eq!(guess_kind(&folder("Kinderserien")), LibraryKind::Tv);
        assert_eq!(guess_kind(&folder("Kids TV")), LibraryKind::Tv);
        assert_eq!(guess_kind(&folder("Atvidaberg")), LibraryKind::Movies);

        folder("video/movie/Comedy");
        folder("video/TV show/Shows");
        assert_eq!(guess_kind(&temp.path().join("video")), LibraryKind::Mixed);
        let film = folder("Archive/The TV Set (2006)");
        std::fs::write(film.join("The TV Set.mkv"), "").unwrap();
        assert_eq!(guess_kind(&temp.path().join("Archive")), LibraryKind::Mixed);
        let (episode, film) = (folder("Flat/Tidewater"), folder("Films/The TV Set (2006)"));
        std::fs::write(episode.join("Tidewater S01E01.mkv"), "").unwrap();
        std::fs::write(film.join("The TV Set.mkv"), "").unwrap();
        folder("Flat/Moss Hollow/Season 1");
        assert_eq!(guess_kind(&temp.path().join("Flat")), LibraryKind::Tv);
        assert_eq!(guess_kind(&temp.path().join("Films")), LibraryKind::Movies);
    }

    #[test]
    fn a_link_out_of_the_library_is_outside() {
        let temp = tempfile::tempdir().unwrap();
        let (films, other) = (temp.path().join("Films"), temp.path().join("Films 2"));
        std::fs::create_dir_all(films.join("Sets")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, films.join("Link")).unwrap();
        let roots = [LibraryRoot { id: RootId(1), path: films.clone() }];
        assert!(lies_in(&films.join("Sets"), &roots) && lies_in(&films, &roots));
        assert!(!lies_in(&other, &roots), "the same start of the name is not enough");
        assert!(!lies_in(&films.join("Link"), &roots));
        assert!(!lies_in(&films.join("Gone"), &roots));
    }
}
