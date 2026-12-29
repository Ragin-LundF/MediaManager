//! Words for the facts of a title: filter values and table cells.

use mm_domain::music::TagProblem;
use mm_domain::release::Resolution;

use crate::app::criteria::{Criterion, Facet};
use crate::app::field::Field;
use crate::app::i18n::{self, decimal, number, t, tr};
use crate::app::listing::Listing;
use crate::app::title::{Title, TitleRow};
use crate::ui::widgets::media::{codec_text, hdr_text, resolution_text, source_text};

pub fn facet_text(facet: Facet) -> &'static str {
    match facet {
        Facet::Type => t("facet.type"),
        Facet::Watched => t("facet.watched"),
        Facet::Genre => t("facet.genre"),
        Facet::Year => t("sort.year"),
        Facet::Rating => t("sort.rating"),
        Facet::Resolution => t("library.resolution"),
        Facet::Hdr => "HDR",
        Facet::Codec => t("facet.codec"),
        Facet::Audio => t("facet.audio"),
        Facet::MissingLanguage => t("facet.missing_language"),
        Facet::Source => t("facet.source"),
        Facet::Tag => t("facet.tag"),
        Facet::Files => t("facet.files"),
        Facet::Format => t("music.format"),
        Facet::Sound => t("music.sound"),
        Facet::TagProblem => t("music.tag_problem"),
        Facet::Artist => t("music.artist"),
    }
}

pub fn criterion_text(criterion: &Criterion) -> String {
    match criterion {
        Criterion::Movie => t("settings.movie").to_owned(),
        Criterion::Show => t("settings.show").to_owned(),
        Criterion::Watched(true) => t("facet.is_watched").to_owned(),
        Criterion::Watched(false) => t("facet.not_watched").to_owned(),
        Criterion::Genre(name) | Criterion::Tag(name) | Criterion::Format(name) | Criterion::Artist(name) => {
            name.clone()
        }
        Criterion::Decade(year) => tr("facet.decade", &[("n", year)]),
        Criterion::Rating(0) => tr("facet.below", &[("n", &5)]),
        Criterion::Rating(9) => tr("facet.from", &[("n", &9)]),
        Criterion::Rating(points) => {
            let from = f32::from(*points);
            format!("{}–{}", decimal(from), decimal(from + 0.9))
        }
        Criterion::Resolution(Resolution::Sd) => "< 720p".to_owned(),
        Criterion::Resolution(resolution) => resolution_text(*resolution).to_owned(),
        Criterion::Hdr(format) => hdr_text(*format).to_owned(),
        Criterion::Codec(codec) => codec_text(codec),
        Criterion::Audio(code) => i18n::language(code),
        Criterion::NoAudio(code) => tr("facet.no_audio", &[("language", &i18n::language(code))]),
        Criterion::NoSubtitles(code) => tr("facet.no_subtitles", &[("language", &i18n::language(code))]),
        Criterion::Source(source) => source_text(*source).to_owned(),
        Criterion::VideoGone => t("facet.video_gone").to_owned(),
        Criterion::NoNumber => t("facet.no_number").to_owned(),
        Criterion::Hidden => t("facet.hidden").to_owned(),
        Criterion::Lossless(true) => t("music.lossless").to_owned(),
        Criterion::Lossless(false) => t("music.lossy").to_owned(),
        Criterion::TagProblem(problem) => tag_problem_text(*problem).to_owned(),
    }
}

pub fn tag_problem_text(problem: TagProblem) -> &'static str {
    match problem {
        TagProblem::DiscUnknown => t("music.disc_unknown"),
        TagProblem::DiscNotInTags => t("music.no_disc"),
        TagProblem::SameNumber => t("music.same_number"),
        TagProblem::TrackNumber => t("music.no_number"),
        TagProblem::AlbumName => t("music.no_album"),
        TagProblem::AlbumArtist => t("music.no_album_artist"),
        TagProblem::SeveralAlbums => t("music.several_albums"),
        TagProblem::Unreadable => t("music.unreadable"),
    }
}

