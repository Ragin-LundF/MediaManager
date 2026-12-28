#![allow(clippy::unwrap_used, reason = "helper functions of tests")]

mod common;

use common::{conflicts, episode, rename_show, season, show};
use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{ConflictReason, RenameOperation};
use mm_domain::tv::{Episode, EpisodeNumber, EpisodeOrder, Show};

fn default() -> RenameTemplates {
    RenameTemplates::default()
}

fn dark(folder: &str) -> Show {
    show("Dark", 2017, folder, &["tvshow.nfo", "poster.jpg"])
}

#[test]
fn a_show_moves_with_seasons_and_episodes() {
    let show = dark("dark");
    let seasons = [
        season(&show, 0, &["season-specials-poster.jpg"]),
        season(&show, 1, &["season01-poster.jpg", "Staffel 1/poster.jpg", "Staffel 1/season.nfo"]),
    ];
    let episodes = [
        episode(&show, 1, 1, "Secrets", &["Staffel 1/dark.s01e01.mkv", "Staffel 1/dark.s01e01.nfo"]),
        episode(&show, 1, 2, "Lies", &["Staffel 1/dark.s01e02.mkv", "Staffel 1/dark.s01e02-thumb.jpg"]),
        episode(&show, 0, 1, "Making of", &["making.of.mkv", "making.of.de.forced.srt"]),
    ];
    let (plan, disk) = rename_show(&show, &seasons, &episodes, &default(), &["dark/Staffel 1/unknown.txt"]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(
        plan.items[0].operations[..2],
        [
            RenameOperation::Move { from: "dark".into(), to: "Dark (2017)".into() },
            RenameOperation::Move { from: "Dark (2017)/Staffel 1".into(), to: "Dark (2017)/Season 01".into() },
        ]
    );
    assert_eq!(
        disk.files(),
        [
            "Dark (2017)/poster.jpg",
            "Dark (2017)/Season 01/Dark - S01E01 - Secrets.mkv",
            "Dark (2017)/Season 01/Dark - S01E01 - Secrets.nfo",
            "Dark (2017)/Season 01/Dark - S01E02 - Lies-thumb.jpg",
            "Dark (2017)/Season 01/Dark - S01E02 - Lies.mkv",
            "Dark (2017)/Season 01/poster.jpg",
            "Dark (2017)/Season 01/season.nfo",
            "Dark (2017)/Season 01/unknown.txt",
            "Dark (2017)/season-specials-poster.jpg",
            "Dark (2017)/season01-poster.jpg",
            "Dark (2017)/Specials/Dark - S00E01 - Making of.de.forced.srt",
            "Dark (2017)/Specials/Dark - S00E01 - Making of.mkv",
            "Dark (2017)/tvshow.nfo",
        ]
    );
}

#[test]
fn a_plan_is_the_same_every_time() {
    let show = dark("dark");
    let episodes: Vec<Episode> = (1..=8)
        .map(|season| episode(&show, season, 1, "Pilot", &[&format!("Staffel {season}/dark.s0{season}e01.mkv")]))
        .collect();
    let plan = || rename_show(&show, &[], &episodes, &default(), &[]).0;
    assert_eq!(plan(), plan(), "a rename refuses what differs from its preview");
}

#[test]
fn right_names_need_no_plan() {
    let show = dark("Dark (2017)");
    let files = ["Season 01/Dark - S01E01 - Secrets.mkv", "Season 01/Dark - S01E01 - Secrets.nfo"];
    let seasons = [season(&show, 1, &["Season 01/poster.jpg"])];
    let (plan, _) = rename_show(&show, &seasons, &[episode(&show, 1, 1, "Secrets", &files)], &default(), &[]);
    assert_eq!(plan.items, []);
}

#[test]
fn a_file_with_several_episodes_is_renamed_once() {
    let show = dark("Dark (2017)");
    let files = ["dark.s01e01e02.mkv", "dark.s01e01e02.nfo"];
    let episodes = [episode(&show, 1, 2, "Lies", &files), episode(&show, 1, 1, "Secrets", &files)];
    let (plan, disk) = rename_show(&show, &[], &episodes, &default(), &[]);
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].item, ItemRef::Episode(EpisodeId(101)));
    assert_eq!(plan.items[0].also, [ItemRef::Episode(EpisodeId(102))]);
    assert_eq!(
        disk.files()[1..3],
        [
            "Dark (2017)/Season 01/Dark - S01E01-E02 - Secrets - Lies.mkv",
            "Dark (2017)/Season 01/Dark - S01E01-E02 - Secrets - Lies.nfo",
        ]
    );
}

