//! Invented titles, the same on every start.

use std::path::PathBuf;

use gpui_kit::rgb;
use mm_domain::ids::{LibraryId, MediaFileId, MovieId, RootId, ShowId, Timestamp};
use mm_domain::release::{MediaSource, Resolution};
use mm_domain::rows::{AttentionFlag, Home, ImageRef, MissingLanguages, MovieRow, ShowRow};
use mm_domain::streams::HdrFormat;
use mm_domain::tv::ShowStatus;

use super::art::{self, PALETTES, PosterArt, Random, SCENE_COUNT};
use crate::app::spine::{SpineColors, luminance, readable};
use crate::app::title::{Gap, Title, TitleRow};

pub struct DemoTitle {
    pub title: Title,
    pub art: PosterArt,
}

pub const MOVIES: &[&str] = &[
    "The Salt Cartographer",
    "Nine Winters in Aldgate",
    "Halogen",
    "Der letzte Fährmann",
    "Paper Lighthouse",
    "Kestrel Down",
    "Lantern Country",
    "Saltwater Radio",
    "The Quiet Meridian",
    "Orla and the Iron Fox",
    "Copper Season",
    "Harbour of Small Lies",
    "Drei Tage Nebel",
    "Motel Perigee",
    "The Glass Orchard",
    "Blue Hour Taxi",
    "Umbra",
    "The Ninth Lock",
    "Kiosk am Ende der Welt",
    "Krähenwinkel",
    "The Beekeeper's Alibi",
    "Tin Moon",
    "Gravity Is a Rumour",
    "Winterquartier",
    "Cassini's Dog",
    "The Night Projectionist",
    "Static Bloom",
    "Fernweh Express",
    "Ten Thousand Doorbells",
    "Station Elfriede",
    "Pale Engine",
    "Das Haus am Siel",
    "Rook Takes Bishop",
    "Little Thunder",
    "The Cartwright Signal",
    "Eleven Harbours",
    "Sommer ohne Karte",
    "The Moth Collector",
    "Sister Kilowatt",
    "Night Ferry to Nowhere",
    "Die Uhrmacherin",
    "Bison Hotel",
    "Zero Acre Farm",
    "The Weather Thieves",
    "Kestrel Rising",
    "A Room Above the Tannery",
    "Marzipan & Machete",
    "Overcast",
    "Hinter den Dünen",
    "Vesper Street",
    "Borrowed Snow",
    "The Umbrella Trial",
];
pub const SERIES: &[&str] = &[
    "Tidewater",
    "Das Amt für Zufälle",
    "Signal Hill Nine",
    "The Lamplighters",
    "Polder",
    "Third Shift",
    "Nachtapotheke",
    "Meridian Police",
    "Salt & Iron",
    "The Long Corridor",
    "Kommissarin Feddersen",
    "Low Orbit",
    "Bakers of Vine Street",
    "Unit Zero Eight",
    "Halligjahre",
    "Copper & Clay",
    "The Understudies",
    "Northbound",
];
pub const KIDS: &[&str] = &[
    "Pip and the Moss Giants",
    "Käpt'n Knopf",
    "Robot Rosi",
    "The Umbrella Zoo",
    "Luftschiff Lotte",
    "Dino Post",
    "Bruno Brummkreisel",
    "Mila Makes Machines",
    "Die Pfützenpiraten",
    "Owl School",
];
const ADJECTIVES: &str = "Silent,Hollow,Crimson,Last,Distant,Broken,Second,Golden,Winter,Paper,Iron,Velvet,Drowned,Secret,\
    Burning,Northern,Midnight,Wooden,Electric,Forgotten";
const NOUNS: &str = "Harbour,Orchard,Signal,Parade,Tenant,Compass,Ballroom,Archive,Lantern,Verdict,Motel,Heron,Garden,\
    Engine,Horizon,Passenger,Letter,Tide,Shepherd,Circus,Bridge,Summer,Witness,Machine,Island,Kingdom,Umbrella,Violin,\
    Quarry,Jackal,Zeppelin,Nightshift,Ferry,Dominion,Yard,Locksmith,Uplands,Raven,Gazette,Tunnel,Winter,Oracle,Piano,\
    Estate,Canal,Balcony,Thunder,Mirror,Accordion,Boxer";
