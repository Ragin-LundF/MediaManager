//! Asks the music services. `MusicBrainz` tells which album or artist it is; the others only fill up what is empty, and
//! find something to choose from when it knows nothing.

use std::sync::Arc;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::LockableField;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{Album, Artist, TagProblem, Track, VARIOUS_ARTISTS};
use mm_domain::scraped::{MatchReason, ScrapedAlbum, ScrapedArtist, SearchResult};
use mm_providers::{
    ArtworkProvider, MusicProvider, ProviderError, QueryTrack, ScrapeLocale, SearchQuery, SearchStep, base_title,
    clear_album, is_same_artist, report,
};
use mm_scan::music::artist_key;

use super::{by_id, year_of};
use crate::Error;
use crate::app::Core;
use crate::edit::Fields;
use crate::items::Scope;
use crate::scrape::outages::{Answers, Outages};
use crate::scrape::{Title, best};

/// So many artists of one name get a picture. The user sees no more of them at once.
const MOST_PICTURES: usize = 5;

type Answer<T> = Result<T, ProviderError>;
/// Sources without an answer that can have one later.
pub type Missed = Vec<(Provider, ErrorCode)>;

pub enum Match<T> {
    Found(Box<T>, Missed),
    /// The user has to pick one, best first.
    Unclear(Vec<SearchResult>),
}

pub struct MusicSources {
    /// In the order in which they fill the fields.
    all: Vec<Arc<dyn MusicProvider>>,
    locale: ScrapeLocale,
    pub outages: Outages,
}

/// An album with all that tells which one it is.
pub struct AlbumFacts {
    pub query: SearchQuery,
    ids: Vec<ExternalId>,
    /// The user locked the ids, so they are right.
    are_ids_locked: bool,
    /// Nobody confirmed them: whoever tagged the files may have been wrong.
    are_ids_of_tags: bool,
    /// The tracks are known well enough to compare them.
    is_certain: bool,
}

impl AlbumFacts {
    pub fn load(core: &Core, album: &Album) -> mm_store::Result<Self> {
        let artist = core.store.artist(album.artist_id)?.map(|artist| artist.metadata.name);
        let is_there = |track: &Track| track.files.iter().any(|file| !file.missing);
        let mut tracks = core.store.tracks(album.id)?;
        tracks.retain(is_there);
        let has = |problem| album.tag_problems.contains(&problem);
        let mut ids = album.metadata.ids.clone();
        if has(TagProblem::SeveralAlbums) {
            // The tags are those of the most tracks, which does not make the folder this album.
            ids.retain(|id| tracks.iter().all(|track| !track.tags.ids.contains(id)));
        }
        let unsure =
            [TagProblem::SeveralAlbums, TagProblem::DiscUnknown, TagProblem::SameNumber, TagProblem::Unreadable];
        let track = |track: Track| QueryTrack {
            disc: track.disc,
            number: track.number,
            title: track.title,
            seconds: track.audio.map(|audio| audio.duration_seconds).filter(|seconds| *seconds > 0),
        };
        let are_ids_locked = album.locked.contains(LockableField::ExternalIds);
        let is_of_tags = |id: &ExternalId| tracks.iter().any(|track| track.tags.ids.contains(id));
        let are_ids_of_tags = !are_ids_locked && ids.iter().filter(|id| !id.provider.is_artist()).all(is_of_tags);
        let query = SearchQuery {
            title: album.metadata.title.clone(),
            year: album.metadata.year,
            artist,
            tracks: tracks.into_iter().map(track).collect(),
            ..SearchQuery::default()
        };
        Ok(Self { query, ids, are_ids_locked, are_ids_of_tags, is_certain: !unsure.into_iter().any(has) })
    }
}

/// An artist with the ids that its albums say it has.
pub struct ArtistFacts {
    pub query: SearchQuery,
    ids: Vec<ExternalId>,
    /// The user locked the ids, so they are right.
    are_ids_locked: bool,
}