fn with_dvd_number(mut episode: Episode, number: u32) -> Episode {
    episode.numbers.dvd = Some(EpisodeNumber { season: 1, episode: number });
    episode
}

/// Switching to the DVD order moves episodes onto the names of others.
#[test]
fn episodes_can_take_over_the_names_of_others() {
    let mut show = dark("Dark (2017)");
    show.order = EpisodeOrder::Dvd;
    let templates = RenameTemplates { episode_file: "E${episodeNr2}".to_owned(), ..default() };
    let name = |number| format!("Season 01/E{number:02}.mkv");
    // 1 and 2 swap; 3 to 5 move up by one.
    let episodes: Vec<Episode> = [(1, 2), (2, 1), (3, 4), (4, 5), (5, 6)]
        .into_iter()
        .map(|(aired, dvd)| with_dvd_number(episode(&show, 1, aired, "", &[&name(aired)]), dvd))
        .collect();
    let (plan, disk) = rename_show(&show, &[], &episodes, &templates, &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(plan.items.len(), 4, "the swap is one item");
    let expected = [1, 2, 4, 5, 6].map(|number| format!("Dark (2017)/Season 01/E{number:02}.mkv"));
    assert_eq!(disk.files()[1..6], expected);
}

/// The names are at the same time folders that hold the files of others.
#[test]
fn files_that_swap_names_with_folders_take_a_detour() {
    let mut show = dark("Dark (2017)");
    show.order = EpisodeOrder::Dvd;
    let templates = RenameTemplates { episode_file: "E${episodeNr2}".to_owned(), ..default() };
    let episodes = [(1, "Season 01/E01.mkv/x.mkv", 2), (2, "Season 01/E02.mkv/x.mkv", 1)]
        .map(|(aired, path, dvd)| with_dvd_number(episode(&show, 1, aired, "", &[path]), dvd));
    let (plan, disk) = rename_show(&show, &[], &episodes, &templates, &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files()[1..3], ["Dark (2017)/Season 01/E01.mkv", "Dark (2017)/Season 01/E02.mkv"]);
}

#[test]
fn a_conflict_of_one_episode_leaves_the_others_alone() {
    let show = dark("Dark (2017)");
    let episodes =
        [episode(&show, 1, 1, "Secrets", &["Season 01/a.mkv"]), episode(&show, 1, 2, "Lies", &["Season 01/b.mkv"])];
    let taken = "Dark (2017)/Season 01/dark - s01e01 - secrets.mkv";
    let (plan, disk) = rename_show(&show, &[], &episodes, &default(), &[taken]);
    let target = "Dark (2017)/Season 01/Dark - S01E01 - Secrets.mkv".to_owned();
    assert_eq!(conflicts(&plan), [(target, ConflictReason::TargetExists)]);
    assert!(disk.files().contains(&"Dark (2017)/Season 01/Dark - S01E02 - Lies.mkv".to_owned()));
}

#[test]
fn episodes_of_a_show_that_cannot_move_are_not_planned() {
    let show = dark("dark");
    let episodes = [episode(&show, 1, 1, "Secrets", &["a.mkv"])];
    let (plan, _) = rename_show(&show, &[], &episodes, &default(), &["Dark (2017)/x.mkv"]);
    assert_eq!(plan.items.len(), 1);
    assert_eq!(conflicts(&plan), [("Dark (2017)".to_owned(), ConflictReason::TargetExists)]);
}

#[test]
fn two_folders_of_one_season_are_merged_file_by_file() {
    let show = dark("Dark (2017)");
    let episodes = [
        episode(&show, 1, 1, "Secrets", &["Season 1/a.mkv"]),
        episode(&show, 1, 2, "Lies", &["Season 01/b.mkv"]),
        episode(&show, 1, 3, "Past", &["S01/c.mkv"]),
    ];
    let seasons = [season(&show, 1, &["Season 1/poster.jpg"])];
    let (plan, disk) = rename_show(&show, &seasons, &episodes, &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.folders(), ["Dark (2017)", "Dark (2017)/Season 01"]);
    assert_eq!(disk.files().len(), 6);
}

#[test]
fn episodes_leave_their_release_folders_with_their_files() {
    let show = dark("Dark (2017)");
    let first = ["Dark.S01E01-GRP/grp1.mkv", "Dark.S01E01-GRP/Subs/2_German.srt", "Dark.S01E01-GRP/Subs/3_German.srt"];
    let second = ["Dark.S01E02-GRP/grp2.mkv", "Dark.S01E02-GRP/Subs/2_German.srt", "Dark.S01E02-GRP/Subs/x.idx"];
    let episodes = [episode(&show, 1, 1, "A", &first), episode(&show, 1, 2, "B", &second)];
    let (plan, disk) = rename_show(&show, &[], &episodes, &default(), &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(
        disk.files()[1..7],
        [
            "Dark (2017)/Season 01/Dark - S01E01 - A.3_German.srt",
            "Dark (2017)/Season 01/Dark - S01E01 - A.de.srt",
            "Dark (2017)/Season 01/Dark - S01E01 - A.mkv",
            "Dark (2017)/Season 01/Dark - S01E02 - B.de.srt",
            "Dark (2017)/Season 01/Dark - S01E02 - B.mkv",
            "Dark (2017)/Season 01/Dark - S01E02 - B.x.idx",
        ]
    );
    assert_eq!(disk.folders(), ["Dark (2017)", "Dark (2017)/Season 01"]);
}

#[test]
fn an_episode_without_number_keeps_name_and_place() {
    let show = dark("Dark (2017)");
    let mut unknown = episode(&show, 1, 1, "Extra", &["bonus.mkv"]);
    unknown.numbers = mm_domain::tv::EpisodeNumbers::default();
    let (plan, _) = rename_show(&show, &[], &[unknown], &default(), &[]);
    assert_eq!(plan.items, []);
}

#[test]
fn hostile_titles_stay_inside_the_root() {
    let show = show("../../x", 2000, "old", &[]);
    let episodes = [episode(&show, 1, 1, "../../../y", &["a.mkv"])];
    let (_, disk) = rename_show(&show, &[], &episodes, &default(), &[]);
    assert_eq!(disk.files(), ["x (2000)/Season 01/x - S01E01 - ......y.mkv"]);
}

/// A name that reads back as other episodes would lose some at the next scan.
#[test]
fn names_of_several_episodes_are_read_back() {
    let show = dark("Dark (2017)");
    for template in
        ["S${seasonNr2}E${episodeNr2}", "${seasonNr}x${episodeNr2}", "${showTitle} - S${seasonNr}E${episodeNr}"]
    {
        let templates = RenameTemplates { episode_file: template.to_owned(), ..default() };
        for numbers in [vec![7], vec![1, 2], vec![1, 3], vec![9, 10, 11], (1..=6).collect(), (1..=7).collect()] {
            if template.contains('x') && numbers.len() > 6 {
                continue; // Not supported by the parser.
            }
            let episodes: Vec<Episode> = numbers.iter().map(|n| episode(&show, 1, *n, "", &["old.mkv"])).collect();
            let (_, disk) = rename_show(&show, &[], &episodes, &templates, &[]);
            let files = disk.files();
            let path = files.iter().find_map(|path| path.strip_prefix("Dark (2017)/Season")).unwrap();
            let parsed = mm_parser::parse_episode("Dark (2017)", &format!("Season{path}"), &[]);
            assert_eq!((parsed.season, parsed.episodes), (Some(1), numbers), "{path}");
        }
    }
}
