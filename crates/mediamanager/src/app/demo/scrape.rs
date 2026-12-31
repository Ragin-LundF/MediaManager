//! Invented answers of the metadata providers: candidates for a file, and images for a title.

use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Global, Task};
use mm_app::{Error, ProviderError, Result, SearchListener, SearchQuery, SearchStep};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind, EMBEDDED};
use mm_domain::ids::{ItemRef, ShowId};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{AlbumKind, MatchReason, MusicFacts, SearchResult};

use super::art::{self, PALETTES, PosterArt, SCENE_COUNT};
use super::{movie, tv};
use crate::app::backend::online::Source;
use crate::app::i18n;
use crate::app::library_data::{ImageBytes, LibraryData};
use crate::app::title::Title;

/// What goes wrong: `none`, `key`, `offline`, `limit`, `searching` or `comparing`, see [`super::link::Link::state`].
pub struct State(pub Option<String>);

impl Global for State {}

impl State {
    fn problem(cx: &App) -> Result<()> {
        let problem = match cx.global::<Self>().0.as_deref() {
            Some("key") => ProviderError::MissingKey,
            Some("offline") => ProviderError::Offline,
            Some("limit") => ProviderError::RateLimited,
            _ => return Ok(()),
        };
        Err(Error::Provider(problem))
    }

    pub fn is(state: &str, cx: &App) -> bool {
        cx.global::<Self>().0.as_deref() == Some(state)
    }
}

/// With the state `searching` the answer never comes, and with `comparing` only its titles.
pub fn asked(
    answer: Result<Vec<SearchResult>>,
    listener: &SearchListener,
    cx: &App,
) -> Task<Result<Vec<SearchResult>>> {
    listener(SearchStep::Searching(Provider::MusicBrainz));
    if State::is("searching", cx) {
        listener(SearchStep::Found(0));
        listener(SearchStep::Searching(Provider::Discogs));
        return cx.background_spawn(std::future::pending());
    }
    if State::is("comparing", cx) {
        let mut results = answer.unwrap_or_default();
        for result in &mut results {
            result.reasons.truncate(2);
        }
        let count = results.len();
        listener(SearchStep::Results(results));
        listener(SearchStep::Comparing(count));
        return cx.background_spawn(std::future::pending());
    }
    listener(answer.as_ref().map_or(SearchStep::Failed, |results| SearchStep::Found(results.len())));
    Task::ready(answer)
}

pub fn suggestions(item: ItemRef, cx: &App) -> Result<Vec<SearchResult>> {
    State::problem(cx)?;
    let (_, title) = LibraryData::global(cx).find(item).ok_or(Error::NotFound)?;
    if State::is("none", cx) {
        return Ok(Vec::new());
    }
    if title.is_music() {
        let artist = title.artist().map(|(_, name)| name);
        return Ok(music_results(id_of(item), title.name(), artist, title.year().unwrap_or(1984)));
    }
    Ok(results(id_of(item), title.name(), title.year().unwrap_or(1984)))
}

pub fn search(item: ItemRef, query: &SearchQuery, cx: &App) -> Result<Vec<SearchResult>> {
    State::problem(cx)?;
    if query.title.to_lowercase().contains("zzz") {
        return Ok(Vec::new());
    }
    if let ItemRef::Album(_) = item
        && query.title.contains("discogs.com")
    {
        let name = LibraryData::global(cx).find(item).map_or_default(|(_, title)| title.name().to_owned());
        let mut result = music_results(id_of(item), &name, query.artist.as_deref(), 1984).remove(0);
        result.reasons.clear();
        result.music = Some(MusicFacts {
            note: Some("CD, Album, Limited Edition + DVD".to_owned()),
            edition_title: Some(format!("{name} (Limited Edition)")),
            ..MusicFacts::default()
        });
        return Ok(vec![result]);
    }
    if matches!(item, ItemRef::Album(_) | ItemRef::Artist(_)) {
        return Ok(music_results(id_of(item), &query.title, query.artist.as_deref(), query.year.unwrap_or(1984)));
    }
    let id = i64::from(query.title.bytes().map(u32::from).sum::<u32>()) + super::MOVIES.0 * 100_000;
    Ok(results(id, &query.title, query.year.unwrap_or(1984)))
}

