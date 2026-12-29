//! The seasons and episodes of the invented shows. They fit the numbers in the rows of [`super::titles`].

use std::path::{Path, PathBuf};

use gpui_kit::App;
use mm_app::{EpisodeChanges, FileEpisodes, NumberedTitle, ShowDetail};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, RootId, SeasonId, ShowId, Timestamp};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Rating, UserState};
use mm_domain::release::{MediaSource, Resolution};
use mm_domain::rows::{AttentionFlag, EpisodeRow, ImageRef, ShowRow, VideosRow};
use mm_domain::streams::{AudioStream, MediaInfo, SubtitleStream, VideoStream};
use mm_domain::tv::{
    AlternativeOrder, Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, EpisodeOrder, OrderKind, Season,
    SeasonMetadata, Show, ShowMetadata, ShowStatus,
};
use time::{Duration, OffsetDateTime};

use super::art::{PosterArt, Random, SCENE_COUNT};
use super::{SERIES, titles};
use crate::app::i18n;
use crate::app::library_data::LibraryData;
use crate::app::title::{Gap, Title, TitleRow};

/// Added to the id of an episode: its image.
const STILLS: i64 = 1_000_000_000_000;
/// Room for the ids of the episodes of one show.
pub(super) const EPISODES: i64 = 10_000;
pub(super) const SEASONS: i64 = 100;
/// Not aired yet, at the end of a show that goes on.
const PLANNED: u32 = 3;
const SPECIALS: u32 = 4;

const TITLES: [&str; 17] = [
    "Low Water",
    "The Pilot Book",
    "Salt on the Ledger",
    "A Borrowed Coat",
    "Nobody's Pier",
    "Fog Signal",
    "Der zweite Anker",
    "The Dredger",
    "Slack Tide",
    "Eleven Bells",
    "The Harbour Clerk",
    "Undertow",
    "Lead Line",
    "Spring Flood",
    "The Long Rope",
    "Dry Dock",
    "Home Port",
];
const SHOW_PLOT: [&str; 2] = [
    "In a harbour that is slowly silting up, a small pilot station keeps working and finds out who profits from the \
     tide.",
    "In einem Hafen, der langsam versandet, führt eine kleine Lotsenwache den Betrieb weiter und deckt dabei auf, wer \
     von der Flut profitiert.",
];
const EPISODE_PLOT: [&str; 2] = [
    "A freighter without papers asks for a pilot. When nobody wants to go, the new recruit takes the boat.",
    "Ein Frachter ohne Papiere bittet um einen Lotsen. Als niemand gehen will, nimmt die Neue das Boot.",
];

/// The show and the picture in the image of an episode.
pub fn still_owner(image: ImageRef) -> Option<(i64, u32)> {
    let episode = image.file_id.0 - STILLS;
    let place = u32::try_from(episode % EPISODES).ok()?;
    (0..STILLS).contains(&episode).then_some((episode / EPISODES, place))
}

/// The world of the show in another scene.
pub fn still(show: &PosterArt, number: u32) -> PosterArt {
    let scene = (show.scene + number as usize * 7) % SCENE_COUNT;
    PosterArt { seed: show.seed + number * 31, scene, ..show.clone() }
}

/// One invented episode, from which its row and its details are made.
struct Plan {
    index: i64,
    season: u32,
    /// `None` for a file whose name says nothing.
    episode: Option<u32>,
    has_video: bool,
    /// In the same file as the one before.
    is_joined: bool,
    /// From today, in days.
    aired: i64,
}

