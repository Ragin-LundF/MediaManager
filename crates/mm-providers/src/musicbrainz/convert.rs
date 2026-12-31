use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{AlbumMetadata, ArtistMetadata};
use mm_domain::scraped::{AlbumKind, MatchReason, MusicFacts, ScrapedAlbum, ScrapedArtist, SearchResult};

use super::answers::{Artist, Group, Relation, Release};
use crate::matching::albums::{self, EditionTrack, base_title, can_be_by, compare, contradicts, rank, title_reason};
use crate::matching::{SAME, SIMILAR_TITLE, similarity};
use crate::provider::SearchQuery;
use crate::text::{date, filled};

/// Has the covers of `MusicBrainz` releases, by their ids.
const COVERS_URL: &str = "https://coverartarchive.org/release-group";

/// An album with the editions that were looked at.
#[derive(Debug, Clone)]
pub struct Album {
    pub id: String,
    pub title: String,
    note: Option<String>,
    /// All of them as on the cover: "Foxes & Hounds".
    artist: String,
    /// Every name of its artists.
    artist_names: Vec<String>,
    /// Those of the artists.
    artist_ids: Vec<String>,
    released: Option<String>,
    kinds: Vec<AlbumKind>,
    pub discogs: Option<String>,
    /// Its links were asked for. A search has none.
    pub has_links: bool,
    pub editions: Vec<Edition>,
    /// There are no others.
    pub has_all_editions: bool,
}

#[derive(Debug, Clone)]
pub struct Edition {
    id: String,
    title: String,
    released: Option<String>,
    labels: Vec<String>,
    discs: Vec<Vec<EditionTrack>>,
    discogs: Option<String>,
}

impl Album {
    pub fn new(group: Group) -> Self {
        let artist = group.artist_credit.iter().flat_map(|credit| [credit.name.as_str(), &credit.joinphrase]).collect();
        let mut artist_names = vec![artist];
        for credit in &group.artist_credit {
            artist_names.extend([credit.name.clone(), credit.artist.name.clone()]);
            artist_names.extend(credit.artist.aliases.iter().map(|alias| alias.name.clone()));
        }
        Self {
            artist: artist_names[0].clone(),
            artist_names,
            artist_ids: group.artist_credit.into_iter().map(|credit| credit.artist.id).collect(),
            kinds: kinds(group.primary_type.as_deref(), &group.secondary_types),
            discogs: discogs_id(&group.relations, "/master/"),
            id: group.id,
            title: group.title,
            note: filled(group.disambiguation),
            released: filled(group.first_release_date),
            has_links: false,
            editions: Vec::new(),
            has_all_editions: false,
        }
    }

    /// Whether title and artist are those of the search, so that its tracks decide.
    pub fn has_name(&self, query: &SearchQuery) -> bool {
        let result = self.result(query);
        let has = |reason| result.reasons.contains(&reason);
        has(MatchReason::SameTitle) && has(MatchReason::SameArtist)
    }

    /// The editions with the tracks of the search.
    pub fn fitting(&self, query: &SearchQuery) -> Vec<&Edition> {
        self.editions.iter().filter(|edition| rank(&edition.compare(query)) <= 1).collect()
    }

    /// The edition on disk, if no other one can be it. The same music was often pressed many times, and then nothing
    /// tells which one it is.
    pub fn certain(&self, query: &SearchQuery) -> Option<&Edition> {
        let mut possible = self.editions.iter().filter(|edition| !contradicts(&edition.compare(query)));
        let only = possible.next().filter(|only| rank(&only.compare(query)) <= 1)?;
        (self.has_all_editions && possible.next().is_none()).then_some(only)
    }

    /// Whether this is hardly the album on disk: by somebody else, or with another title and other tracks. One of them
    /// alone is common: titles get "(Deluxe)", and tracks are missing.
    fn is_doubtful(&self, query: &SearchQuery) -> bool {
        if query.artist.as_deref().is_some_and(|artist| !can_be_by(artist, &self.artist_names)) {
            return true;
        }
        let titles = std::iter::once(&self.title).chain(self.editions.iter().map(|edition| &edition.title));
        let is_similar = |title: &String| {
            similarity(&query.title, title) >= SIMILAR_TITLE
                || similarity(base_title(&query.title), base_title(title)) >= SIMILAR_TITLE
        };
        let has_other_tracks = || self.editions.iter().all(|edition| contradicts(&edition.compare(query)));
        !self.editions.is_empty() && !titles.into_iter().any(is_similar) && has_other_tracks()
    }