fn results(id: i64, title: &str, year: u16) -> Vec<SearchResult> {
    use MatchReason::{RuntimeDiffers, RuntimeFits, SameTitle, SimilarTitle, YearDiffers, YearFits};
    let last_word = title.split(' ').next_back().unwrap_or(title);
    let plots = movie::PLOTS;
    let language = usize::from(i18n::is_german());
    let all = [
        (title.to_owned(), year, vec![SameTitle, YearFits, RuntimeFits], 0.98),
        (title.to_owned(), year - 21, vec![SameTitle, YearDiffers, RuntimeDiffers], 0.7),
        (format!("{last_word} Rising"), year + 2, vec![SimilarTitle, YearDiffers], 0.5),
        (format!("The Other {last_word}"), year, vec![SimilarTitle, YearFits], 0.4),
        (format!("{last_word} & Co"), year + 9, vec![SimilarTitle, YearDiffers], 0.3),
    ];
    let count = 3 + usize::try_from(id % 3).unwrap_or_default();
    let results =
        all.into_iter().take(count).enumerate().map(|(variant, (title, year, reasons, score))| SearchResult {
            id: ExternalId { provider: Provider::Tmdb, value: format!("{id}{variant}") },
            original_title: None,
            year: Some(year),
            overview: Some(plots[variant % 2][language].to_owned()),
            poster_url: Some(format!("demo:poster/{id}/{variant}/{title}")),
            title,
            score,
            reasons,
            music: None,
        });
    results.collect()
}

/// Albums by `artist`, or artists.
fn music_results(id: i64, name: &str, artist: Option<&str>, year: u16) -> Vec<SearchResult> {
    use MatchReason::{
        ArtistDiffers, LengthsFit, SameArtist, SameTitle, SimilarTitle, TracksDiffer, TracksFit, YearFits,
    };
    let album = |title: String, year, artist: &str, kinds: &[AlbumKind], tracks, discs, reasons| {
        let facts = MusicFacts {
            artist: Some(artist.to_owned()),
            kinds: kinds.to_vec(),
            tracks: Some(tracks),
            discs: Some(discs),
            ..MusicFacts::default()
        };
        (title, Some(year), facts, reasons)
    };
    let person = |title: String, note: &str, country: &str, reasons| {
        let facts =
            MusicFacts { note: Some(note.to_owned()), country: Some(country.to_owned()), ..MusicFacts::default() };
        (title, None, facts, reasons)
    };
    let all = match artist {
        Some(artist) => vec![
            album(
                name.to_owned(),
                year,
                artist,
                &[AlbumKind::Album],
                12,
                1,
                vec![SameTitle, SameArtist, YearFits, TracksFit, LengthsFit],
            ),
            album(
                format!("{name} (Live)"),
                year + 3,
                artist,
                &[AlbumKind::Album, AlbumKind::Live],
                21,
                2,
                vec![SimilarTitle, SameArtist, TracksDiffer],
            ),
            album(
                name.to_owned(),
                year,
                "The Other Band",
                &[AlbumKind::Ep],
                5,
                1,
                vec![SameTitle, ArtistDiffers, TracksDiffer],
            ),
        ],
        None => vec![
            person(name.to_owned(), "harbour brass band", "NO", vec![SameTitle]),
            person(name.to_owned(), "electronic duo", "PT", vec![SameTitle]),
            person(format!("{name} Trio"), "", "CA", vec![SimilarTitle]),
        ],
    };
    let provider = if artist.is_some() { Provider::MusicBrainzReleaseGroup } else { Provider::MusicBrainzArtist };
    let results = all.into_iter().enumerate().map(|(variant, (title, year, music, reasons))| SearchResult {
        id: ExternalId { provider: provider.clone(), value: format!("{id}{variant}") },
        // Not every one has a picture.
        poster_url: (variant != 2).then(|| format!("demo:cover/{id}/{variant}/{title}")),
        title,
        original_title: None,
        year,
        overview: None,
        score: 0.9,
        reasons,
        music: Some(music),
    });
    results.collect()
}

const SIZES: [(u32, u32); 3] = [(2000, 3000), (1400, 2100), (1000, 1500)];

