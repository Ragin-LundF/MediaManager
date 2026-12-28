//! Shapes of show folders, most of them from tinyMediaManager's `testtvshows`.

mod common;

use std::path::Path;

use common::{Library, role, show, videos};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_scan::{RootScan, ShowGroup};

fn scan(files: &[&str]) -> RootScan {
    Library::new(LibraryKind::Tv, files).scan(&[])
}

/// Season and numbers of every episode with the number of its files.
fn episodes(show: &ShowGroup) -> Vec<(Option<u32>, &[u32], usize)> {
    let episodes = show.episodes.iter();
    episodes.map(|episode| (episode.parsed.season, episode.parsed.episodes.as_slice(), episode.files.len())).collect()
}

#[test]
fn files_go_to_their_show_season_or_episode() {
    let scan = scan(&[
        "Dark (2017)/tvshow.nfo",
        "Dark (2017)/poster.jpg",
        "Dark (2017)/theme.mp3",
        "Dark (2017)/season01-poster.jpg",
        "Dark (2017)/Season 1/folder.jpg",
        "Dark (2017)/Season 1/Dark.S01E01.mkv",
        "Dark (2017)/Season 1/Dark.S01E01.nfo",
        "Dark (2017)/Season 1/Dark.S01E01.jpg",
        "Dark (2017)/Season 1/Dark.S01E01-trailer.mkv",
        "Dark (2017)/Season 1/Dark.S01E02.mkv",
        "Dark (2017)/Season 1/Subs/Dark.S01E02/2_German.srt",
        "Dark (2017)/Specials/Dark.S00E01.mkv",
        "Dark (2017)/extras/making of.mkv",
    ]);
    let show = show(&scan, "Dark (2017)");
    assert_eq!((show.parsed.title.as_str(), show.parsed.year), ("Dark", Some(2017)));
    assert_eq!(episodes(show), [(Some(1), &[1][..], 4), (Some(1), &[2], 2), (Some(0), &[1], 1)]);
    let still = role(&show.episodes[0].files, "Dark (2017)/Season 1/Dark.S01E01.jpg");
    assert_eq!(still, &FileRole::Artwork(ArtworkKind::Thumb));
    let [season] = &show.seasons[..] else { panic!("{:?}", show.seasons) };
    assert_eq!((season.season, season.files.len()), (1, 2));
    assert_eq!(show.files.len(), 4);
}

#[test]
fn episodes_in_folders_of_their_own() {
    let scan = scan(&[
        "Show/S01E02 split/S01E02 split.cd1.mkv",
        "Show/S01E02 split/S01E02 split.cd2.mkv",
        "Show/S01E02 split/poster.jpg",
        "Show/Show.S02E10.1080p.WEB-GRP/abc-grp.mkv",
        "Show/Show.S02E10.1080p.WEB-GRP/abc-grp.nfo",
        "Show/Show S01E07E08/VIDEO_TS/VIDEO_TS.IFO",
        "Show/Show S01E07E08/VIDEO_TS/VTS_01_1.VOB",
        "Show/Show S01E07E08/VIDEO_TS-thumb.jpg",
        "Show/S01E03 loose/VIDEO_TS.IFO",
        "Show/S01E03 loose/VTS_01_1.VOB",
    ]);
    let show = show(&scan, "Show");
    let mut found = episodes(show);
    found.sort_unstable();
    assert_eq!(found, [(Some(1), &[2][..], 3), (Some(1), &[3], 2), (Some(1), &[7, 8], 2), (Some(2), &[10], 2)]);
    let split = show.episodes.iter().find(|episode| episode.parsed.episodes == [2]).unwrap();
    let parts: Vec<_> = split.files.iter().map(|file| file.part).collect();
    assert_eq!(parts, [Some(1), Some(2), None]);
}

#[test]
fn videos_with_the_same_number_are_versions_unless_their_titles_differ() {
    let scan = scan(&[
        "Show/Show S01E01 1080p.mkv",
        "Show/Show S01E01 720p.mkv",
        "Show/Show S01E02 - Arrival.mkv",
        "Show/Show S01E02 - Departure.mkv",
        "Show/first clip.mkv",
        "Show/second clip.mkv",
    ]);
    let groups: Vec<_> = show(&scan, "Show").episodes.iter().map(|episode| videos(&episode.files)).collect();
    assert_eq!(
        groups,
        [
            vec!["Show S01E01 1080p.mkv", "Show S01E01 720p.mkv"],
            vec!["Show S01E02 - Arrival.mkv"],
            vec!["Show S01E02 - Departure.mkv"],
            vec!["first clip.mkv"],
            vec!["second clip.mkv"],
        ]
    );
}

#[test]
fn shows_are_found_in_grouping_folders() {
    let scan = scan(&[
        "notimported.mkv",
        "A/Alberta/Alberta - S01E02.mkv",
        "A/Atlanta/Season 01/Atlanta - S01E01.mkv",
        "nested/Monk/tvshow.nfo",
        "nested/Monk/S01E01.avi",
        "nested/Psych/S01E01.avi",
        "Outer/S01E01.mkv",
        "Outer/Inner/tvshow.nfo",
        "Outer/Inner/S01E01.mkv",
        "V/Season 1/V S01E01.mkv",
        "Empty/readme.txt",
    ]);
    let folders: Vec<_> = scan.shows.iter().map(|show| show.folder.to_str().unwrap()).collect();
    assert_eq!(folders, ["A/Alberta", "A/Atlanta", "Outer", "Outer/Inner", "V", "nested/Monk", "nested/Psych"]);
    assert_eq!(show(&scan, "Outer").episodes[0].files.len(), 1);
    assert_eq!(scan.unassigned.len(), 1);
    assert_eq!(scan.unassigned[0].path, Path::new("notimported.mkv"));
}
