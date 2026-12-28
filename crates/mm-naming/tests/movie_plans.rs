#![allow(clippy::unwrap_used, clippy::assert_is_empty, reason = "helper functions of tests")]

mod common;

use common::{conflicts, file, movie, plan_for, rename_movies};
use mm_domain::ids::{ItemRef, MovieId};
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::profile::RenameTemplates;
use mm_domain::release::Edition;
use mm_domain::rename::{ConflictReason, RenameOperation};

fn default() -> RenameTemplates {
    RenameTemplates::default()
}

fn templates(folder: &str, file: &str) -> RenameTemplates {
    RenameTemplates { movie_folder: folder.to_owned(), movie_file: file.to_owned(), ..default() }
}

/// The movie after its rename, as the next scan would find it.
fn moved(movie: &Movie, folder: &str, files: &[&str]) -> Movie {
    let mut moved = movie.clone();
    moved.folder = folder.into();
    moved.files = files.iter().map(|name| file(folder, name, LibraryKind::Movies)).collect();
    moved
}

#[test]
fn everything_that_belongs_to_a_movie_moves_with_it() {
    let heat = movie(
        1,
        "Heat",
        1995,
        "heat.1995.dvdrip",
        &[
            "Heat.1995.mkv",
            "heat.1995.nfo",
            "Heat.1995-poster.jpg",
            "poster.jpg",
            "extrafanart/fanart1.jpg",
            "Heat.1995.de.forced.srt",
            "Heat.1995.ger.srt",
            "Subs/Heat.1995.en.sdh.srt",
            "Heat.1995-trailer.mp4",
            "Extras/Heat.1995 interview.mkv",
            "theme.mp3",
        ],
    );
    let (plan, disk) = rename_movies(std::slice::from_ref(&heat), &default(), &["heat.1995.dvdrip/unknown.txt"]);
    assert_eq!(conflicts(&plan), []);
    let expected = [
        "Extras/Heat.1995 interview.mkv",
        "extrafanart/fanart1.jpg",
        "Heat (1995)-poster.jpg",
        "Heat (1995)-trailer.mp4",
        "Heat (1995).de.forced.srt",
        "Heat (1995).ger.srt",
        "Heat (1995).mkv",
        "Heat (1995).nfo",
        "poster.jpg",
        "Subs/Heat (1995).en.sdh.srt",
        "theme.mp3",
    ];
    let mut paths: Vec<String> = expected.iter().map(|name| format!("Heat (1995)/{name}")).collect();
    let after = moved(&heat, "Heat (1995)", &expected);
    paths.push("Heat (1995)/unknown.txt".to_owned());
    paths.sort_by_key(|path| path.to_lowercase());
    assert_eq!(disk.files(), paths);

    assert_eq!(plan_for(&[after], &default(), &[]).items, [], "a second rename has nothing to do");
}