const GERMAN_ADJECTIVES: &str = "stille,letzte,rote,ferne,zweite,kalte,blaue,vergessene";
const GERMAN_NOUNS: &str = "Garten,Zeuge,Sommer,Brief,Hafen,Winter,Uhrmacher,Spiegel,Funker,Nachbar";
const FIRST_NAMES: &str =
    "Mara,Jonas,Ilse,Tobin,Nadia,Henrik,Lotte,Cyrus,Wanda,Emil,Priya,Oskar,Greta,Silas,Yuki,Amadou";
const LAST_NAMES: &str = "Vestergaard,Okonjo,Lindqvist,Brandt,Achterberg,Moreau,Calloway,Szabo,Ferreira,Hartmann,Quill,\
    Nakata,Rourke,Weidemann";

/// "Owl School" among the kids series.
const LONG_SHOW: usize = 9;

/// The newest title was added on 2026-12-28.
const NEWEST: i64 = 1_798_416_000;

pub fn item_id(library: LibraryId, index: usize) -> i64 {
    library.0 * 100_000 + i64::try_from(index).unwrap_or_default()
}

pub fn movies(library: LibraryId, count: usize, first: &[&str]) -> Vec<DemoTitle> {
    facts(count, first, false)
        .into_iter()
        .map(|fact| {
            let id = item_id(library, fact.index);
            let identified = fact.gap != Some(Gap::Match);
            let row = MovieRow {
                id: MovieId(id),
                library_id: library,
                set_id: None,
                title: fact.title.clone(),
                original_title: None,
                sort_title: None,
                year: Some(fact.year),
                poster: fact.poster(id),
                genres: fact.genres(),
                tags: fact.tags(),
                certification: None,
                rating: identified.then_some(fact.rating),
                runtime_minutes: Some(fact.runtime),
                edition: None,
                source: Some([MediaSource::Bluray, MediaSource::WebDl, MediaSource::Dvd][fact.index % 3]),
                resolution: Some(fact.resolution),
                hdr: match fact.index % 4 {
                    0 if fact.resolution == Resolution::P2160 => vec![HdrFormat::DolbyVision, HdrFormat::Hdr10],
                    1 | 2 if fact.resolution == Resolution::P2160 => vec![HdrFormat::Hdr10],
                    _ => Vec::new(),
                },
                video_codec: Some(if fact.resolution == Resolution::P2160 { "hevc" } else { "h264" }.to_owned()),
                audio_languages: [&["de", "en"][..], &["en"], &["de"]][fact.index % 3]
                    .iter()
                    .map(|code| (*code).to_owned())
                    .collect(),
                missing_languages: MissingLanguages {
                    audio: [&[][..], &["de"], &["en"]][fact.index % 3].to_vec(),
                    subtitles: [&[][..], &[], &["de"], &["de", "en"]][fact.index % 4].to_vec(),
                },
                home: fact.home(library),
                file_name: format!("{} ({}).mkv", fact.title, fact.year),
                name_differs: false,
                size: fact.size,
                watched: fact.index % 3 == 0,
                added: fact.added(),
                attention: fact.attention(),
                hidden: false,
                gone: false,
            };
            fact.finish(TitleRow::Movie(row))
        })
        .collect()
}

/// One long-running show stands among the short ones.
pub fn episodes_per_season(library: LibraryId, index: usize) -> u32 {
    if (library, index) == (super::KIDS, LONG_SHOW) { 1200 } else { 10 }
}