    pub fn result(&self, query: &SearchQuery) -> SearchResult {
        let best = self.editions.iter().min_by_key(|edition| rank(&edition.compare(query)));
        let mut tracks = best.map_or_default(|edition| edition.compare(query));
        // A live album often has the songs of another one.
        if self.kinds.len() > 1 {
            tracks.retain(|reason| *reason != MatchReason::TrackTitlesFit);
        }
        let mut result = SearchResult {
            id: id(Provider::MusicBrainzReleaseGroup, &self.id),
            title: self.title.clone(),
            original_title: None,
            year: year(self.released.as_deref()),
            overview: None,
            poster_url: Some(format!("{COVERS_URL}/{}/front-250", self.id)),
            score: 0.0,
            reasons: Vec::new(),
            music: Some(MusicFacts {
                artist: filled(Some(self.artist.clone())),
                note: self.note.clone(),
                kinds: self.kinds.clone(),
                tracks: best.map(|edition| count(edition.discs.iter().flatten())),
                discs: best.map(|edition| count(edition.discs.iter())),
                ..MusicFacts::default()
            }),
        };
        let years: Vec<u16> = result.year.into_iter().chain(self.editions.iter().filter_map(Edition::year)).collect();
        albums::rate(&mut result, query, &self.artist_names, &years, tracks);
        result
    }

    /// `edition`: the one on disk, if that is certain.
    pub fn scraped(&self, query: &SearchQuery, edition: Option<&Edition>) -> ScrapedAlbum {
        let first = year(self.released.as_deref());
        // A remaster keeps its year.
        let is_of_edition = |wanted: &u16| self.fitting(query).iter().any(|edition| edition.year() == Some(*wanted));
        let known = edition.and_then(Edition::year).or(query.year.filter(is_of_edition)).or(first);
        let released = [edition.and_then(|edition| edition.released.as_deref()), self.released.as_deref()];
        let released = released.into_iter().flatten().find_map(|text| date(Some(text)));
        let title = edition.map_or(&self.title, |edition| &edition.title);
        // "Dawn (Deluxe Edition)" says more than "Dawn".
        let is_same = base_title(&query.title) != query.title && similarity(base_title(&query.title), title) >= SAME;
        let mut ids = vec![id(Provider::MusicBrainzReleaseGroup, &self.id)];
        if let [artist] = &self.artist_ids[..] {
            ids.push(id(Provider::MusicBrainzArtist, artist));
        }
        ids.extend(edition.map(|edition| id(Provider::MusicBrainzAlbum, &edition.id)));
        ids.extend(edition.and_then(|edition| edition.discogs.as_deref()).map(|id_| id(Provider::DiscogsRelease, id_)));
        ids.extend(self.discogs.as_deref().map(|master| id(Provider::DiscogsMaster, master)));
        let metadata = AlbumMetadata {
            title: if is_same { query.title.clone() } else { title.clone() },
            year: known,
            release_date: released.filter(|date| u16::try_from(date.year()).ok() == known),
            labels: edition.map_or_default(|edition| edition.labels.clone()),
            ids,
            ..AlbumMetadata::default()
        };
        let cover = format!("{COVERS_URL}/{}/front", self.id);
        let artwork = vec![ArtworkCandidate {
            kind: ArtworkKind::Poster,
            provider: Provider::MusicBrainz,
            preview_url: Some(format!("{cover}-500")),
            url: cover,
            width: None,
            height: None,
            language: None,
            votes: 0,
        }];
        let doubt = self.is_doubtful(query).then(|| self.result(query));
        ScrapedAlbum { metadata, artwork, doubt, edition: None }
    }
}