fn plans(row: &ShowRow) -> Vec<Plan> {
    let is_known = !row.attention.contains(&AttentionFlag::Unidentified);
    let place = row.id.0 - titles::item_id(row.library_id, 0);
    let per_season = titles::episodes_per_season(row.library_id, usize::try_from(place).unwrap_or_default());
    let mut plans = Vec::new();
    let total = i64::from(row.season_count * per_season);
    let mut add = |season, episode, has_video, is_joined, aired| {
        let index = i64::try_from(plans.len()).unwrap_or_default();
        plans.push(Plan { index, season, episode, has_video, is_joined, aired });
    };
    if is_known && place % 2 == 0 {
        for number in 1..=SPECIALS {
            add(0, Some(number), number != 3, false, -900 + i64::from(number) * 30);
        }
    }
    let mut days = -total * 7 - 30;
    for season in 1..=row.season_count {
        for number in 1..=per_season {
            // Two in a row in the second season, then one per season.
            let missing_before = row.missing_count.min(2);
            let is_missing = match season {
                2 if row.season_count > 1 => (5..5 + missing_before).contains(&number),
                season if season == row.season_count => {
                    let gone = row.missing_count - if row.season_count > 1 { missing_before } else { 0 };
                    (8 - gone.min(7)..8).contains(&number)
                }
                _ => false,
            };
            add(season, Some(number), !is_missing, season == 1 && number == 2 && place % 3 == 0, days);
            days += 7;
        }
        if is_known && season == row.season_count && row.status == Some(ShowStatus::Continuing) {
            for number in 1..=PLANNED {
                add(season, Some(per_season + number), false, false, i64::from(number) * 7);
            }
        }
    }
    if place % 6 == 0 {
        add(0, None, true, false, 0);
    }
    plans
}

fn with_row<T>(show: ShowId, cx: &App, make: impl FnOnce(LibraryId, &Title, &ShowRow) -> T) -> Option<T> {
    let (library, title) = LibraryData::global(cx).find(ItemRef::Show(show))?;
    match &title.row {
        TitleRow::Show(row) => Some(make(library, title, row)),
        _ => None,
    }
}

pub fn show_of(item: ItemRef) -> Option<ShowId> {
    match item {
        ItemRef::Show(id) => Some(id),
        ItemRef::Season(id) => Some(ShowId(id.0 / SEASONS)),
        ItemRef::Episode(id) => Some(ShowId(id.0 / EPISODES)),
        _ => None,
    }
}

pub fn episodes(show: ShowId, cx: &App) -> Vec<EpisodeRow> {
    let rows = with_row(show, cx, |_, title, row| {
        plans(row).iter().map(|plan| episode_row(plan, title, row)).collect::<Vec<_>>()
    });
    let mut rows = rows.unwrap_or_default();
    rows.sort_by_key(|row| (row.number.is_none(), row.number));
    rows
}

fn episode_row(plan: &Plan, title: &Title, show: &ShowRow) -> EpisodeRow {
    let id = show.id.0 * EPISODES + plan.index;
    let image = STILLS + id - i64::from(plan.is_joined);
    let lacks_image = plan.index % 13 == 9 || title.poster().is_none();
    let is_damaged = title.has(Gap::Damaged) && (plan.season, plan.episode) == (1, Some(4));
    let has_nfo = !title.has(Gap::Match) && !title.has(Gap::Nfo) && plan.index % 11 != 6;
    EpisodeRow {
        id: EpisodeId(id),
        show_id: show.id,
        number: plan.episode.map(|episode| EpisodeNumber { season: plan.season, episode }),
        title: name(plan, title),
        first_aired: (!title.has(Gap::Match) && plan.episode.is_some()).then(|| day(plan.aired)),
        thumb: (plan.has_video && !lacks_image)
            .then_some(ImageRef { file_id: MediaFileId(image), modified: Timestamp(0) }),
        resolution: plan.has_video.then_some(Resolution::P1080),
        hdr: Vec::new(),
        video: plan.has_video.then_some(MediaFileId(2 * STILLS + id - i64::from(plan.is_joined))),
        watched: plan.has_video && (show.watched_count > 0 || plan.season == 1 && plan.index % 2 == 0),
        attention: [(is_damaged, AttentionFlag::DamagedVideo), (plan.has_video && !has_nfo, AttentionFlag::MissingNfo)]
            .into_iter()
            .filter_map(|(is_so, flag)| is_so.then_some(flag))
            .collect(),
        // One of the holes is there on purpose.
        not_collecting: !plan.has_video && plan.season == 0,
        name_differs: plan.has_video && title.has(Gap::Name) && plan.index % 5 == 1,
    }
}

