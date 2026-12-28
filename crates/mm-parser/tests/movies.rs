//! Table tests with real release names.

use mm_domain::metadata::Provider;
use mm_domain::parsed::ParsedName;
use mm_domain::release::{Edition, MediaSource, Resolution};
use mm_parser::parse_movie;

fn parse(name: &str) -> ParsedName {
    parse_movie(None, name, &[])
}

fn assert_titles(cases: &[(&str, &str, Option<u16>)]) {
    for (name, title, year) in cases {
        let parsed = parse(name);
        assert_eq!((parsed.title.as_str(), parsed.year), (*title, *year), "{name}");
    }
}

#[test]
fn examples_of_the_specification() {
    assert_titles(&[
        ("Blade.Runner.1982.Final.Cut.2160p.UHD.BluRay.x265-GRP.mkv", "Blade Runner", Some(1982)),
        ("Der.Schuh.des.Manitu.2001.German.1080p.BluRay.x264-DETAiLS.mkv", "Der Schuh des Manitu", Some(2001)),
        ("Das.Boot.DC.1981.German.DL.1080p.BluRay.mkv", "Das Boot", Some(1981)),
        ("Lola.rennt.1998.GERMAN.AC3D.BDRip.XviD-ABC.avi", "Lola rennt", Some(1998)),
        ("2012.(2009).1080p.mkv", "2012", Some(2009)),
        ("2012.WEB-DL.1080p.AVC.mkv", "2012", None),
        ("1917.2019.German.DL.mkv", "1917", Some(2019)),
        ("Cowboys.(2020).WEB-DL.MicroHD.1080p.AVC.AC3.5.1.ENG.SUBS.mkv", "Cowboys", Some(2020)),
        ("Safety.Not_Guaranteed [2012] [HEVC-1080p].mkv", "Safety Not Guaranteed", Some(2012)),
        ("UNRATED movie 2008 DTS bla.mkv", "movie", Some(2008)),
        ("Porcile AkA Pigsty (1969) -- Pasolini", "Porcile", Some(1969)),
        ("A.K.A. (2006)", "A K A", Some(2006)),
        ("Gemma.Bovery.2014.[1920x800].24.000fps.1080p.BRRip.x264.mkv", "Gemma Bovery", Some(2014)),
        ("Harry Potter 7 - Part 1.mkv", "Harry Potter 7 Part 1", None),
        ("Harry Potter 7 - Part 2 CD1.mkv", "Harry Potter 7 Part 2", None),
        ("Alien (1979) {edition-Director's Cut} {tmdb-348}.mkv", "Alien", Some(1979)),
        ("Heat (1995) [imdbid-tt0113277] - 1080p.mkv", "Heat", Some(1995)),
        ("Metropolis.1927.Remastered.720p.mkv", "Metropolis", Some(1927)),
    ]);
}

#[test]
fn german_release_names() {
    assert_titles(&[
        ("Auferstanden.2016.German.DL.DTS.1080p.BluRay.x264-CiNEViSiON", "Auferstanden", Some(2016)),
        ("Der.Blob.REMASTERED.GERMAN.1988.DL.BDRiP.x264-GOREHOUNDS", "Der Blob", Some(1988)),
        ("Die.Hochzeit.meiner.Eltern.GERMAN.2016.720p.WEBHD.h264-REMSG", "Die Hochzeit meiner Eltern", Some(2016)),
        ("My.Big.Fat.Greek.Wedding.2.2016.German.DTS.DL.720p.BluRay.x264", "My Big Fat Greek Wedding 2", Some(2016)),
        (
            "The.Descent.Abgrund.des.Grauens.UNCUT.German.2005.AC3.BDRip.x264.iNTERNAL-VideoStar",
            "The Descent Abgrund des Grauens",
            Some(2005),
        ),
        ("Z.for.Zachariah.3D.2015.German.DL.1080p.BluRay.x264-STEREOSCOPiC", "Z for Zachariah", Some(2015)),
        ("Ballon.German.DL.1080p.BluRay.x264-GRP.mkv", "Ballon", None),
        ("Ballon.German-GRP.mkv", "Ballon", None),
        ("Im Juli German.avi", "Im Juli", None),
        (
            "Rockpalast__Depeche_Mode_12.09.19_20-15_ardeinsfestival_60_TVOON_DE.mpg.HQ.avi.otrkey",
            "Rockpalast Depeche Mode",
            None,
        ),
    ]);
}

#[test]
fn words_of_release_names_stay_in_titles() {
    assert_titles(&[
        ("The.German.Doctor.2013.1080p.BluRay.mkv", "The German Doctor", Some(2013)),
        ("The Good German (2006).mkv", "The Good German", Some(2006)),
        ("Johnny.English.2003.German.DL.1080p.BluRay.mkv", "Johnny English", Some(2003)),
        ("Charlottes.Web.2006.German.1080p.mkv", "Charlottes Web", Some(2006)),
        ("Uncut.Gems.2019.German.DL.1080p.WEB.h264-GRP.mkv", "Uncut Gems", Some(2019)),
        ("The.Final.Cut.2004.German.DVDRip.mkv", "The Final Cut", Some(2004)),
        ("Extended Family (2010).mkv", "Extended Family", Some(2010)),
        ("Cam.2018.German.DL.1080p.WEB.x264.mkv", "Cam", Some(2018)),
        ("xXx (2002).mkv", "xXx", Some(2002)),
        ("[REC] (2007).mkv", "REC", Some(2007)),
        ("[REC] 2 (2009).mkv", "REC 2", Some(2009)),
        ("(500) Days of Summer (2009).mkv", "500 Days of Summer", Some(2009)),
        ("Blade Runner 2049.mkv", "Blade Runner 2049", None),
        ("300.mkv", "300", None),
        ("1080p.mkv", "1080p", None),
        ("Mr. Nobody", "Mr Nobody", None),
        ("AkA", "AkA", None),
    ]);
}

