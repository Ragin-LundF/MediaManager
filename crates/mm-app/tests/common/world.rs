//! Providers with invented titles, images from memory and a trash in a temp folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mm_app::{DownloadedImage, FileError, ImageError, ImageKind, ProviderError, SearchQuery, Services};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Person, PersonRole, Provider, Rating};
use mm_domain::movies::{MovieMetadata, SetMovie, SetReference};
use mm_domain::scraped::{
    MatchReason, ScrapedEpisode, ScrapedMovie, ScrapedMovieSet, ScrapedSeason, ScrapedShow, SearchResult,
};
use mm_domain::tv::{AlternativeOrder, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, SeasonMetadata, ShowMetadata};
use mm_files::{Existing, LibraryRoot};
use mm_providers::{
    ArtworkProvider, ArtworkTarget, Discogs, MovieProvider, MovieSetProvider, MusicBrainz, MusicProvider, Numbering,
    OpenSubtitles, RatingProvider, ScrapeLocale, ShowProvider, TheAudioDb, Trakt,
};

type Answer<T> = Result<T, ProviderError>;

#[derive(Clone, Default)]
pub struct World(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    movies: Vec<ScrapedMovie>,
    tmdb_shows: Vec<ScrapedShow>,
    tvmaze_shows: Vec<ScrapedShow>,
    tvdb_movies: Vec<ScrapedMovie>,
    tvdb_shows: Vec<ScrapedShow>,
    /// Alternative orders of any show.
    orders: Vec<(AlternativeOrder, Numbering)>,
    /// What fanart.tv has for any title, and for seasons by number.
    fanart: ScrapedShow,
    /// What OMDb has, by id at IMDb.
    omdb: Vec<(String, Vec<Rating>)>,
    /// Sources that answer with an error, for that many requests.
    broken: Vec<(Provider, ProviderError, usize)>,
    /// The sources that were asked for a title, with the id.
    requests: Vec<(Provider, ExternalId)>,
    sets: Vec<ScrapedMovieSet>,
    downloads: Vec<String>,
    /// What is behind a link; the others are tiny images whose content is their link.
    images: Vec<(String, DownloadedImage)>,
    /// Downloads with this in their link wait.
    held: Option<&'static str>,
    /// The title with this id is on its way until it is let go.
    held_title: Option<String>,
    /// Ids of the titles that were asked for.
    asked: Vec<String>,
    /// Ids of the sets whose movies were asked for alone.
    asked_lists: Vec<String>,
    /// Requests that get no answer before there is a connection again.
    offline: usize,
    trash: Vec<PathBuf>,
    is_trash_full: bool,
    /// What the trash still takes, if it has a limit.
    trash_room: Option<usize>,
    is_write_broken: bool,
    has_no_trash: bool,
    /// Where the music services are.
    music: Option<String>,
    audio_db: Option<String>,
    busy_pause: Duration,
    /// Where Trakt is.
    trakt: Option<String>,
    /// Where OpenSubtitles is.
    subtitles: Option<String>,
}

pub fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

pub fn picture(kind: ArtworkKind, url: &str) -> ArtworkCandidate {
    ArtworkCandidate {
        kind,
        provider: Provider::Tmdb,
        url: url.to_owned(),
        preview_url: None,
        width: None,
        height: None,
        language: None,
        votes: 0,
    }
}

pub fn actor(name: &str) -> Person {
    Person {
        name: name.to_owned(),
        role: PersonRole::Actor,
        character: None,
        image_url: Some(format!("https://images.test/{name}.jpg")),
        ids: Vec::new(),
    }
}

pub fn movie(tmdb: &str, title: &str, year: u16) -> ScrapedMovie {
    ScrapedMovie {
        metadata: MovieMetadata {
            title: title.to_owned(),
            year: Some(year),
            plot: Some(format!("What happens in {title}.")),
            ids: vec![id(Provider::Tmdb, tmdb)],
            ..MovieMetadata::default()
        },
        artwork: vec![
            picture(ArtworkKind::Poster, &format!("https://images.test/{tmdb}-poster.jpg")),
            picture(ArtworkKind::Fanart, &format!("https://images.test/{tmdb}-fanart.jpg")),
        ],
    }
}