pub fn artwork(item: ItemRef, cx: &App) -> Result<Vec<ArtworkCandidate>> {
    State::problem(cx)?;
    let owner = match item {
        ItemRef::Season(id) => ItemRef::Show(ShowId(id.0 / tv::SEASONS)),
        ItemRef::Episode(id) => ItemRef::Show(ShowId(id.0 / tv::EPISODES)),
        item => item,
    };
    let known = LibraryData::global(cx).find(owner).map(|(_, title)| title);
    if known.is_some_and(|title| title.has(crate::app::title::Gap::Match)) {
        return Err(Error::NoMatch);
    }
    if State::is("none", cx) {
        return Ok(Vec::new());
    }
    // A set shows the art of its first movie.
    let id = match item {
        ItemRef::MovieSet(set) => {
            let set = movie::sets().into_iter().find(|known| known.id == set);
            set.and_then(|set| set.movies.first().map(|movie| movie.0)).ok_or(Error::NoMatch)?
        }
        _ => id_of(owner),
    };
    let name = known.map_or_default(Title::name);
    let image = |kind, path: &str, variant: usize, (width, height), language: Option<&str>| ArtworkCandidate {
        kind,
        provider: Provider::Tmdb,
        url: format!("demo:{path}/{id}/{variant}/{name}"),
        preview_url: None,
        width: Some(width),
        height: Some(height),
        language: language.map(str::to_owned),
        votes: 0,
    };
    if matches!(item, ItemRef::Album(_) | ItemRef::Artist(_)) {
        let covers =
            (0..11).map(|at| image(ArtworkKind::Poster, "cover", at, [(1200, 1200), (600, 600)][at % 2], None));
        let wide = (0..4).map(|at| image(ArtworkKind::Fanart, "backdrop", at, (1920, 1080), None));
        return Ok(covers
            .chain(wide)
            .enumerate()
            .map(|(at, image)| {
                let is_inside = matches!(item, ItemRef::Album(_)) && at < 2;
                let provider = if is_inside { Provider::Other(EMBEDDED.to_owned()) } else { Provider::TheAudioDb };
                ArtworkCandidate { provider, votes: if is_inside { 9 } else { 0 }, ..image }
            })
            .collect());
    }
    let language = |variant| match variant {
        0..5 => Some("de"),
        5..10 => Some("en"),
        _ => None,
    };
    let posters = (0..14).map(|at| image(ArtworkKind::Poster, "poster", at, SIZES[at % 3], language(at)));
    let wide = |kind| {
        (0..9).map(move |at| image(kind, "backdrop", at, if at % 3 == 1 { (1920, 1080) } else { (3840, 2160) }, None))
    };
    Ok(match item {
        ItemRef::Season(_) => posters.collect(),
        ItemRef::Episode(_) => wide(ArtworkKind::Thumb).collect(),
        _ => posters.chain(wide(ArtworkKind::Fanart)).collect(),
    })
}

/// Paints a picture that [`suggestions`] or [`artwork`] offered, or loads a file of the user.
pub fn picture(source: &Source, arts: &HashMap<i64, PosterArt>) -> Option<ImageBytes> {
    let url = match source {
        Source::Url(url) => url,
        Source::File(path) => return std::fs::read(path).ok().map(ImageBytes::Encoded),
    };
    let mut parts = url.strip_prefix("demo:")?.splitn(4, '/');
    let (kind, id, variant, title) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let mut art = arts.get(&id.parse().ok()?)?.clone();
    let variant: usize = variant.parse().ok()?;
    if variant > 0 {
        art.seed += u32::try_from(variant).ok()? * 31;
        art.palette = (art.palette + variant * 3) % PALETTES.len();
        art.scene = (art.scene + variant * 5) % SCENE_COUNT;
        art.font = (art.font + variant) % art::FONTS.len();
        art.title_on_top = variant.is_multiple_of(2);
    }
    if !title.is_empty() {
        title.clone_into(&mut art.title);
    }
    Some(ImageBytes::Svg(match kind {
        "backdrop" => art.backdrop_svg(),
        "cover" => art.cover_svg(),
        _ => art.svg(),
    }))
}

fn id_of(item: ItemRef) -> i64 {
    match item {
        ItemRef::Movie(id) => id.0,
        ItemRef::MovieSet(id) => id.0,
        ItemRef::Show(id) => id.0,
        ItemRef::Season(id) => id.0,
        ItemRef::Episode(id) => id.0,
        ItemRef::Artist(id) => id.0,
        ItemRef::Album(id) => id.0,
        ItemRef::Track(id) => id.0,
    }
}