impl ArtistFacts {
    pub fn load(core: &Core, artist: &Artist) -> mm_store::Result<Self> {
        let query = SearchQuery { title: artist.metadata.name.clone(), ..SearchQuery::default() };
        if !artist.metadata.ids.is_empty() {
            let are_ids_locked = artist.locked.contains(LockableField::ExternalIds);
            return Ok(Self { query, ids: artist.metadata.ids.clone(), are_ids_locked });
        }
        let mut ids: Vec<ExternalId> = Vec::new();
        let albums = core.store.stored_albums(artist.library_id)?;
        for album in albums.into_iter().filter(|album| album.artist_id == artist.id) {
            let album = core.store.album(album.id)?;
            let of_artist = album.into_iter().flat_map(|album| album.metadata.ids);
            for id in of_artist.filter(|id| id.provider == Provider::MusicBrainzArtist) {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        if ids.len() > 1 {
            // Two artists of one name, or an album that is wrong.
            ids.clear();
        }
        Ok(Self { query, ids, are_ids_locked: false })
    }
}

pub fn is_nobody(artist: &Artist) -> bool {
    artist.metadata.name == VARIOUS_ARTISTS
}

impl MusicSources {
    pub fn new(core: &Core, scope: &Scope) -> Self {
        let find = |provider: &Provider| core.services.music(provider, core.key_of(provider).as_deref());
        Self {
            all: scope.settings.scrape.music_providers.iter().filter_map(find).collect(),
            locale: ScrapeLocale::new(&scope.library.metadata_language, &scope.settings.scrape),
            outages: Outages::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    fn main(&self) -> Option<&dyn MusicProvider> {
        self.all.iter().find(|source| source.provider() == Provider::MusicBrainz).map(AsRef::as_ref)
    }

    fn others(&self, than: Provider) -> impl Iterator<Item = &dyn MusicProvider> {
        self.all.iter().filter(move |source| source.provider() != than).map(AsRef::as_ref)
    }

    pub async fn find_album(&self, facts: &AlbumFacts) -> Answer<Match<ScrapedAlbum>> {
        let Some(main) = self.main() else { return Ok(Match::Unclear(self.search_albums(&facts.query).await?)) };
        let of_ids = known(main.album(&facts.ids, &facts.query, &self.locale).await)?;
        let doubt = match of_ids {
            Some(ScrapedAlbum { doubt: Some(doubt), .. }) if !facts.are_ids_locked => Some(doubt),
            Some(found) => return Ok(self.fill_album(main, found, &facts.query).await),
            None => None,
        };
        let is_certain = facts.is_certain && doubt.is_none();
        let results = with_first(doubt, self.search_albums(&facts.query).await?);
        let Some(clear) = clear_album(&results).filter(|_| is_certain) else { return Ok(Match::Unclear(results)) };
        let found = main.album(std::slice::from_ref(&clear.id), &facts.query, &self.locale).await?;
        Ok(self.fill_album(main, found, &facts.query).await)
    }

    pub async fn find_artist(&self, facts: &ArtistFacts) -> Answer<Match<ScrapedArtist>> {
        let Some(main) = self.main() else { return Ok(Match::Unclear(self.search_artists(&facts.query).await?)) };
        let of_ids = known(main.artist(&facts.ids, &self.locale).await)?;
        let doubt = match of_ids {
            Some(found) if !facts.are_ids_locked && !is_same_artist(&facts.query.title, &found.names) => {
                Some(other_artist(found))
            }
            Some(found) => return Ok(self.fill_artist(main, found).await),
            None => None,
        };
        // A name alone says too little: there are many artists of one name.
        Ok(Match::Unclear(with_first(doubt.flatten(), self.search_artists(&facts.query).await?)))
    }

    /// What the user can choose from for an album: what a search finds, after what its ids wrongly say.
    pub async fn suggest_albums(&self, facts: &AlbumFacts) -> Answer<Vec<SearchResult>> {
        let of_ids = match self.main() {
            Some(main) => {
                report(SearchStep::Searching(main.provider()));
                known(main.album(&facts.ids, &facts.query, &self.locale).await)?
            }
            None => None,
        };
        let doubt = of_ids.and_then(|found| found.doubt);
        if let Some(doubt) = &doubt {
            report(SearchStep::Results(vec![doubt.clone()]));
        }
        Ok(with_first(doubt, self.search_albums(&facts.query).await?))
    }

    /// Like [`Self::suggest_albums`].
    pub async fn suggest_artists(&self, facts: &ArtistFacts) -> Answer<Vec<SearchResult>> {
        let of_ids = match self.main() {
            Some(main) => {
                report(SearchStep::Searching(main.provider()));
                known(main.artist(&facts.ids, &self.locale).await)?
            }
            None => None,
        };
        let other = of_ids.filter(|found| !is_same_artist(&facts.query.title, &found.names));
        Ok(with_first(other.and_then(other_artist), self.search_artists(&facts.query).await?))
    }

    /// What the first source has that finds something.
    pub async fn search_albums(&self, query: &SearchQuery) -> Answer<Vec<SearchResult>> {
        self.search(async |source| source.search_albums(query).await).await
    }

    pub async fn search_artists(&self, query: &SearchQuery) -> Answer<Vec<SearchResult>> {
        self.search(async |source| source.search_artists(query).await).await
    }

    /// All images for the ids of an album or artist, those of the first source first. `is_automatic`: nobody looks at them
    /// before one is taken.
    pub async fn images(&self, core: &Core, of: &Title, is_automatic: bool) -> crate::Result<Vec<ArtworkCandidate>> {
        let mut answers = Answers::new(&self.outages, false);
        let mut found: Option<Vec<ArtworkCandidate>> = None;
        match of {
            Title::Album(album) => {
                let facts = AlbumFacts::load(core, album)?;
                for source in &self.all {
                    let answer = source.album(&facts.ids, &facts.query, &self.locale);
                    let Some(answer) = answers.ask(&source.provider(), answer).await else { continue };
                    if is_automatic && answer.doubt.is_some() && facts.are_ids_of_tags {
                        return Err(Error::NoMatch);
                    }
                    found.get_or_insert_default().extend(answer.artwork);
                }
            }
            Title::Artist(artist) if !is_nobody(artist) => {
                let ids = &artist.metadata.ids;
                let key = core.key_of(&Provider::FanartTv);
                if let Some(images) = core.services.artwork(&Provider::FanartTv, key.as_deref()) {
                    found = answers.ask(&Provider::FanartTv, images.artist_artwork(ids, &self.locale)).await;
                }
                for source in &self.all {
                    let answer = answers.ask(&source.provider(), source.artist(ids, &self.locale)).await;
                    if let Some(answer) = answer {
                        found.get_or_insert_default().extend(answer.artwork);
                    }
                }
            }
            _ => {}
        }
        match (found, answers.first_error()) {
            (Some(found), _) => Ok(found),
            (None, Some(error)) => Err(error.into()),
            (None, None) if self.is_empty() => Err(ProviderError::MissingKey.into()),
            (None, None) => Err(Error::NoMatch),
        }
    }

    /// `MusicBrainz` has no pictures of artists, and without them those of one name look alike.
    /// `images`: fanart.tv, if there is a key.
    pub async fn add_pictures(&self, images: Option<&dyn ArtworkProvider>, artists: &mut [SearchResult]) {
        for artist in artists.iter_mut().take(MOST_PICTURES).filter(|artist| artist.poster_url.is_none()) {
            artist.poster_url = self.picture(images, std::slice::from_ref(&artist.id)).await;
        }
    }

    async fn picture(&self, images: Option<&dyn ArtworkProvider>, ids: &[ExternalId]) -> Option<String> {
        if let Some(images) = images
            && let Ok(found) = images.artist_artwork(ids, &self.locale).await
            && let Some(picture) = picture_in(found)
        {
            return Some(picture);
        }
        let source = self.all.iter().find(|source| source.provider() == Provider::TheAudioDb)?;
        picture_in(source.artist(ids, &self.locale).await.ok()?.artwork)
    }

    async fn search(
        &self,
        ask: impl AsyncFn(&dyn MusicProvider) -> Answer<Vec<SearchResult>>,
    ) -> Answer<Vec<SearchResult>> {
        let main = self.main();
        let mut first_error = None;
        for source in main.into_iter().chain(self.others(Provider::MusicBrainz)) {
            report(SearchStep::Searching(source.provider()));
            let answer = ask(source).await;
            report(answer.as_ref().map_or(SearchStep::Failed, |results| SearchStep::Found(results.len())));
            match answer {
                Ok(results) if results.is_empty() => {}
                Ok(results) => return Ok(best(results)),
                // Without its answer nobody knows whether there is a clear one.
                Err(error) if source.provider() == Provider::MusicBrainz => return Err(error),
                Err(error) => _ = first_error.get_or_insert(error),
            }
        }
        first_error.map_or(Ok(Vec::new()), Err)
    }

    /// The album with this id, whichever source it is from.
    pub async fn album(&self, id: &ExternalId, query: &SearchQuery) -> Answer<ScrapedAlbum> {
        let source = self.source_of(id)?;
        let mut found = source.album(std::slice::from_ref(id), query, &self.locale).await?;
        if source.provider() != Provider::MusicBrainz
            && let Some(main) = self.main()
        {
            // It knows the ids that the others ask with.
            if let Ok(same) = main.album(&found.metadata.ids, query, &self.locale).await {
                found = join_albums(same, found);
            }
        }
        Ok(self.with_others(source, found, query).await.0)
    }

    pub async fn artist(&self, id: &ExternalId) -> Answer<ScrapedArtist> {
        let source = self.source_of(id)?;
        let mut found = source.artist(std::slice::from_ref(id), &self.locale).await?;
        if source.provider() != Provider::MusicBrainz
            && let Some(main) = self.main()
            && let Ok(same) = main.artist(&found.metadata.ids, &self.locale).await
        {
            found = join_artists(same, found);
        }
        Ok(self.artist_with_others(source, found).await.0)
    }

    fn source_of(&self, id: &ExternalId) -> Answer<&dyn MusicProvider> {
        let provider = match id.provider {
            Provider::MusicBrainzAlbum | Provider::MusicBrainzReleaseGroup | Provider::MusicBrainzArtist => {
                Provider::MusicBrainz
            }
            Provider::AudioDbAlbum | Provider::AudioDbArtist => Provider::TheAudioDb,
            Provider::DiscogsMaster | Provider::DiscogsRelease | Provider::DiscogsArtist => Provider::Discogs,
            _ => return Err(ProviderError::UnsupportedId),
        };
        let source = self.all.iter().find(|source| source.provider() == provider);
        source.map(AsRef::as_ref).ok_or(ProviderError::MissingKey)
    }

    async fn fill_album(
        &self,
        of: &dyn MusicProvider,
        found: ScrapedAlbum,
        query: &SearchQuery,
    ) -> Match<ScrapedAlbum> {
        let (found, missed) = self.with_others(of, found, query).await;
        Match::Found(Box::new(found), missed)
    }

    async fn fill_artist(&self, of: &dyn MusicProvider, found: ScrapedArtist) -> Match<ScrapedArtist> {
        let (found, missed) = self.artist_with_others(of, found).await;
        Match::Found(Box::new(found), missed)
    }

    /// With what the other sources know about it, in the order of the settings.
    async fn with_others(
        &self,
        of: &dyn MusicProvider,
        mut found: ScrapedAlbum,
        query: &SearchQuery,
    ) -> (ScrapedAlbum, Missed) {
        let mut answers = Answers::new(&self.outages, true);
        let (title, year, released) = (found.metadata.title.clone(), found.metadata.year, found.metadata.release_date);
        let is_of_discogs = |id: &ExternalId| matches!(id.provider, Provider::DiscogsMaster | Provider::DiscogsRelease);
        if let Some(main) = self.main()
            && self.all.iter().any(|source| source.provider() == Provider::Discogs)
            && !found.metadata.ids.iter().any(is_of_discogs)
        {
            let links = answers.ask(&Provider::MusicBrainz, main.links(&found.metadata.ids)).await;
            found.metadata.ids.extend(links.unwrap_or_default());
        }
        let mut ids = found.metadata.ids.clone();
        let mut first = ScrapedAlbum::default();
        for source in &self.all {
            let provider = source.provider();
            let next = if provider == of.provider() {
                Some(found.clone())
            } else {
                let next = answers.ask(&provider, source.album(&ids, query, &self.locale)).await;
                // The links to Discogs are typed by people, and one source has them from the other.
                let next =
                    next.filter(|next| provider != Provider::Discogs || is_same_title(&next.metadata.title, &title));
                next.inspect(|next| ids.extend(next.metadata.ids.iter().cloned()))
            };
            first = join_albums(first, next.unwrap_or_default());
        }
        let missed = answers.missed();
        // Which album it is, only one of them has told.
        (first.metadata.title, first.metadata.year, first.metadata.release_date) =
            (title, year.or(first.metadata.year), released);
        (first, missed)
    }

    async fn artist_with_others(&self, of: &dyn MusicProvider, found: ScrapedArtist) -> (ScrapedArtist, Missed) {
        let mut answers = Answers::new(&self.outages, true);
        let name = found.metadata.name.clone();
        let mut ids = found.metadata.ids.clone();
        let mut first = ScrapedArtist::default();
        for source in &self.all {
            let provider = source.provider();
            let next = if provider == of.provider() {
                Some(found.clone())
            } else {
                let next = answers.ask(&provider, source.artist(&ids, &self.locale)).await;
                next.inspect(|next| ids.extend(next.metadata.ids.iter().cloned()))
            };
            first = join_artists(first, next.unwrap_or_default());
        }
        first.metadata.name = name;
        (first, answers.missed())
    }
}

/// `None` when the source has nothing for the ids.
fn known<T>(answer: Answer<T>) -> Answer<Option<T>> {
    match answer {
        Err(ProviderError::NotFound | ProviderError::UnsupportedId) => Ok(None),
        found => found.map(Some),
    }
}

fn with_first(first: Option<SearchResult>, mut results: Vec<SearchResult>) -> Vec<SearchResult> {
    results.retain(|result| first.as_ref().is_none_or(|first| first.id != result.id));
    first.into_iter().chain(results).collect()
}

/// To show the user whom the ids mean.
fn other_artist(found: ScrapedArtist) -> Option<SearchResult> {
    let ScrapedArtist { metadata, .. } = found;
    let id = metadata.ids.into_iter().find(|id| id.provider == Provider::MusicBrainzArtist)?;
    let year = year_of(metadata.formed.as_deref());
    Some(SearchResult { score: 0.0, reasons: vec![MatchReason::TitleDiffers], ..by_id(&id, metadata.name, year, None) })
}

fn is_same_title(one: &str, other: &str) -> bool {
    artist_key(base_title(one)) == artist_key(base_title(other))
}

fn picture_in(images: Vec<ArtworkCandidate>) -> Option<String> {
    let picture = images.into_iter().find(|image| image.kind == ArtworkKind::Poster)?;
    Some(picture.preview_url.unwrap_or(picture.url))
}

/// `first` with everything it lacks from `next`.
fn join_albums(first: ScrapedAlbum, mut next: ScrapedAlbum) -> ScrapedAlbum {
    next.metadata.keep_filled(first.metadata);
    let artwork = [first.artwork, next.artwork].concat();
    ScrapedAlbum { metadata: next.metadata, artwork, doubt: None, edition: first.edition.or(next.edition) }
}

fn join_artists(first: ScrapedArtist, mut next: ScrapedArtist) -> ScrapedArtist {
    next.metadata.keep_filled(first.metadata);
    let names = [first.names, next.names].concat();
    ScrapedArtist { metadata: next.metadata, artwork: [first.artwork, next.artwork].concat(), names }
}