fn name(plan: &Plan, title: &Title) -> String {
    match plan.episode {
        None => "Making of the harbour set".to_owned(),
        Some(_) if title.has(Gap::Match) => String::new(),
        Some(episode) => TITLES[(plan.season as usize * 5 + episode as usize) % TITLES.len()].to_owned(),
    }
}

fn day(offset: i64) -> time::Date {
    (OffsetDateTime::now_utc() + Duration::days(offset)).date()
}

/// What an invented source has besides the usual order.
pub fn orders() -> Vec<AlternativeOrder> {
    let name = text(["Collector's Box", "Sammlerbox"]);
    vec![AlternativeOrder { provider: Provider::Tmdb, id: "box".to_owned(), name, kind: OrderKind::Dvd }]
}

/// Every order swaps the files of the first season in pairs.
pub fn order_changes(show: ShowId, cx: &App) -> EpisodeChanges {
    let rows = episodes(show, cx);
    let present: Vec<&EpisodeRow> = rows.iter().filter(|row| row.has_video()).collect();
    let first: Vec<&EpisodeRow> =
        present.iter().copied().filter(|row| row.number.is_some_and(|number| number.season == 1)).collect();
    let file = |row: &EpisodeRow, other: &EpisodeRow| FileEpisodes {
        video: PathBuf::from(format!("{}.mkv", row.title)),
        before: vec![NumberedTitle { number: row.number, title: row.title.clone() }],
        after: vec![NumberedTitle { number: row.number, title: other.title.clone() }],
    };
    let files: Vec<FileEpisodes> =
        first.as_chunks::<2>().0.iter().flat_map(|[one, other]| [file(one, other), file(other, one)]).collect();
    let unchanged = present.len() - files.len();
    EpisodeChanges { files, unchanged, locked: 1, seasons_with_images: vec![1], problems: Vec::new() }
}

pub fn show(id: ShowId, cx: &App) -> Option<ShowDetail> {
    with_row(id, cx, |library, title, row| {
        let mut numbers: Vec<u32> =
            plans(row).iter().filter(|plan| plan.episode.is_some()).map(|plan| plan.season).collect();
        numbers.dedup();
        ShowDetail {
            show: details(library, title, row),
            seasons: numbers.into_iter().map(|number| season(number, library, title)).collect(),
        }
    })
}

/// Episodes of the first show that are there in two versions.
pub fn versions(cx: &App) -> Vec<VideosRow> {
    let show = ShowId(titles::item_id(SERIES, 0));
    let of_show = |row: EpisodeRow| {
        let (_, title) = LibraryData::global(cx).find(ItemRef::Show(show))?;
        let number = row.number?;
        let name = format!("{} S{:02}E{:02}", title.name(), number.season, number.episode);
        let files = episode(row.id, cx)?.files;
        super::with_versions(ItemRef::Episode(row.id), ItemRef::Show(show), SERIES, name, files)
    };
    episodes(show, cx).into_iter().filter_map(of_show).collect()
}

fn text(texts: [&str; 2]) -> String {
    texts[usize::from(i18n::is_german())].to_owned()
}

fn person(random: &mut Random, role: PersonRole, character: Option<&str>) -> Person {
    let character = character.map(str::to_owned);
    Person { name: titles::person(random), role, character, image_url: None, ids: Vec::new() }
}