#[test]
fn versions_stay_apart_and_keep_their_own_files() {
    let mut heat = movie(
        1,
        "Heat",
        1995,
        "Heat",
        &["Heat.mkv", "Heat.nfo", "Heat - 4K.mkv", "Heat - 4K.nfo", "Heat - 4K.de.srt", "poster.jpg"],
    );
    heat.files[0].version = Some("1080p".to_owned());
    heat.files[2].version = Some("4K".to_owned());
    let (plan, disk) = rename_movies(&[heat], &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(
        disk.files(),
        [
            "Heat (1995)/Heat (1995) - 1080p.mkv",
            "Heat (1995)/Heat (1995) - 1080p.nfo",
            "Heat (1995)/Heat (1995) - 4K.de.srt",
            "Heat (1995)/Heat (1995) - 4K.mkv",
            "Heat (1995)/Heat (1995) - 4K.nfo",
            "Heat (1995)/poster.jpg",
        ]
    );
}

#[test]
fn versions_without_a_difference_are_a_conflict() {
    let heat = movie(1, "Heat", 1995, "Heat", &["a.mkv", "b.mkv"]);
    let plan = plan_for(&[heat], &default(), &[]);
    assert_eq!(conflicts(&plan), [("Heat (1995)/Heat (1995).mkv".to_owned(), ConflictReason::DuplicateTarget)]);
}

#[test]
fn versions_that_swap_names_take_a_detour() {
    let mut heat = movie(
        1,
        "Heat",
        1995,
        "Heat (1995)",
        &["Heat (1995) - 1080p.mkv", "Heat (1995) - 4K.mkv", "Heat (1995) - 1080p.nfo", "Heat (1995) - 4K.nfo"],
    );
    heat.files[0].version = Some("4K".to_owned());
    heat.files[1].version = Some("1080p".to_owned());
    let (plan, disk) = rename_movies(&[heat], &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(plan.items[0].operations.len(), 6, "{:?}", plan.items[0].operations);
    assert_eq!(disk.files().len(), 4);
}

#[test]
fn parts_keep_their_number_and_share_the_other_files() {
    let mut boat = movie(
        1,
        "Das Boot",
        1981,
        "boot",
        &["Das Boot CD1.avi", "Das Boot CD2.avi", "Das Boot CD2.srt", "Das Boot.nfo", "Das Boot-poster.jpg"],
    );
    boat.files[0].part = Some(1);
    boat.files[1].part = Some(2);
    let (_, disk) = rename_movies(&[boat], &default(), &[]);
    assert_eq!(
        disk.files(),
        [
            "Das Boot (1981)/Das Boot (1981) cd1.avi",
            "Das Boot (1981)/Das Boot (1981) cd2.avi",
            "Das Boot (1981)/Das Boot (1981) cd2.srt",
            "Das Boot (1981)/Das Boot (1981)-poster.jpg",
            "Das Boot (1981)/Das Boot (1981).nfo",
        ]
    );
}

#[test]
fn parts_in_folders_of_their_own_come_together() {
    let mut film = movie(1, "Braveheart", 1995, "", &["Braveheart DVD1/x.avi", "Braveheart DVD2/x.avi"]);
    film.files[0].part = Some(1);
    film.files[1].part = Some(2);
    let (_, disk) = rename_movies(&[film], &default(), &[]);
    assert_eq!(
        disk.files(),
        ["Braveheart (1995)/Braveheart (1995) cd1.avi", "Braveheart (1995)/Braveheart (1995) cd2.avi"]
    );
    assert_eq!(disk.folders(), ["Braveheart (1995)"]);
}

#[test]
fn a_disc_folder_is_never_touched_inside() {
    let mut dune = movie(1, "Dune", 1984, "dune_dvd", &["VIDEO_TS/VTS_01_1.VOB", "movie.nfo", "poster.jpg"]);
    dune.layout = MovieLayout::DvdFolder;
    let (plan, disk) = rename_movies(&[dune], &default(), &["dune_dvd/VIDEO_TS/VTS_01_2.VOB"]);
    assert_eq!(plan.items[0].operations, [RenameOperation::Move { from: "dune_dvd".into(), to: "Dune (1984)".into() }]);
    assert_eq!(disk.files().len(), 4);

    let mut in_root = movie(1, "Dune", 1984, "", &["BDMV/STREAM/00001.m2ts"]);
    in_root.layout = MovieLayout::BlurayFolder;
    let (_, disk) = rename_movies(&[in_root], &default(), &["BDMV/index.bdmv", "other.mkv"]);
    assert_eq!(disk.files(), ["Dune (1984)/BDMV/index.bdmv", "Dune (1984)/BDMV/STREAM/00001.m2ts", "other.mkv"]);
}

#[test]
fn movies_of_a_shared_folder_get_folders_of_their_own() {
    let mut alien = movie(1, "Alien", 1979, "SciFi", &["Alien.mkv", "Alien-poster.jpg"]);
    let mut aliens = movie(2, "Aliens", 1986, "SciFi", &["Aliens.mkv", "Aliens.srt"]);
    alien.layout = MovieLayout::SharedFolder;
    aliens.layout = MovieLayout::SharedFolder;
    let movies = [alien, aliens];
    let (plan, disk) = rename_movies(&movies, &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(
        disk.files(),
        [
            "SciFi/Alien (1979)/Alien (1979)-poster.jpg",
            "SciFi/Alien (1979)/Alien (1979).mkv",
            "SciFi/Aliens (1986)/Aliens (1986).mkv",
            "SciFi/Aliens (1986)/Aliens (1986).srt",
        ]
    );
    let (_, disk) = rename_movies(&movies, &templates("${title}", "${title}"), &[]);
    assert_eq!(disk.folders(), ["Alien", "Aliens"], "the empty folder is gone");

    let (_, disk) = rename_movies(&movies, &templates("", &default().movie_file), &[]);
    assert_eq!(disk.folders(), ["SciFi"], "an empty folder template leaves them where they are");
}

#[test]
fn an_empty_file_template_keeps_the_file_names() {
    let heat = movie(1, "Heat", 1995, "x", &["heat.mkv", "heat.srt"]);
    let (_, disk) = rename_movies(&[heat], &templates("${title}", ""), &[]);
    assert_eq!(disk.files(), ["Heat/heat.mkv", "Heat/heat.srt"]);
}

#[test]
fn folders_can_move_into_and_out_of_themselves() {
    let nested = templates("${title}/${title} (${year})", "${title}");
    let (plan, disk) = rename_movies(&[movie(1, "Heat", 1995, "Heat", &["Heat.mkv"])], &nested, &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["Heat/Heat (1995)/Heat.mkv"]);

    let (plan, disk) =
        rename_movies(&[movie(1, "Heat", 1995, "Heat/sub/x", &["Heat.mkv"])], &templates("${title}", "${title}"), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!((disk.files(), disk.folders()), (vec!["Heat/Heat.mkv".to_owned()], vec!["Heat".to_owned()]));
}

#[test]
fn a_movie_folder_inside_another_one_is_left_alone() {
    let outer = movie(1, "Alien", 1979, "alien", &["alien.mkv"]);
    let inner = movie(2, "Aliens", 1986, "alien/second", &["aliens.mkv"]);
    let (plan, disk) = rename_movies(&[outer, inner], &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["Alien (1979)/Alien (1979).mkv", "alien/Aliens (1986)/Aliens (1986).mkv"]);
}

#[test]
fn a_changed_case_is_one_plain_move() {
    let heat = movie(1, "Heat", 1995, "heat (1995)", &["heat (1995).mkv"]);
    let (plan, disk) = rename_movies(&[heat], &default(), &[]);
    assert_eq!(
        plan.items[0].operations,
        [
            RenameOperation::Move { from: "heat (1995)".into(), to: "Heat (1995)".into() },
            RenameOperation::Move {
                from: "Heat (1995)/heat (1995).mkv".into(),
                to: "Heat (1995)/Heat (1995).mkv".into()
            },
        ]
    );
    assert_eq!(disk.files(), ["Heat (1995)/Heat (1995).mkv"]);
}

#[test]
fn another_unicode_form_is_the_same_name() {
    let title = "Mu\u{308}nchen";
    let folder = format!("{title} (2005)");
    let munich = movie(1, title, 2005, &folder, &[&format!("{folder}.mkv"), &format!("{folder}.nfo")]);
    assert_eq!(plan_for(&[munich], &default(), &[]).items, []);
}

#[test]
fn an_existing_target_stops_only_that_movie() {
    let heat = movie(1, "Heat", 1995, "a", &["a.mkv"]);
    let alien = movie(2, "Alien", 1979, "b", &["b.mkv"]);
    let (plan, disk) = rename_movies(&[heat, alien], &default(), &["HEAT (1995)/other.mkv"]);
    assert_eq!(conflicts(&plan), [("Heat (1995)".to_owned(), ConflictReason::TargetExists)]);
    assert!(!plan.items.iter().find(|item| !item.conflicts.is_empty()).unwrap().operations.is_empty());
    assert_eq!(disk.files(), ["a/a.mkv", "Alien (1979)/Alien (1979).mkv", "HEAT (1995)/other.mkv"]);

    let heat = movie(1, "Heat", 1995, "Heat (1995)", &["x.mkv"]);
    let plan = plan_for(&[heat], &default(), &["Heat (1995)/heat (1995).MKV"]);
    assert_eq!(conflicts(&plan), [("Heat (1995)/Heat (1995).mkv".to_owned(), ConflictReason::TargetExists)]);
}

#[test]
fn two_movies_with_the_same_target_are_both_flagged() {
    let copies = [movie(1, "Heat", 1995, "a", &["a.mkv"]), movie(2, "HEAT", 1995, "b", &["b.avi"])];
    let plan = plan_for(&copies, &default(), &[]);
    assert_eq!(
        conflicts(&plan),
        [
            ("Heat (1995)".to_owned(), ConflictReason::DuplicateTarget),
            ("HEAT (1995)".to_owned(), ConflictReason::DuplicateTarget)
        ]
    );
}

#[test]
fn movies_can_take_over_the_folder_of_another_one() {
    let first = movie(1, "B", 2000, "A (2000)", &["A (2000).mkv"]);
    let second = movie(2, "C", 2000, "B (2000)", &["B (2000).mkv"]);
    let (plan, disk) = rename_movies(&[first.clone(), second.clone()], &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["B (2000)/B (2000).mkv", "C (2000)/C (2000).mkv"]);

    // The second one cannot leave, so the first cannot take its place.
    let plan = plan_for(&[first, second], &default(), &["C (2000)/c.mkv"]);
    assert_eq!(conflicts(&plan).len(), 2);
    assert!(conflicts(&plan).iter().all(|(_, reason)| *reason == ConflictReason::TargetExists));
}

#[test]
fn movies_that_swap_folders_are_renamed_together() {
    let movies = [
        movie(1, "B", 2000, "A (2000)", &["A (2000).mkv"]),
        movie(2, "C", 2000, "B (2000)", &["B (2000).avi"]),
        movie(3, "A", 2000, "C (2000)", &["C (2000).mp4"]),
    ];
    let (plan, disk) = rename_movies(&movies, &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!((plan.items.len(), plan.items[0].also.len()), (1, 2));
    assert_eq!(disk.files(), ["A (2000)/A (2000).mp4", "B (2000)/B (2000).mkv", "C (2000)/C (2000).avi"]);
}

#[test]
fn a_missing_video_stops_the_rename_but_missing_artwork_does_not() {
    let mut heat = movie(1, "Heat", 1995, "a", &["a.mkv", "a-poster.jpg"]);
    heat.files[1].missing = true;
    let (plan, disk) = rename_movies(std::slice::from_ref(&heat), &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["Heat (1995)/Heat (1995).mkv"]);
    heat.files[0].missing = true;
    let plan = plan_for(&[heat], &default(), &[]);
    assert_eq!(conflicts(&plan), [("a/a.mkv".to_owned(), ConflictReason::SourceMissing)]);
}

#[test]
fn hostile_titles_stay_inside_the_root() {
    let titles = ["../x", "/etc/passwd", "..\\..\\x", "a/../../b", "..", "~/x", "C:\\x", "\0", "con", "a\n/b"];
    for title in titles {
        let mut film = movie(1, title, 2000, "old", &["old.mkv", "old.nfo"]);
        film.edition = Some(Edition::Other("../../y".to_owned()));
        film.user.note = Some("../..".to_owned());
        for folder in ["${title}", "../${title}/${note}", "/${title[0]}/${edition}"] {
            let plan = plan_for(std::slice::from_ref(&film), &templates(folder, "${title}${edition}"), &[]);
            for item in &plan.items {
                for operation in &item.operations {
                    let RenameOperation::Move { to, .. } = operation else { continue };
                    let is_inside = to.components().all(|part| matches!(part, std::path::Component::Normal(_)));
                    assert!(is_inside && !to.as_os_str().is_empty(), "{title:?} in {folder}: {to:?}");
                }
            }
        }
    }
    let plan = plan_for(&[movie(1, "..", 2000, "old", &["old.mkv"])], &templates("${title}", "${title}"), &[]);
    assert_eq!(conflicts(&plan), [("old".to_owned(), ConflictReason::EmptyName)]);
}

#[test]
fn paths_that_are_too_long_or_leave_the_root_are_flagged() {
    let long = "ü".repeat(200);
    let deep = templates("${title}/${title}/${title}/${title}", "${title}");
    let plan = plan_for(&[movie(1, &long, 2000, "old", &["old.mkv"])], &deep, &[]);
    assert!(conflicts(&plan).iter().all(|(_, reason)| *reason == ConflictReason::PathTooLong));
    assert!(!conflicts(&plan).is_empty());

    let plan = plan_for(&[movie(1, "Heat", 1995, "../elsewhere", &["old.mkv"])], &default(), &[]);
    assert!(conflicts(&plan).iter().all(|(_, reason)| *reason == ConflictReason::OutsideRoot));
    assert!(!conflicts(&plan).is_empty());
}

#[test]
fn the_parent_token_keeps_the_folders_above() {
    let heat = movie(1, "Heat", 1995, "Action/Crime/heat", &["heat.mkv"]);
    let plan = rename_movies(&[heat], &templates("${parent}/${title}", "${title}"), &[]);
    assert_eq!(plan.1.files(), ["Action/Crime/Heat/Heat.mkv"]);
    assert_eq!(plan.0.items[0].item, ItemRef::Movie(MovieId(1)));
}

/// A new order of thousands of names must not take the plan forever.
#[test]
fn long_chains_are_resolved() {
    let movies: Vec<Movie> = (0..400)
        .map(|number| {
            let folder = format!("F{number:04} (2000)");
            movie(number, &format!("F{:04}", number + 1), 2000, &folder, &["x.mkv"])
        })
        .collect();
    let (plan, disk) = rename_movies(&movies, &default(), &[]);
    assert_eq!((conflicts(&plan).len(), disk.files().len()), (0, 400));
}

/// The folder gets its new case once, after all moves in it, and looking for it does not take the plan forever.
#[test]
fn a_folder_of_thousands_of_movies_changes_its_case_last() {
    let movies: Vec<Movie> = (0..5000)
        .map(|number| movie(number, &format!("M{number}"), 2001, &format!("crime/m{number}.x"), &["a.mkv", "b.nfo"]))
        .collect();
    let plan = plan_for(&movies, &templates("Crime/${title}", "${title}"), &[]);
    let mut operations = plan.items.iter().flat_map(|item| &item.operations).rev();
    let last = RenameOperation::Move { from: "crime".into(), to: "Crime".into() };
    assert_eq!(operations.next(), Some(&last));
    assert!(operations.all(|operation| !format!("{operation:?}").contains("Crime")));
}