pub fn in_set(mut movie: ScrapedMovie, tmdb: &str, name: &str) -> ScrapedMovie {
    movie.metadata.set = Some(SetReference { name: name.to_owned(), plot: None, ids: vec![id(Provider::Tmdb, tmdb)] });
    movie
}

/// `episodes`: season, number and title.
pub fn show(id: ExternalId, title: &str, year: u16, episodes: &[(u32, u32, &str)]) -> ScrapedShow {
    let mut seasons: Vec<u32> = episodes.iter().map(|(season, ..)| *season).collect();
    seasons.dedup();
    ScrapedShow {
        metadata: ShowMetadata {
            title: title.to_owned(),
            year: Some(year),
            plot: Some(format!("What happens in {title}.")),
            ids: vec![id],
            ..ShowMetadata::default()
        },
        artwork: vec![picture(ArtworkKind::Poster, "https://images.test/show.jpg")],
        seasons: seasons
            .into_iter()
            .map(|number| ScrapedSeason {
                number,
                metadata: SeasonMetadata { title: format!("Part {number}"), ..SeasonMetadata::default() },
                artwork: vec![picture(ArtworkKind::Poster, &format!("https://images.test/season{number}.jpg"))],
            })
            .collect(),
        episodes: episodes
            .iter()
            .map(|(season, episode, title)| ScrapedEpisode {
                numbers: EpisodeNumbers {
                    aired: Some(EpisodeNumber { season: *season, episode: *episode }),
                    ..EpisodeNumbers::default()
                },
                metadata: EpisodeMetadata { title: (*title).to_owned(), ..EpisodeMetadata::default() },
                artwork: vec![picture(ArtworkKind::Thumb, &format!("https://images.test/{season}x{episode}.jpg"))],
            })
            .collect(),
    }
}

impl World {
    pub fn add_movie(&self, movie: ScrapedMovie) {
        self.0.lock().unwrap().movies.push(movie);
    }

    pub fn change_movies(&self, change: impl FnOnce(&mut Vec<ScrapedMovie>)) {
        change(&mut self.0.lock().unwrap().movies);
    }

    pub fn add_set(&self, set: ScrapedMovieSet) {
        self.0.lock().unwrap().sets.push(set);
    }

    pub fn change_sets(&self, change: impl FnOnce(&mut Vec<ScrapedMovieSet>)) {
        change(&mut self.0.lock().unwrap().sets);
    }

    pub fn asked_lists(&self) -> Vec<String> {
        self.0.lock().unwrap().asked_lists.clone()
    }

    pub fn add_image(&self, url: &str, image: DownloadedImage) {
        self.0.lock().unwrap().images.push((url.to_owned(), image));
    }

    /// Downloads with this in their link wait until they may go on.
    pub fn hold_downloads(&self, held: Option<&'static str>) {
        self.0.lock().unwrap().held = held;
    }

    /// The answer about the title with this id, to a search for this name, or about the movies of a set (`list 7`) waits.
    pub fn hold_title(&self, id: &str) {
        self.0.lock().unwrap().held_title = Some(id.to_owned());
    }

    pub fn let_go(&self) {
        self.0.lock().unwrap().held_title = None;
    }

