//! Renames of movies whose versions lie in several folders, because the user merged them.
#![allow(clippy::unwrap_used, clippy::assert_is_empty, reason = "helper functions of tests")]

mod common;

use common::{conflicts, file, movie, rename_movies};
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::movies::Movie;
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::ConflictReason;

/// `kept` lie in `folder`, the movie's own; `merged` are whole paths. Videos have their label.
fn heat(folder: &str, kept: &[(&str, &str)], merged: &[(&str, &str)]) -> Movie {
    let mut heat = movie(1, "Heat", 1995, folder, &kept.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    heat.files.extend(merged.iter().map(|(path, _)| file("", path, LibraryKind::Movies)));
    for (file, (_, label)) in heat.files.iter_mut().zip(kept.iter().chain(merged)) {
        if file.path.ends_with("BDMV") {
            file.role = FileRole::Video;
        }
        file.version = Some((*label).to_owned()).filter(|label| !label.is_empty());
    }
    heat
}

fn renamed(heat: &Movie, others: &[&str]) -> (Vec<String>, Vec<(String, ConflictReason)>, Vec<String>) {
    let (plan, disk) = rename_movies(std::slice::from_ref(heat), &RenameTemplates::default(), others);
    let mut stays: Vec<_> =
        plan.items.iter().flat_map(|item| &item.stays).map(|path| path.to_str().unwrap().to_owned()).collect();
    stays.sort();
    (disk.files(), conflicts(&plan), stays)
}

#[test]
fn a_movie_moves_into_the_folder_of_its_own_other_version() {
    let heat = heat(
        "heat.1995.1080p.x264",
        &[("heat.mkv", "1080p"), ("poster.jpg", ""), ("movie.nfo", "")],
        &[("Heat (1995)/Heat (1995) - 4K.mkv", "4K"), ("Heat (1995)/poster.jpg", ""), ("Heat (1995)/movie.nfo", "")],
    );
    let (files, conflicts, stays) = renamed(&heat, &[]);
    assert_eq!(conflicts, []);
    // What the other one had in the way takes the place that got free.
    let expected = [
        "Heat (1995)/Heat (1995) - 1080p.mkv",
        "Heat (1995)/Heat (1995) - 4K.mkv",
        "Heat (1995)/movie.nfo",
        "Heat (1995)/poster.jpg",
        "heat.1995.1080p.x264/movie.nfo",
        "heat.1995.1080p.x264/poster.jpg",
    ];
    assert_eq!((files, stays), (expected.map(str::to_owned).to_vec(), Vec::new()));

    // Another movie in that folder still is in the way.
    let (_, conflicts, _) = renamed(&heat, &["Heat (1995)/Up.mkv"]);
    assert_eq!(conflicts, [("Heat (1995)".to_owned(), ConflictReason::TargetExists)]);
}

#[test]
fn subtitles_of_the_other_version_get_its_name_and_its_nfo_stays() {
    let heat = heat(
        "Heat",
        &[("heat.mkv", "1080p"), ("Subs/English.srt", ""), ("poster.jpg", "")],
        &[
            ("Second/x.mkv", "4K"),
            ("Second/x.nfo", ""),
            ("Second/Subs/English.srt", ""),
            ("Second/poster.jpg", ""),
            ("Second/fanart.jpg", ""),
        ],
    );
    let (files, conflicts, stays) = renamed(&heat, &[]);
    assert_eq!(conflicts, []);
    assert_eq!(stays, ["Second/poster.jpg", "Second/x.nfo"]);
    let expected = [
        "Heat (1995)/fanart.jpg",
        "Heat (1995)/Heat (1995) - 1080p.mkv",
        "Heat (1995)/Heat (1995) - 4K.mkv",
        "Heat (1995)/poster.jpg",
        "Heat (1995)/Subs/English.srt",
        "Heat (1995)/Subs/Heat (1995) - 4K.English.srt",
        "Second/poster.jpg",
        "Second/x.nfo",
    ];
    assert_eq!(files, expected);
}

#[test]
fn what_stayed_behind_is_no_conflict_later() {
    let heat = heat("Heat", &[("heat.mkv", "")], &[("Second/poster.jpg", ""), ("Second/movie.nfo", "")]);
    let (files, conflicts, stays) = renamed(&heat, &[]);
    assert_eq!(conflicts, []);
    assert_eq!(files, ["Heat (1995)/Heat (1995).mkv", "Second/movie.nfo", "Second/poster.jpg"]);
    assert_eq!(stays, ["Second/movie.nfo", "Second/poster.jpg"]);
}

#[test]
fn discs_and_files_do_not_come_together() {
    let disc = |name| (name, "BD");
    let kept_file = heat("heat", &[("heat.mkv", "1080p")], &[disc("Heat BD/BDMV"), ("Heat BD/poster.jpg", "")]);
    let (files, conflicts, stays) = renamed(&kept_file, &[]);
    assert_eq!(conflicts, []);
    assert_eq!(files, ["Heat (1995)/Heat (1995) - 1080p.mkv", "Heat BD/BDMV", "Heat BD/poster.jpg"]);
    assert_eq!(stays, ["Heat BD/BDMV", "Heat BD/poster.jpg"]);

    let kept_disc = heat("Heat BD", &[disc("BDMV")], &[("heat/heat.mkv", "1080p")]);
    let (files, conflicts, stays) = renamed(&kept_disc, &[]);
    assert_eq!(conflicts, []);
    assert_eq!(files, ["Heat (1995)/BDMV", "heat/heat.mkv"]);
    assert_eq!(stays, ["heat/heat.mkv"]);
}

#[test]
fn a_kept_movie_directly_in_the_library_folder_has_versions_elsewhere_too() {
    let mut heat =
        heat("", &[("heat.mkv", "1080p"), ("heat.nfo", "")], &[("Second/x.mkv", "4K"), ("Second/x.nfo", "")]);
    heat.layout = mm_domain::movies::MovieLayout::SharedFolder;
    let (files, conflicts, stays) = renamed(&heat, &["Up.mkv"]);
    assert_eq!(conflicts, []);
    assert_eq!(
        files,
        [
            "Heat (1995)/Heat (1995) - 1080p.mkv",
            "Heat (1995)/Heat (1995) - 1080p.nfo",
            "Heat (1995)/Heat (1995) - 4K.mkv",
            "Second/x.nfo",
            "Up.mkv"
        ]
    );
    assert_eq!(stays, ["Second/x.nfo"]);
}