fn details(library: LibraryId, title: &Title, row: &ShowRow) -> Show {
    let folder = PathBuf::from(&row.folder_name);
    let mut random = Random::new(u32::try_from(row.id.0).unwrap_or_default());
    let metadata = if title.has(Gap::Match) {
        ShowMetadata { title: title.name().to_owned(), ..Default::default() }
    } else {
        let cast = ["Ines Holm", "Captain Roth", "Milo", "The clerk", "Aunt Tilda", "Officer Lund"];
        let year = title.year().unwrap_or(2000);
        ShowMetadata {
            title: title.name().to_owned(),
            plot: Some(text(SHOW_PLOT)),
            year: Some(year),
            first_aired: time::Date::from_calendar_date(i32::from(year), time::Month::March, 7).ok(),
            status: row.status,
            runtime_minutes: Some(52),
            certification: Some(Certification { country: Some("DE".to_owned()), value: "FSK 12".to_owned() }),
            genres: title.genres().to_vec(),
            tags: title.tags().to_vec(),
            studios: vec!["Nordlicht Eins".to_owned()],
            countries: vec!["DE".to_owned()],
            ratings: vec![Rating {
                provider: Provider::Tmdb,
                value: title.rating().unwrap_or(7.),
                max: 10.,
                votes: 412,
            }],
            ids: vec![
                ExternalId { provider: Provider::Tmdb, value: row.id.0.to_string() },
                ExternalId { provider: Provider::Tvdb, value: (row.id.0 + 81_000).to_string() },
            ],
            cast: cast.iter().map(|character| person(&mut random, PersonRole::Actor, Some(character))).collect(),
            crew: vec![person(&mut random, PersonRole::Creator, None)],
            ..Default::default()
        }
    };
    let mut files = Vec::new();
    let mut add = |image: i64, name: &str, role, size| files.push(file(image, library, folder.join(name), role, size));
    if !title.has(Gap::Match) && !title.has(Gap::Nfo) {
        add(row.id.0 + 9_000_000_000, "tvshow.nfo", FileRole::Nfo, 8_200);
    }
    if title.poster().is_some() {
        add(row.id.0, "poster.jpg", FileRole::Artwork(ArtworkKind::Poster), 1_100_000);
        add(super::movie::backdrop_of(row.id.0), "fanart.jpg", FileRole::Artwork(ArtworkKind::Fanart), 2_400_000);
    }
    Show {
        id: row.id,
        library_id: library,
        root_id: RootId(library.0),
        folder,
        metadata,
        locked: LockedFields { all: false, fields: [LockableField::Title].into() },
        order: EpisodeOrder::Aired,
        alternative: None,
        user_rating: None,
        note: None,
        added: title.added(),
        files,
    }
}

fn season(number: u32, library: LibraryId, title: &Title) -> Season {
    let ItemRef::Show(show) = title.item() else { unreachable!("a show") };
    let folder = PathBuf::from(title.file_name.to_string());
    let poster = title.poster().filter(|_| number % 3 != 2).map(|image| {
        let name = format!("season{number:02}-poster.jpg");
        file(image.file_id.0, library, folder.join(name), FileRole::Artwork(ArtworkKind::Poster), 900_000)
    });
    let is_known = !title.has(Gap::Match);
    Season {
        id: SeasonId(show.0 * SEASONS + i64::from(number)),
        show_id: show,
        number,
        metadata: SeasonMetadata {
            title: if is_known && number == 3 { "The Silt".to_owned() } else { String::new() },
            plot: (is_known && number > 0).then(|| text(SHOW_PLOT)),
            ..Default::default()
        },
        locked: LockedFields::default(),
        files: poster.into_iter().collect(),
    }
}

pub fn episode(id: EpisodeId, cx: &App) -> Option<Episode> {
    let found = with_row(ShowId(id.0 / EPISODES), cx, |library, title, show| {
        let plan = plans(show).into_iter().find(|plan| plan.index == id.0 % EPISODES)?;
        let row = episode_row(&plan, title, show);
        Some(episode_details(&row, &plan, library, show))
    });
    found.flatten()
}

fn episode_details(row: &EpisodeRow, plan: &Plan, library: LibraryId, show: &ShowRow) -> Episode {
    let mut random = Random::new(u32::try_from(row.id.0 % 1_000_003).unwrap_or_default());
    let is_known = row.first_aired.is_some();
    let metadata = EpisodeMetadata {
        title: row.title.clone(),
        plot: is_known.then(|| text(EPISODE_PLOT)),
        first_aired: row.first_aired,
        runtime_minutes: is_known.then_some(52),
        ratings: is_known
            .then_some(Rating { provider: Provider::Tmdb, value: 7.8, max: 10., votes: 38 })
            .into_iter()
            .collect(),
        cast: is_known.then(|| person(&mut random, PersonRole::GuestStar, Some("The skipper"))).into_iter().collect(),
        crew: if is_known {
            vec![person(&mut random, PersonRole::Director, None), person(&mut random, PersonRole::Writer, None)]
        } else {
            Vec::new()
        },
        ..Default::default()
    };
    Episode {
        id: row.id,
        show_id: row.show_id,
        numbers: EpisodeNumbers { aired: row.number, ..Default::default() },
        metadata,
        locked: LockedFields::default(),
        user: UserState { watched: row.watched, play_count: u32::from(row.watched), ..Default::default() },
        source: row.has_video().then_some(MediaSource::WebDl),
        added: show.added,
        original_filename: None,
        files: if row.has_video() { episode_files(row, plan, library, show) } else { Vec::new() },
    }
}