#[test]
fn release_facts() {
    let runner = parse("Blade.Runner.1982.Final.Cut.2160p.UHD.BluRay.x265-GRP.mkv");
    assert_eq!(runner.edition, Some(Edition::FinalCut));
    assert_eq!(runner.source, Some(MediaSource::UhdBluray));
    assert_eq!(runner.resolution, Some(Resolution::P2160));

    let manitu = parse("Der.Schuh.des.Manitu.2001.German.1080p.BluRay.x264-DETAiLS.mkv");
    assert_eq!((manitu.languages, manitu.dual_language), (vec!["de".to_owned()], false));

    let boot = parse("Das.Boot.DC.1981.German.DL.1080p.BluRay.mkv");
    assert_eq!((boot.languages, boot.dual_language), (vec!["de".to_owned()], true));
    assert_eq!(boot.edition, Some(Edition::DirectorsCut));

    let cowboys = parse("Cowboys.(2020).WEB-DL.MicroHD.1080p.AVC.AC3.5.1.ENG.SUBS.mkv");
    assert_eq!((cowboys.languages, cowboys.dual_language), (vec![], false));
    assert_eq!(cowboys.source, Some(MediaSource::WebDl));

    assert_eq!(parse("Metropolis.1927.Remastered.720p.mkv").edition, Some(Edition::Remastered));
    assert_eq!(parse("UNRATED movie 2008 DTS bla.mkv").edition, Some(Edition::Unrated));
    assert_eq!(parse("Uncut.Gems.2019.1080p.mkv").edition, None);
    assert_eq!(parse("Harry Potter 7 - Part 2 CD1.mkv").part, Some(1));
    assert_eq!(parse("Film.2005.German.PAL.DVD9-GRP").part, None);
}

#[test]
fn ids_editions_and_versions_for_media_servers() {
    let alien = parse("Alien (1979) {edition-Director's Cut} {tmdb-348}.mkv");
    assert_eq!(alien.edition, Some(Edition::DirectorsCut));
    assert_eq!((&alien.ids[0].provider, alien.ids[0].value.as_str()), (&Provider::Tmdb, "348"));
    assert_eq!(alien.version, None);

    let heat = parse("Heat (1995) [imdbid-tt0113277] - 1080p.mkv");
    assert_eq!((&heat.ids[0].provider, heat.ids[0].value.as_str()), (&Provider::Imdb, "tt0113277"));
    assert_eq!(heat.version.as_deref(), Some("1080p"));

    let fan_edit = parse("Dune (1984) {edition-Spicediver Fanedit} [tvdbid=42].mkv");
    assert_eq!(fan_edit.edition, Some(Edition::Other("Spicediver Fanedit".to_owned())));
    assert_eq!(fan_edit.ids[0].provider, Provider::Tvdb);
}

#[test]
fn folder_and_file_complete_each_other() {
    let lenin = parse_movie(Some("Good Bye Lenin! (2003)"), "film.mkv", &[]);
    assert_eq!((lenin.title.as_str(), lenin.year), ("Good Bye Lenin!", Some(2003)));

    let boot = parse_movie(Some("Filme Boot"), "Das.Boot.1981.German.DL.1080p.mkv", &[]);
    assert_eq!((boot.title.as_str(), boot.year), ("Das Boot", Some(1981)));

    let heat = parse_movie(Some("Heat (1995) {tmdb-949}"), "heat.german.dl.720p.bluray.cd2.mkv", &[]);
    assert_eq!((heat.title.as_str(), heat.year, heat.part), ("Heat", Some(1995), Some(2)));
    assert_eq!((heat.languages, heat.resolution), (vec!["de".to_owned()], Some(Resolution::P720)));
    assert_eq!(heat.ids.len(), 1);

    let braveheart = parse_movie(Some("Braveheart DVD1"), "x.avi", &[]);
    assert_eq!((braveheart.title.as_str(), braveheart.part), ("Braveheart", Some(1)));
    for (disc, source) in
        [("VIDEO_TS", MediaSource::Dvd), ("BDMV", MediaSource::Bluray), ("HVDVD_TS", MediaSource::HdDvd)]
    {
        let heat = parse_movie(Some("Heat (1995)"), disc, &[]);
        assert_eq!((heat.title.as_str(), heat.source), ("Heat", Some(source)));
    }
}

#[test]
fn bad_words_are_removed() {
    let bad_words = ["tvs".to_owned(), "www.site.org".to_owned()];
    let title = |name: &str| parse_movie(None, name, &bad_words).title;
    assert_eq!(title("tvs-castle-dl-ituneshd-xvid.avi"), "castle");
    assert_eq!(title("[WWW.Site.org] Heat 1995.avi"), "Heat");
    assert_eq!(title("TVS.avi"), "TVS");
}

#[test]
fn decomposed_accents_are_composed() {
    assert_eq!(parse("Die Bru\u{308}der (2001).mkv").title, "Die Br\u{fc}der");
}
