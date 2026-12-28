//! Table tests with real episode names.

use mm_domain::parsed::ParsedName;
use mm_domain::release::{MediaSource, Resolution};
use mm_parser::{parse_episode, season_folder};

/// Splits `Show/Season 1/file.mkv` into the show folder and the rest.
fn parse(path: &str) -> ParsedName {
    let (show, rest) = path.split_once('/').expect("the path starts with the show folder");
    parse_episode(show, rest, &[])
}

fn assert_numbers(cases: &[(&str, Option<u32>, &[u32])]) {
    for (path, season, episodes) in cases {
        let parsed = parse(path);
        assert_eq!((parsed.season, parsed.episodes.as_slice()), (*season, *episodes), "{path}");
    }
}

#[test]
fn examples_of_the_specification() {
    assert_numbers(&[
        ("Dark/Season 1/Dark.S01E01.Geheimnisse.German.DL.1080p.mkv", Some(1), &[1]),
        ("Dark/Staffel 2/Dark - 2x03 - Vergangenheit.mkv", Some(2), &[3]),
        ("Dark/S01E01E02.mkv", Some(1), &[1, 2]),
        ("Show/Show.S01E01-E02.mkv", Some(1), &[1, 2]),
        ("Show/Show.S01E05-07.mkv", Some(1), &[5, 6, 7]),
        ("Show/Show 01x02 - 01x05.mkv", Some(1), &[2, 3, 4, 5]),
        ("Show/Show.S01x02.S01x03.mkv", Some(1), &[2, 3]),
        ("Show/Specials/Show.S00E03.mkv", Some(0), &[3]),
        ("Show/Season 00/05 - Making of.mkv", Some(0), &[5]),
        ("MythBusters/2016-12-25 - Exploding Bridget.mkv", Some(2016), &[]),
        ("MythBusters/2021-13-45 - x.mkv", None, &[]),
        ("One Piece/[Group] One Piece - 1015 [720p].mkv", Some(1), &[1015]),
        ("Anime/Anime - 012 [A1B2C3D4].mkv", Some(1), &[12]),
        ("Show/Season 1/102 - Pilot.mkv", Some(1), &[2]),
        ("Show/Season 3/07.mkv", Some(3), &[7]),
        ("Die Sendung/Die.Sendung.Staffel.2.Folge.4.German.mkv", Some(2), &[4]),
        ("Firefly/Season 1/Firefly Episode 5 Safe.mkv", Some(1), &[5]),
        ("Show/Show.S1938E09.mkv", Some(1938), &[9]),
        ("24/Season 2/24 - 2x05 - 12 PM-1 PM.mkv", Some(2), &[5]),
        ("Show/Mini Part II.mkv", Some(1), &[2]),
        ("Show/Show.S02E10.1080p.WEB.h264-GRP/abc-grp.mkv", Some(2), &[10]),
        ("Show/Season 1/Show - S01E48 - 100 vs 1.mkv", Some(1), &[48]),
    ]);
}