impl Edition {
    pub fn new(release: Release) -> Self {
        let mut labels: Vec<String> = Vec::new();
        for label in release.label_info.into_iter().filter_map(|info| info.label) {
            if !labels.contains(&label.name) {
                labels.push(label.name);
            }
        }
        let is_audio = |track: &super::answers::Track| {
            track.recording.as_ref().is_none_or(|recording| recording.video != Some(true))
        };
        let discs = release.media.into_iter().map(|medium| {
            let tracks = medium.tracks.into_iter().filter(is_audio).map(|track| EditionTrack {
                title: track.title,
                seconds: track.length.and_then(|length| u32::try_from((length + 500) / 1000).ok()),
            });
            tracks.collect()
        });
        Self {
            discs: discs.filter(|disc: &Vec<_>| !disc.is_empty()).collect(),
            id: release.id,
            title: release.title,
            released: filled(release.date),
            labels,
            discogs: discogs_id(&release.relations, "/release/"),
        }
    }

    fn compare(&self, query: &SearchQuery) -> Vec<MatchReason> {
        compare(&query.tracks, &self.discs)
    }

    fn year(&self) -> Option<u16> {
        year(self.released.as_deref())
    }
}

pub fn artist_result(artist: Artist, query: &SearchQuery) -> SearchResult {
    let names = std::iter::once(&artist.name).chain(artist.aliases.iter().map(|alias| &alias.name));
    let score = names.map(|name| similarity(&query.title, name)).fold(0.0, f32::max);
    SearchResult {
        id: id(Provider::MusicBrainzArtist, &artist.id),
        title: artist.name,
        original_title: None,
        year: year(artist.life_span.begin.as_deref()),
        overview: None,
        poster_url: None,
        score,
        reasons: vec![title_reason(score)],
        music: Some(MusicFacts {
            note: filled(artist.disambiguation),
            country: filled(artist.country),
            ..MusicFacts::default()
        }),
    }
}

pub fn artist(artist: Artist) -> ScrapedArtist {
    let aliases = artist.aliases.into_iter().map(|alias| alias.name);
    let names = std::iter::once(artist.name.clone()).chain(aliases).collect();
    let mut ids = vec![id(Provider::MusicBrainzArtist, &artist.id)];
    ids.extend(discogs_id(&artist.relations, "/artist/").map(|value| id(Provider::DiscogsArtist, &value)));
    // The dates of a person are those of a life.
    let is_person = artist.kind.as_deref() == Some("Person");
    let dates = |date: Option<String>| filled(date).filter(|_| !is_person);
    ScrapedArtist {
        metadata: ArtistMetadata {
            name: artist.name,
            sort_name: filled(artist.sort_name),
            formed: dates(artist.life_span.begin),
            disbanded: dates(artist.life_span.end),
            ids,
            ..ArtistMetadata::default()
        },
        artwork: Vec::new(),
        names,
    }
}

pub fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

/// "1991", "1991-09" or "1991-09-24".
fn year(date: Option<&str>) -> Option<u16> {
    date?.get(..4)?.parse().ok()
}

fn count(items: impl Iterator) -> u32 {
    u32::try_from(items.count()).unwrap_or(u32::MAX)
}

/// The number after `place` in a link to Discogs.
fn discogs_id(relations: &[Relation], place: &str) -> Option<String> {
    let links = relations.iter().filter(|relation| relation.kind == "discogs").filter_map(|link| link.url.as_ref());
    links.filter_map(|link| link.resource.split_once(place)).find_map(|(_, rest)| {
        let end = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
        (end > 0).then(|| rest[..end].to_owned())
    })
}

fn kinds(primary: Option<&str>, secondary: &[String]) -> Vec<AlbumKind> {
    let first = match primary {
        Some("Album") => Some(AlbumKind::Album),
        Some("Single") => Some(AlbumKind::Single),
        Some("EP") => Some(AlbumKind::Ep),
        Some(_) => Some(AlbumKind::Other),
        None => None,
    };
    let further = secondary.iter().map(|kind| match kind.as_str() {
        "Live" => AlbumKind::Live,
        "Compilation" => AlbumKind::Compilation,
        "Soundtrack" => AlbumKind::Soundtrack,
        "Remix" | "DJ-mix" => AlbumKind::Remix,
        _ => AlbumKind::Other,
    });
    let mut kinds: Vec<AlbumKind> = Vec::new();
    for kind in first.into_iter().chain(further) {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}