/// The two episodes of a double one name the same files.
fn episode_files(row: &EpisodeRow, plan: &Plan, library: LibraryId, show: &ShowRow) -> Vec<MediaFile> {
    let id = row.id.0 - i64::from(plan.is_joined);
    let place = show.id.0 - titles::item_id(show.library_id, 0);
    let is_double = plan.is_joined || (plan.season == 1 && plan.episode == Some(1) && place % 3 == 0);
    let folder = match plan.episode {
        Some(_) if plan.season == 0 => "Specials".to_owned(),
        Some(_) => format!("Season {:02}", plan.season),
        None => "Extras".to_owned(),
    };
    let stem = match row.number {
        None => "harbour set making of".to_owned(),
        Some(_) if is_double => format!("{} - S01E01-E02 - {} & {}", show.title, TITLES[6], TITLES[7]),
        Some(number) => format!("{} - S{:02}E{:02} - {}", show.title, number.season, number.episode, row.title),
    };
    let folder = Path::new(&show.folder_name).join(folder);
    let add = |offset: i64, name: String, role, size| file(offset + id, library, folder.join(name), role, size);
    let mut video =
        add(2 * STILLS, format!("{stem}.mkv"), FileRole::Video, 1_420_000_000 + (id.unsigned_abs() % 700) * 1_000_000);
    video.info = Some(info());
    let german = SubtitleTags { language: Some("de".to_owned()), ..Default::default() };
    let mut files = vec![video, add(3 * STILLS, format!("{stem}.de.srt"), FileRole::Subtitle(german), 41_000)];
    if id % 17 == 3 {
        let mut small = add(5 * STILLS, format!("{stem}.720p.mkv"), FileRole::Video, 610_000_000);
        small.info = Some(info());
        if let Some(video) = small.info.as_mut().and_then(|info| info.video.as_mut()) {
            (video.width, video.height) = (1280, 720);
        }
        files.push(small);
    }
    if !row.attention.contains(&AttentionFlag::MissingNfo) {
        files.push(add(4 * STILLS, format!("{stem}.nfo"), FileRole::Nfo, 3_400));
    }
    if row.thumb.is_some() {
        let role = FileRole::Artwork(ArtworkKind::Thumb);
        files.push(add(STILLS, format!("{stem}-thumb.jpg"), role, 240_000));
    }
    files
}

fn file(id: i64, library: LibraryId, path: PathBuf, role: FileRole, size: u64) -> MediaFile {
    MediaFile {
        id: MediaFileId(id),
        root_id: RootId(library.0),
        path,
        role,
        size,
        modified: Timestamp(0),
        part: None,
        version: None,
        missing: false,
        info: None,
    }
}

fn info() -> MediaInfo {
    let audio = ["de", "en"].map(|language| AudioStream {
        codec: "eac3".to_owned(),
        profile: None,
        channels: 6,
        bitrate: Some(640_000),
        language: Some(language.to_owned()),
        title: None,
        default: language == "de",
    });
    MediaInfo {
        container: "mkv".to_owned(),
        duration_secs: Some(52 * 60),
        video: Some(VideoStream {
            codec: "h264".to_owned(),
            width: 1920,
            height: 1080,
            aspect_ratio: None,
            frame_rate: Some(25.),
            bit_depth: Some(8),
            bitrate: Some(5_800_000),
            hdr: Vec::new(),
        }),
        audio: audio.into(),
        subtitles: vec![SubtitleStream {
            codec: "subrip".to_owned(),
            language: Some("en".to_owned()),
            title: None,
            default: false,
            forced: false,
        }],
    }
}