#[test]
fn marked_names_from_the_wild() {
    assert_numbers(&[
        ("s/Quincy.S05E22.Krankentransport.GERMAN.FS.dTV.X264-SQUiZZiEs/s-quincy-s0522.mkv", Some(5), &[22]),
        ("s/S01/9-1-1.S01E01.Echte.Helden.German.DL.1080p.x264-TVS/tvs-911-dl-18p-x264-101.mkv", Some(1), &[1]),
        ("s/S17/Die.Rosenheim.Cops.S17E00.German.1080p.WebHD.h264-FKKTV.mkv", Some(17), &[0]),
        ("s/Die Heiland - Folge 37_ Kompromisslos (S04_E12) - 20241121 - 220000.mkv", Some(4), &[12]),
        ("s/Breaking Bad S05E01 S05E02 HDTV XViD-xyz/E01 - Live Free or Die.avi", Some(5), &[1]),
        ("s/Dexter S01E01 S01E02 S01E03/VIDEO_TS/VTS_01_1.VOB", Some(1), &[1, 2, 3]),
        ("s/Name S01E01 Episode Name (1920x1080) [Tag].mp4", Some(1), &[1]),
        ("s/Name (1920x800) 05.mp4", Some(1), &[5]),
        ("s/Name.S01E01-480p.mkv", Some(1), &[1]),
        ("s/Name.S01E02.DD5.1x264.mkv", Some(1), &[2]),
        ("s/Name.S01.x264/Name.S01.x264.05.mkv", Some(1), &[5]),
        ("s/Name - S08E01 - Messy S08E01 - Messy.mp4", Some(8), &[1]),
        ("s/Stargate Universe (01x01_01x02_01x03) - Air (1)(2)(3)", Some(1), &[1, 2, 3]),
        ("s/Doctor.Who.S13.E2.Part4.Planet.of.Evil.DVDRip.XviD-m00tv.avi", Some(13), &[2]),
        ("s/vs-once-upon-a-time-_S03XE05_dd51-ded-dl-7p-bd-x264-305.mkv", Some(3), &[5]),
        ("s/Live_at_the_Apollo_Series_5_-_Episode_1_b00p86mz_default", Some(5), &[1]),
        ("s/Detective Conan Season 1 E001-E201.mkv", Some(1), &[1]),
        ("s/name.s01e01.s05e02.mkv", Some(1), &[1]),
        ("s/name.s01e02e04ep345.mkv", Some(1), &[2, 4, 345]),
        ("s/name.S01E01-S01E03.mkv", Some(1), &[1, 2, 3]),
        ("s/name.ep01.ep02.mkv", Some(1), &[1, 2]),
        ("s/S2/Totenfrau (2\u{29f8}6).mkv", Some(2), &[2]),
        ("s/2026-02-10 - Braunschlag (1\u{2044}8); Ein Wunder.mkv", Some(2026), &[1]),
    ]);
}

#[test]
fn unmarked_numbers() {
    assert_numbers(&[
        ("s/2 name.mkv", Some(1), &[2]),
        ("s/name 02.mkv", Some(1), &[2]),
        ("s/name.102.mkv", Some(1), &[2]),
        ("s/tvs-castle-dl-ituneshd-xvid-101.avi", Some(1), &[1]),
        ("s/Season 1/04 Charlie Has Cancer-1.mp4", Some(1), &[4]),
        ("s/Season 2/05 - Der Fall Teil 2.mkv", Some(2), &[5]),
        ("s/Season 10/1004.mkv", Some(10), &[4]),
        ("s/Season 3/102 - Pilot.mkv", Some(3), &[102]),
        ("24/24 - 05 - Morgen.mkv", Some(1), &[5]),
        ("Band of Brothers/Band of Brothers - 109 - Wir Waren (2001)", Some(1), &[9]),
        ("s/102 - Pilot.German.DD5.1.1080p.mkv", Some(1), &[2]),
        ("s/[01].mkv", Some(1), &[1]),
        ("s/Homeland - Temporada 8 [HDTV][Cap.804].avi", Some(8), &[4]),
        ("s/Homeland Staffel 8.avi", Some(8), &[]),
        ("s/Season 2/Shy 2nd Season - 04.mkv", Some(2), &[4]),
        ("s/Bye.Bye.Das.Special.GERMAN.1080p.HDTV.x264-VoDTv.mkv", None, &[]),
    ]);
}