pub fn shows(library: LibraryId, count: usize, first: &[&str]) -> Vec<DemoTitle> {
    facts(count, first, true)
        .into_iter()
        .map(|fact| {
            let id = item_id(library, fact.index);
            let identified = fact.gap != Some(Gap::Match);
            let episode_count = fact.seasons * episodes_per_season(library, fact.index) - fact.missing_episodes;
            let row = ShowRow {
                id: ShowId(id),
                library_id: library,
                title: fact.title.clone(),
                original_title: None,
                sort_title: None,
                year: Some(fact.year),
                poster: fact.poster(id),
                genres: fact.genres(),
                tags: fact.tags(),
                certification: None,
                rating: identified.then_some(fact.rating),
                status: Some(if fact.index % 4 == 0 { ShowStatus::Continuing } else { ShowStatus::Ended }),
                season_count: fact.seasons,
                episode_count,
                watched_count: episode_count * u32::from(fact.index % 5 == 0),
                missing_count: fact.missing_episodes,
                resolutions: vec![fact.resolution],
                missing_languages: MissingLanguages::default(),
                home: fact.home(library),
                folder_name: format!("{} ({})", fact.title, fact.year),
                name_differs: false,
                added: fact.added(),
                attention: fact.attention(),
                hidden: false,
                gone: false,
            };
            fact.finish(TitleRow::Show(row))
        })
        .collect()
}

/// An invented name.
pub fn person(random: &mut Random) -> String {
    format!("{} {}", random.word(FIRST_NAMES), random.word(LAST_NAMES))
}

pub fn noun(random: &mut Random) -> &'static str {
    random.word(NOUNS)
}

/// Who directed the movie at this place, as its poster says.
pub fn director(index: usize, count: usize) -> String {
    fact(index, count, String::new(), false).art.director
}

/// What movies and shows have in common.
struct Facts {
    index: usize,
    title: String,
    gap: Option<Gap>,
    year: u16,
    runtime: u32,
    rating: f32,
    resolution: Resolution,
    size: u64,
    seasons: u32,
    missing_episodes: u32,
    art: PosterArt,
}

impl Facts {
    fn poster(&self, id: i64) -> Option<ImageRef> {
        (!matches!(self.gap, Some(Gap::Match | Gap::Poster)))
            .then_some(ImageRef { file_id: MediaFileId(id), modified: Timestamp(0) })
    }

    fn added(&self) -> Timestamp {
        Timestamp(NEWEST - i64::try_from(self.index).unwrap_or_default() * 3600)
    }

    fn genres(&self) -> Vec<String> {
        const GENRES: [&str; 9] = [
            "Drama",
            "Comedy",
            "Crime",
            "Thriller",
            "Science Fiction",
            "Adventure",
            "Documentary",
            "Romance",
            "Horror",
        ];
        let first = self.index * 7 % GENRES.len();
        let second = (first + 1 + self.index % 3) % GENRES.len();
        [first, second].into_iter().take(1 + self.index % 2).map(|genre| GENRES[genre].to_owned()).collect()
    }

    /// Most lie in a folder of their genre, every tenth directly in the root.
    fn home(&self, library: LibraryId) -> Home {
        let own = format!("{} ({})", self.title, self.year);
        let folder = if self.index % 10 == 9 { own.into() } else { PathBuf::from(&self.genres()[0]).join(own) };
        // The root has the id of its library.
        Home { root: RootId(library.0), folder, is_shared: false }
    }

    fn tags(&self) -> Vec<String> {
        let tag = match self.index % 40 {
            7 => "Film night",
            19 => "Lent out",
            _ => return Vec::new(),
        };
        vec![tag.to_owned()]
    }

    fn attention(&self) -> Vec<AttentionFlag> {
        let flag = match self.gap {
            Some(Gap::Damaged) => Some(AttentionFlag::DamagedVideo),
            Some(Gap::Match) => Some(AttentionFlag::Unidentified),
            Some(Gap::Poster) => Some(AttentionFlag::MissingPoster),
            Some(Gap::Nfo) => Some(AttentionFlag::MissingNfo),
            Some(Gap::Backdrop) => Some(AttentionFlag::MissingFanart),
            _ => None,
        };
        flag.into_iter().chain((self.missing_episodes > 0).then_some(AttentionFlag::MissingEpisodes)).collect()
    }

    fn finish(self, row: TitleRow) -> DemoTitle {
        let resolution = match self.resolution {
            Resolution::P2160 => "2160p",
            Resolution::P1080 => "1080p",
            Resolution::P720 => "720p",
            _ => "576p",
        };
        let words = self.title.replace(['\'', ':', '&'], "");
        let words = words.split_whitespace().collect::<Vec<_>>().join(".");
        let mut title = Title::new(row, format!("{words}.{}.{resolution}.BluRay.x264-GRP.mkv", self.year));
        title.name_differs = self.gap == Some(Gap::Name);
        title.spine = title.poster().map(|_| spine_colors(&self.art));
        DemoTitle { title, art: self.art }
    }
}