/// `listing` decides what the name in the first column is one of.
pub fn field_text(field: Field, listing: Listing) -> &'static str {
    match field {
        Field::Title if listing == Listing::Albums => t("music.album"),
        Field::Title if listing == Listing::Artists => t("music.artist"),
        Field::Folder if listing == Listing::Artists => t("music.artist_folder"),
        Field::Added => t("library.added"),
        Field::Title => t("sort.title"),
        Field::Year => t("sort.year"),
        Field::Runtime => t("sort.runtime"),
        Field::Seasons => t("library.seasons"),
        Field::Episodes => t("library.episodes"),
        Field::Resolution => t("library.resolution"),
        Field::Codec => t("facet.codec"),
        Field::Genres => t("facet.genre"),
        Field::Rating => t("sort.rating"),
        Field::Watched => t("facet.watched"),
        Field::Gaps => t("library.gaps"),
        Field::File => t("library.file"),
        Field::Size => t("library.bytes"),
        Field::Artist => t("music.artist"),
        Field::Albums => t("music.albums"),
        Field::Discs => t("music.discs"),
        Field::Tracks => t("music.tracks"),
        Field::Length => t("music.length"),
        Field::Format => t("music.format"),
        Field::Label => t("music.label"),
        Field::Folder => t("music.folder"),
    }
}

/// "FLAC", or "Mixed" for tracks in several formats.
pub fn format_text(formats: &[String]) -> &str {
    match formats {
        [] => "",
        [one] => one,
        _ => t("music.mixed_formats"),
    }
}

/// "4:12", or "1:13:44" from an hour on.
pub fn play_time(seconds: u32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// "17 albums"
pub fn albums_text(count: u32) -> String {
    tr(if count == 1 { "music.one_album" } else { "music.count_albums" }, &[("n", &number(count as usize))])
}

/// The text of a table cell; empty for what is unknown, and for the fields that show icons.
pub fn cell_text(title: &Title, field: Field) -> String {
    let text = match (field, &title.row) {
        (Field::Added, _) => Some(i18n::date(title.added())),
        (Field::Year, _) => title.year().map(|year| year.to_string()),
        (Field::Runtime, _) => title
            .runtime_minutes()
            .map(|minutes| tr("common.duration", &[("h", &(minutes / 60)), ("m", &(minutes % 60))])),
        (Field::Seasons, TitleRow::Show(row)) => Some(row.season_count.to_string()),
        (Field::Episodes, TitleRow::Show(row)) => Some(row.episode_count.to_string()),
        (Field::Resolution, _) => title.resolution().map(|resolution| resolution_text(resolution).to_owned()),
        (Field::Codec, _) => title.codec().map(codec_text),
        (Field::Genres, _) => Some(title.genres().join(", ")),
        (Field::Rating, _) => title.rating().map(decimal),
        (Field::Watched, TitleRow::Show(row)) if !title.is_watched() && row.watched_count > 0 => {
            Some(format!("{}/{}", row.watched_count, row.episode_count))
        }
        (Field::File, _) => Some(title.file_name.to_string()),
        (Field::Size, _) => title.size().map(i18n::size),
        (Field::Artist, TitleRow::Album(row)) => Some(row.artist.clone()),
        (Field::Albums, TitleRow::Artist(row)) => Some(number(row.album_count as usize)),
        (Field::Discs, TitleRow::Album(row)) if row.tag_problems.contains(&TagProblem::DiscUnknown) => {
            Some("?".to_owned())
        }
        (Field::Discs, TitleRow::Album(row)) => Some(row.disc_count.to_string()),
        (Field::Tracks, TitleRow::Album(row)) => Some(number(row.track_count as usize)),
        (Field::Tracks, TitleRow::Artist(row)) => Some(number(row.track_count as usize)),
        (Field::Length, TitleRow::Album(row)) => Some(play_time(row.duration_seconds)),
        (Field::Format, TitleRow::Album(row)) => Some(format_text(&row.formats).to_owned()),
        (Field::Label, TitleRow::Album(row)) => Some(row.labels.join(", ")),
        (Field::Folder, TitleRow::Album(row)) => Some(row.home.folder.display().to_string()),
        (Field::Folder, TitleRow::Artist(row)) => {
            Some(if row.has_folder { t("music.has_folder") } else { t("music.no_folder") }.to_owned())
        }
        _ => None,
    };
    text.unwrap_or_default()
}