#[test]
fn anime_names() {
    let absolute = |path: &str| parse(path).absolute_episodes;
    assert_eq!(absolute("One Piece/[Group] One Piece - 1015 [720p].mkv"), [1015]);
    assert_eq!(absolute("Anime/Anime - 012 [A1B2C3D4].mkv"), [12]);
    assert_eq!(absolute("Show/Season 1/102 - Pilot.mkv"), []);
    assert_numbers(&[
        ("s/[SubsPlease] Enen no Shouboutai S3 - 07 (1080p) [FC649DBB].mkv", Some(3), &[7]),
        ("s/[gleam] Kurenai OVA - 01 [OAD][0e73f000].mkv", Some(0), &[1]),
        ("s/[Doki]_Asobi_ni_Iku_yo!_-_03v2_(1280x720_h264_AAC)_[B5B9C6F3].mkv", Some(1), &[3]),
        ("s/[Taka]_Naruto_Shippuuden_135_[480p][9073B8C2].mkv", Some(1), &[135]),
        ("s/[Triad]_Dokuro-chan_-_01-02 [12345678].mkv", Some(1), &[1, 2]),
        ("s/Season 13/[Erai-raws] Yami Shibai 13 - 02 [1080p][Multiple Subtitle][D7E29CA3].mkv", Some(13), &[2]),
    ]);
}

#[test]
fn air_dates() {
    let cases = [
        ("s/2016-12-25 - Exploding Bridget.mkv", Some("2016-12-25")),
        ("s/25.12.2016 - Exploding Bridget.mkv", Some("2016-12-25")),
        ("s/The.Daily.Show.2024.04.23.Stephanie.Kelton.1080p.HEVC.x265", Some("2024-04-23")),
        ("s/2023-02-29 - x.mkv", Some("2023-02-28")),
        ("s/2021-13-45 - x.mkv", None),
        ("s/0000-00-00 - x.mkv", None),
    ];
    for (path, expected) in cases {
        let date = parse(path).air_date.map(|date| date.to_string());
        assert_eq!(date.as_deref(), expected, "{path}");
    }
}

#[test]
fn episode_titles() {
    let cases = [
        ("Dark/Season 1/Dark.S01E01.Geheimnisse.German.DL.1080p.mkv", Some("Geheimnisse")),
        ("Dark/Staffel 2/Dark - 2x03 - Vergangenheit.mkv", Some("Vergangenheit")),
        ("24/Season 2/24 - 2x05 - 12 PM-1 PM.mkv", Some("12 PM 1 PM")),
        ("MythBusters/25.12.2016 - Exploding Bridget.mkv", Some("Exploding Bridget")),
        ("Firefly/Season 1/Firefly Episode 5 Safe.mkv", Some("Safe")),
        ("Show/Season 1/102 - Pilot.mkv", Some("Pilot")),
        ("Show/Season 1/Show - S01E48 - 100 vs 1.mkv", Some("100 vs 1")),
        ("Show/Specials/Show - Making of.mkv", Some("Making of")),
        ("Show/Show.S02E10.1080p.WEB.h264-GRP/abc-grp.mkv", None),
        ("Show/S01E01.German.1080p.mkv", None),
    ];
    for (path, title) in cases {
        assert_eq!(parse(path).episode_title.as_deref(), title, "{path}");
    }
}

#[test]
fn show_and_release_facts() {
    let parsed = parse("Dark (2017)/Dark.S01E01.CD2.Geheimnisse.German.DL.1080p.WEB.h264-GRP.mkv");
    assert_eq!((parsed.title.as_str(), parsed.year, parsed.part), ("Dark", Some(2017), Some(2)));
    assert_eq!((parsed.languages, parsed.dual_language), (vec!["de".to_owned()], true));
    assert_eq!((parsed.source, parsed.resolution), (Some(MediaSource::WebDl), Some(Resolution::P1080)));
}

#[test]
fn season_folders() {
    let cases = [
        ("Season 1", Some(1)),
        ("Staffel.02", Some(2)),
        ("s03", Some(3)),
        ("Season 1938", Some(1938)),
        ("Specials", Some(0)),
        ("Season", None),
        ("Extras", None),
        ("Season 1 Bonus", None),
    ];
    for (name, season) in cases {
        assert_eq!(season_folder(name), season, "{name}");
    }
}