    pub fn wait_for_title(&self, id: &str) {
        while !self.0.lock().unwrap().asked.iter().any(|asked| asked == id) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn times_asked(&self, id: &str) -> usize {
        self.0.lock().unwrap().asked.iter().filter(|asked| *asked == id).count()
    }

    pub fn wait_until_asked(&self, id: &str, times: usize) {
        while self.times_asked(id) < times {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    async fn on_its_way(&self, id: &str) {
        self.0.lock().unwrap().asked.push(id.to_owned());
        while self.0.lock().unwrap().held_title.as_deref() == Some(id) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    pub fn wait_for_download(&self) {
        while self.downloads().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The next requests fail.
    pub fn go_offline(&self, requests: usize) {
        self.0.lock().unwrap().offline = requests;
    }

    fn connect(&self) -> Answer<()> {
        let mut state = self.0.lock().unwrap();
        if state.offline == 0 {
            return Ok(());
        }
        state.offline -= 1;
        Err(ProviderError::Offline)
    }

    pub fn add_tmdb_show(&self, show: ScrapedShow) {
        self.0.lock().unwrap().tmdb_shows.push(show);
    }

    pub fn replace_tmdb_show(&self, show: ScrapedShow) {
        self.0.lock().unwrap().tmdb_shows = vec![show];
    }

    pub fn add_tvmaze_show(&self, show: ScrapedShow) {
        self.0.lock().unwrap().tvmaze_shows.push(show);
    }

    pub fn add_tvdb_movie(&self, movie: ScrapedMovie) {
        self.0.lock().unwrap().tvdb_movies.push(movie);
    }

    pub fn change_tvdb_movies(&self, change: impl FnOnce(&mut Vec<ScrapedMovie>)) {
        change(&mut self.0.lock().unwrap().tvdb_movies);
    }

    pub fn add_tvdb_show(&self, show: ScrapedShow) {
        self.0.lock().unwrap().tvdb_shows.push(show);
    }

    /// `episodes`: the id of each episode, with its season and number.
    pub fn set_order(&self, order: AlternativeOrder, seasons: &[(u32, &str)], episodes: &[(&str, u32, u32)]) {
        let numbering = Numbering {
            seasons: seasons.iter().map(|(season, name)| (*season, (*name).to_owned())).collect(),
            episodes: episodes
                .iter()
                .map(|(id, season, episode)| ((*id).to_owned(), EpisodeNumber { season: *season, episode: *episode }))
                .collect(),
        };
        let mut state = self.0.lock().unwrap();
        state.orders.retain(|(known, _)| *known != order);
        state.orders.push((order, numbering));
    }

    pub fn set_fanart(&self, images: ScrapedShow) {
        self.0.lock().unwrap().fanart = images;
    }

    pub fn rate(&self, imdb: &str, ratings: &[(Provider, f32, f32)]) {
        let rating = |(provider, value, max): &(Provider, f32, f32)| Rating {
            provider: provider.clone(),
            value: *value,
            max: *max,
            votes: 0,
        };
        let ratings = (imdb.to_owned(), ratings.iter().map(rating).collect());
        let mut state = self.0.lock().unwrap();
        state.omdb.retain(|(id, _)| id != imdb);
        state.omdb.push(ratings);
    }

    pub fn break_source(&self, provider: Provider, error: ProviderError) {
        self.interrupt(provider, error, usize::MAX);
    }

    /// The next requests to this source fail.
    pub fn interrupt(&self, provider: Provider, error: ProviderError, requests: usize) {
        self.0.lock().unwrap().broken.push((provider, error, requests));
    }

    /// The sources that were asked for a title, with the id.
    pub fn requests(&self) -> Vec<(Provider, String)> {
        let requests = std::mem::take(&mut self.0.lock().unwrap().requests);
        requests.into_iter().map(|(source, id)| (source, id.value)).collect()
    }

    fn request(&self, provider: &Provider, id: &ExternalId) -> Answer<()> {
        let mut state = self.0.lock().unwrap();
        state.requests.push((provider.clone(), id.clone()));
        let broken = state.broken.iter_mut().find(|(broken, _, requests)| broken == provider && *requests > 0);
        broken.map_or(Ok(()), |(_, error, requests)| {
            *requests -= 1;
            Err(*error)
        })
    }

    pub fn set_audio_db(&self, url: &str) {
        self.0.lock().unwrap().audio_db = Some(url.to_owned());
    }

    pub fn set_busy_pause(&self, pause: Duration) {
        self.0.lock().unwrap().busy_pause = pause;
    }

    pub fn set_music(&self, url: &str) {
        self.0.lock().unwrap().music = Some(url.to_owned());
    }

    pub fn set_trakt(&self, url: &str) {
        self.0.lock().unwrap().trakt = Some(url.to_owned());
    }

    pub fn set_subtitles(&self, url: &str) {
        self.0.lock().unwrap().subtitles = Some(url.to_owned());
    }

    pub fn downloads(&self) -> Vec<String> {
        self.0.lock().unwrap().downloads.clone()
    }

    /// The files are on a network drive without a trash.
    pub fn lose_trash(&self) {
        self.0.lock().unwrap().has_no_trash = true;
    }

    /// Files that are replaced go to the trash, but the new ones do not get there.
    pub fn break_writes(&self) {
        self.0.lock().unwrap().is_write_broken = true;
    }

    /// The trash takes nothing any more.
    pub fn fill_trash(&self) {
        self.0.lock().unwrap().is_trash_full = true;
    }

    /// The trash takes this many files and no more.
    pub fn limit_trash(&self, room: usize) {
        self.0.lock().unwrap().trash_room = Some(room);
    }

    /// Names of the files and folders in the trash, sorted.
    pub fn trash(&self) -> Vec<String> {
        let state = self.0.lock().unwrap();
        let names = state.trash.iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }
}

#[async_trait]
impl Services for World {
    fn movies(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        let is_there = matches!(provider, Provider::Tmdb | Provider::Tvdb) && key.is_some();
        is_there.then(|| Arc::new(Fake(self.clone(), provider.clone())) as _)
    }

    fn movie_sets(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        (*provider == Provider::Tmdb && key.is_some()).then(|| Arc::new(Fake(self.clone(), Provider::Tmdb)) as _)
    }

    fn shows(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        let is_there =
            *provider == Provider::Tvmaze || matches!(provider, Provider::Tmdb | Provider::Tvdb) && key.is_some();
        is_there.then(|| Arc::new(Fake(self.clone(), provider.clone())) as _)
    }

    fn artwork(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ArtworkProvider>> {
        (*provider == Provider::FanartTv && key.is_some()).then(|| Arc::new(self.clone()) as _)
    }

    fn ratings(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn RatingProvider>> {
        (*provider == Provider::Omdb && key.is_some()).then(|| Arc::new(self.clone()) as _)
    }

    fn music(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MusicProvider>> {
        if *provider == Provider::Discogs {
            let url = self.0.lock().unwrap().music.clone()?;
            return Some(Arc::new(Discogs::at(key?, &url).unwrap()));
        }
        if *provider == Provider::TheAudioDb {
            let url = self.0.lock().unwrap().audio_db.clone()?;
            return Some(Arc::new(TheAudioDb::at(key, &url).unwrap()));
        }
        let url = self.0.lock().unwrap().music.clone()?;
        (*provider == Provider::MusicBrainz).then(|| Arc::new(MusicBrainz::at(&url)) as _)
    }

    fn busy_pause(&self) -> Duration {
        self.0.lock().unwrap().busy_pause
    }

    fn trakt(&self, app: &str) -> Answer<Trakt> {
        let url = self.0.lock().unwrap().trakt.clone().ok_or(ProviderError::Offline)?;
        Trakt::at(app, &url, &url)
    }

    fn subtitles(&self, secrets: &str) -> Answer<OpenSubtitles> {
        let url = self.0.lock().unwrap().subtitles.clone().ok_or(ProviderError::Offline)?;
        OpenSubtitles::at(secrets, &url)
    }

    /// The content is the link.
    async fn download_subtitle(&self, url: &str) -> Result<Vec<u8>, ImageError> {
        self.0.lock().unwrap().downloads.push(url.to_owned());
        Ok(url.as_bytes().to_vec())
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        self.0.lock().unwrap().downloads.push(url.to_owned());
        while self.0.lock().unwrap().held.is_some_and(|held| url.contains(held)) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        if let Some((_, image)) = self.0.lock().unwrap().images.iter().find(|(known, _)| known == url) {
            return Ok(image.clone());
        }
        Ok(DownloadedImage { bytes: url.as_bytes().to_vec(), kind: ImageKind::Jpeg, width: 1, height: 1 })
    }

    fn write(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        if self.0.lock().unwrap().has_no_trash && root.resolve(path)?.exists() {
            return Err(FileError::NoTrash("test".to_owned()));
        }
        if self.0.lock().unwrap().is_write_broken {
            self.move_to_trash(root, path)?;
            return Err(FileError::TargetExists);
        }
        root.write(path, content, Existing::Replace)
    }

    fn place(&self, root: &LibraryRoot, path: &Path, source: &Path) -> Result<(), FileError> {
        self.write(root, path, &fs::read(source)?)
    }

    /// Nothing may reach the trash of whoever runs the tests.
    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        let path = root.resolve(path)?;
        if self.0.lock().unwrap().is_trash_full {
            return Err(FileError::Trash("full".to_owned()));
        }
        if self.0.lock().unwrap().has_no_trash {
            return Err(FileError::NoTrash("test".to_owned()));
        }
        if let Some(room) = &mut self.0.lock().unwrap().trash_room {
            *room = room.checked_sub(1).ok_or_else(|| FileError::Trash("full".to_owned()))?;
        }
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
        self.0.lock().unwrap().trash.push(path);
        Ok(())
    }
}

struct Fake(World, Provider);

fn result(id: &ExternalId, title: &str, year: Option<u16>, query: &SearchQuery) -> Option<SearchResult> {
    let words = |text: &str| text.to_lowercase();
    if !words(title).contains(&words(&query.title)) {
        return None;
    }
    let mut reasons =
        vec![if words(title) == words(&query.title) { MatchReason::SameTitle } else { MatchReason::SimilarTitle }];
    if query.year.is_some() {
        reasons.push(if year == query.year { MatchReason::YearFits } else { MatchReason::YearDiffers });
    }
    Some(SearchResult { reasons, ..found(id, title, year) })
}

fn found(id: &ExternalId, title: &str, year: Option<u16>) -> SearchResult {
    SearchResult {
        id: id.clone(),
        title: title.to_owned(),
        original_title: None,
        year,
        overview: None,
        poster_url: None,
        score: 1.0,
        reasons: Vec::new(),
        music: None,
    }
}

impl Fake {
    fn shows(&self) -> Vec<ScrapedShow> {
        let state = self.0.0.lock().unwrap();
        match self.1 {
            Provider::Tvmaze => state.tvmaze_shows.clone(),
            Provider::Tvdb => state.tvdb_shows.clone(),
            _ => state.tmdb_shows.clone(),
        }
    }

    fn movies(&self) -> Vec<ScrapedMovie> {
        let state = self.0.0.lock().unwrap();
        if self.1 == Provider::Tvdb { state.tvdb_movies.clone() } else { state.movies.clone() }
    }
}

#[async_trait]
impl MovieProvider for Fake {
    fn provider(&self) -> Provider {
        self.1.clone()
    }

    async fn search_movies(&self, query: &SearchQuery, _: &ScrapeLocale) -> Answer<Vec<SearchResult>> {
        self.0.connect()?;
        self.0.on_its_way(&query.title).await;
        let movies = self.movies().into_iter().map(|movie| movie.metadata);
        Ok(movies.filter_map(|movie| result(&movie.ids[0], &movie.title, movie.year, query)).collect())
    }

    async fn lookup_movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Answer<SearchResult> {
        let movie = self.movie(id, locale).await?.metadata;
        Ok(found(&movie.ids[0], &movie.title, movie.year))
    }

    async fn movie(&self, id: &ExternalId, _: &ScrapeLocale) -> Answer<ScrapedMovie> {
        self.0.connect()?;
        self.0.request(&self.1, id)?;
        let movie = self.movies().into_iter().find(|movie| movie.metadata.ids.contains(id));
        self.0.on_its_way(&id.value).await;
        movie.ok_or(ProviderError::NotFound)
    }

    async fn movie_artwork(&self, id: &ExternalId, locale: &ScrapeLocale) -> Answer<Vec<ArtworkCandidate>> {
        Ok(self.movie(id, locale).await?.artwork)
    }
}

#[async_trait]
impl MovieSetProvider for Fake {
    async fn search_sets(&self, query: &SearchQuery, _: &ScrapeLocale) -> Answer<Vec<SearchResult>> {
        let state = self.0.0.lock().unwrap();
        Ok(state.sets.iter().filter_map(|set| result(&set.ids[0], &set.name, None, query)).collect())
    }

    async fn movie_set(&self, id: &ExternalId, _: &ScrapeLocale) -> Answer<ScrapedMovieSet> {
        let set = self.0.0.lock().unwrap().sets.iter().find(|set| set.ids.contains(id)).cloned();
        self.0.on_its_way(&id.value).await;
        set.ok_or(ProviderError::NotFound)
    }

    async fn set_movies(&self, id: &ExternalId, _: &ScrapeLocale) -> Answer<Vec<SetMovie>> {
        self.0.0.lock().unwrap().asked_lists.push(id.value.clone());
        self.0.on_its_way(&format!("list {}", id.value)).await;
        let state = self.0.0.lock().unwrap();
        let set = state.sets.iter().find(|set| set.ids.contains(id));
        set.map(|set| set.movies.clone()).ok_or(ProviderError::NotFound)
    }
}

#[async_trait]
impl ShowProvider for Fake {
    fn provider(&self) -> Provider {
        self.1.clone()
    }

    async fn search_shows(&self, query: &SearchQuery, _: &ScrapeLocale) -> Answer<Vec<SearchResult>> {
        let shows = self.shows().into_iter().map(|show| show.metadata);
        Ok(shows.filter_map(|show| result(&show.ids[0], &show.title, show.year, query)).collect())
    }

    async fn lookup_show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Answer<SearchResult> {
        let show = self.show(id, locale).await?.metadata;
        Ok(found(&show.ids[0], &show.title, show.year))
    }

    async fn show(&self, id: &ExternalId, _: &ScrapeLocale) -> Answer<ScrapedShow> {
        self.0.request(&self.1, id)?;
        let show = self.shows().into_iter().find(|show| show.metadata.ids.contains(id));
        self.0.on_its_way(&id.value).await;
        show.ok_or(ProviderError::NotFound)
    }

    async fn orders(&self, _: &ExternalId) -> Answer<Vec<AlternativeOrder>> {
        let state = self.0.0.lock().unwrap();
        Ok(state.orders.iter().map(|(order, _)| order.clone()).filter(|order| order.provider == self.1).collect())
    }

    async fn numbering(&self, _: &ExternalId, id: &str) -> Answer<Numbering> {
        let state = self.0.0.lock().unwrap();
        let order = state.orders.iter().find(|(order, _)| order.provider == self.1 && order.id == id);
        order.map(|(_, numbering)| numbering.clone()).ok_or(ProviderError::NotFound)
    }

    async fn show_artwork(&self, _: &ExternalId, _: ArtworkTarget, _: &ScrapeLocale) -> Answer<Vec<ArtworkCandidate>> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl ArtworkProvider for World {
    async fn movie_artwork(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<Vec<ArtworkCandidate>> {
        Ok(self.show_artwork(ids, locale).await?.artwork)
    }

    async fn set_artwork(&self, _: &str, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<Vec<ArtworkCandidate>> {
        self.movie_artwork(ids, locale).await
    }

    async fn show_artwork(&self, ids: &[ExternalId], _: &ScrapeLocale) -> Answer<ScrapedShow> {
        self.request(&Provider::FanartTv, &ids[0])?;
        Ok(self.0.lock().unwrap().fanart.clone())
    }

    async fn artist_artwork(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Answer<Vec<ArtworkCandidate>> {
        self.movie_artwork(ids, locale).await
    }
}

#[async_trait]
impl RatingProvider for World {
    async fn ratings(&self, imdb: &str) -> Answer<Vec<Rating>> {
        self.request(&Provider::Omdb, &id(Provider::Imdb, imdb))?;
        let state = self.0.lock().unwrap();
        let known = state.omdb.iter().find(|(id, _)| id == imdb);
        known.map(|(_, ratings)| ratings.clone()).ok_or(ProviderError::NotFound)
    }
}
