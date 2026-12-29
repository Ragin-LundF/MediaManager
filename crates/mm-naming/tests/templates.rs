mod common;

use mm_domain::profile::RenameTemplates;
use mm_naming::template::{Template, TemplateError, TemplateKind, example, tokens};

#[test]
fn examples_for_the_settings_page() {
    use TemplateKind::{
        AlbumFolder, ArtistFolder, EpisodeFile, MovieFile, MovieFolder, SeasonFolder, ShowFolder, TrackFile,
    };
    let templates = RenameTemplates::default();
    let cases = [
        (MovieFolder, templates.movie_folder.as_str(), "Drama/The Harbour - Low Tide - Director's Cut (2019)"),
        (MovieFile, &templates.movie_file, "The Harbour - Low Tide - Director's Cut (2019) 1080p EAC3"),
        (ShowFolder, &templates.show_folder, "Drama/The Northern Lights (2021)"),
        (SeasonFolder, &templates.season_folder, "Season 01"),
        (EpisodeFile, &templates.episode_file, "The Northern Lights - S01E04 - Snowed In"),
        (MovieFolder, "${parent}/${title[0]}/${titleSortable}", "Drama/T/Harbour - Low Tide, The"),
        (MovieFolder, "${,movieSet,/}${movieSetIndex2} ${title}", "The Harbour Collection/02 The Harbour - Low Tide"),
        (MovieFolder, "${movieSet}/${title}", "The Harbour Collection/The Harbour - Low Tide"),
        (MovieFolder, "${decadeShort} ${decadeLong} ${rating} ${certification}", "2010s 2010-2019 7.8 FSK 12"),
        (MovieFile, "${genres} [${genres[0]}] ${directors}", "Drama, Mystery [Drama] Jonas Weber"),
        (MovieFile, "${title} [${3Dformat}] {tmdb-${tmdb}}", "The Harbour - Low Tide {tmdb-12345}"),
        (MovieFile, "${if hdr}${hdrformat}${else}SDR${end}", "HDR10"),
        (MovieFile, "${if 3Dformat}3D${else}${if year}${year}${end}${end}", "2019"),
        (MovieFile, "${videoCodec} ${videoResolution} ${framerate} ${videoBitDepth}", "h265 1920x800 23.976 10"),
        (MovieFile, "${audioChannelsDot} ${audioChannels} ${audioLanguageList}", "5.1 6ch de, en"),
        (MovieFile, "${mediaSource} ${filesize} ${aspectRatio}", "BluRay 8.4 GB 2.40"),
        (EpisodeFile, "${seasonNr}x${episodeNr2} ${absoluteNr} ${airedDate}", "1x04 4 2021-11-05"),
        (EpisodeFile, "${seasonName} ${showStatus} ${showTvdb} ${mediaSource}", "First Winter Ended 67890 WEB-DL"),
        (ArtistFolder, &templates.artist_folder, "Rock/The Paper Foxes"),
        (AlbumFolder, &templates.album_folder, "Low Tide (2019)"),
        (TrackFile, &templates.track_file, "2-04 - Snowed In"),
        (AlbumFolder, "[${year}] ${album}", "[2019] Low Tide"),
        (MovieFile, "", ""),
    ];
    for (kind, template, expected) in cases {
        assert_eq!(example(kind, template).as_deref(), Ok(expected), "{template}");
    }
}

#[test]
fn mistakes_are_named() {
    use TemplateError as E;
    let cases = [
        ("${titel}", E::UnknownToken("titel".to_owned())),
        ("${showTitle}", E::TokenNotAllowed("showTitle".to_owned())),
        ("${if nope}x${end}", E::UnknownToken("nope".to_owned())),
        ("${title", E::MissingBrace),
        ("${}", E::BadPlaceholder(String::new())),
        ("${a,title}", E::BadPlaceholder("a,title".to_owned())),
        ("${title[1]}", E::BadPlaceholder("title[1]".to_owned())),
        ("${if title}x", E::MissingEnd),
        ("${if title}x${else}y${else}z${end}", E::MissingEnd),
        ("x${end}", E::MissingIf("end".to_owned())),
        ("${else}", E::MissingIf("else".to_owned())),
        ("${title}/${year}", E::FolderInFileName),
        ("${/,title,}", E::FolderInFileName),
    ];
    for (template, expected) in cases {
        assert_eq!(Template::parse(TemplateKind::MovieFile, template), Err(expected), "{template}");
    }
    assert!(Template::parse(TemplateKind::MovieFolder, "${title}/${year}").is_ok());
    assert_eq!(Template::parse(TemplateKind::AlbumFolder, "${year}/${album}"), Err(E::FolderInFileName));
}

/// Every token the settings page offers must be usable.
#[test]
fn every_offered_token_is_valid() {
    use TemplateKind::{
        AlbumFolder, ArtistFolder, EpisodeFile, MovieFile, MovieFolder, SeasonFolder, ShowFolder, TrackFile,
    };
    for kind in [MovieFolder, MovieFile, ShowFolder, SeasonFolder, EpisodeFile, ArtistFolder, AlbumFolder, TrackFile] {
        for token in tokens(kind) {
            let text = example(kind, &format!("${{{token}}}")).expect(token);
            assert!(!text.is_empty() || token == "3Dformat", "{token} has no value in {kind:?}");
        }
    }
}