fn facts(count: usize, first: &[&str], shows: bool) -> Vec<Facts> {
    let names = names(count, first);
    names.into_iter().enumerate().map(|(index, title)| fact(index, count, title, shows)).collect()
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "small invented numbers")]
fn fact(index: usize, count: usize, title: String, shows: bool) -> Facts {
    let mut random = Random::new((index * 101 + count) as u32);
    let chance = random.next() * 5214.;
    let gap = match (index, shows) {
        (5 | 20, false) => Some(Gap::Poster),
        (11, false) => Some(Gap::Match),
        (17, false) => Some(Gap::Nfo),
        (23, false) | (4, true) => Some(Gap::Damaged),
        (0..26, false) => None,
        _ => [(38., Gap::Match), (150., Gap::Poster), (214., Gap::Nfo), (332., Gap::Name), (480., Gap::Backdrop)]
            .into_iter()
            .find(|(limit, _)| chance < *limit)
            .map(|(_, gap)| gap),
    };
    let year = 1948 + (random.next().sqrt() * 78.) as u16;
    let runtime = 74 + (random.next() * random.next() * 110.) as u32;
    let palette = random.below(PALETTES.len());
    let scene = random.below(SCENE_COUNT);
    let font = random.below(art::FONTS.len());
    let title_on_top = random.next() > 0.5;
    let director = person(&mut random);
    random.next();
    let resolution = [
        Resolution::P2160,
        Resolution::P1080,
        Resolution::P1080,
        Resolution::P1080,
        Resolution::P720,
        Resolution::P576,
    ][random.below(6)];
    let rating = ((4.8 + random.next() * 4.2) * 10.).round() as f32 / 10.;
    let size = ((1.2 + random.next() * 18.) * 1e9) as u64;
    let seasons = 1 + random.below(6) as u32;
    let missing_episodes = if shows && random.next() < 0.3 { 1 + random.below(5) as u32 } else { 0 };
    let art =
        PosterArt { seed: (index + count) as u32, palette, scene, font, title_on_top, title: title.clone(), director };
    Facts { index, title, gap, year, runtime, rating, resolution, size, seasons, missing_episodes, art }
}

pub fn names(count: usize, first: &[&str]) -> Vec<String> {
    let mut random = Random::new(u32::try_from(count * 17 + first.len()).unwrap_or_default());
    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::with_capacity(count);
    for index in 0..count {
        let mut name = first.get(index).map_or_else(String::new, |name| (*name).to_owned());
        while name.is_empty() || seen.contains(&name) {
            let kind = random.next();
            let (adjective, noun, other) = (random.word(ADJECTIVES), random.word(NOUNS), random.word(NOUNS));
            name = match kind {
                ..0.3 => format!("The {adjective} {noun}"),
                0.3..0.45 => format!("{adjective} {noun}"),
                0.45..0.58 => format!("{noun} of the {adjective} {other}"),
                0.58..0.7 => format!("Der {} {}", random.word(GERMAN_ADJECTIVES), random.word(GERMAN_NOUNS)),
                0.7..0.73 => format!("{noun} and {other}"),
                0.73..0.92 => format!("The {noun} {other}"),
                _ => format!("{adjective} {noun} {}", 2 + random.below(3)),
            };
            if seen.len() > 1500 && seen.contains(&name) {
                name = format!("{name}: {adjective}");
            }
            if seen.len() > 3500 && seen.contains(&name) {
                name = format!("{name} {other}");
            }
        }
        seen.insert(name.clone());
        names.push(name);
    }
    names
}

fn spine_colors(art: &PosterArt) -> SpineColors {
    let [sky, deep, light, spot, title] = PALETTES[art.palette].map(rgb);
    let (background, ink) = match art.seed % 3 {
        0 => (deep, light),
        1 => (sky, if luminance(sky) > 0.32 { deep } else { title }),
        _ => (art::mix(sky, deep, 0.5), light),
    };
    SpineColors { background, band: spot, ink: readable(ink, background) }
}
