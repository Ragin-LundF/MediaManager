//! What the tags and names of its tracks say about an album.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use mm_domain::files::FileRole;
use mm_domain::metadata::ExternalId;
use mm_domain::music::{TagProblem, Track, VARIOUS_ARTISTS, artist_key};
use regex::Regex;

use crate::names;

/// `Title (Disc 2)`, `Title [CD2: Live]`, `Title - CD 2`, `Title Disc 2`
static DISC_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    names::pattern(concat!(
        r"(?i)^(.*[^\s\-:,])[\s\-:,]*",
        r"(?:[(\[{]\s*(?:cd|disc|disk)[\s.#]*([0-9]{1,3})(?:[^0-9)\]}][^)\]}]*)?[)\]}]|[\s,:](?:cd|disc|disk)[\s.#]*([0-9]{1,3}))\s*$",
    ))
});
/// `[2003] Title`, `(2003) Title`, `2003 - Title`
static YEAR_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    names::pattern(r"^\s*(?:[\[(]((?:19|20)[0-9]{2})[\])][\s._-]*|((?:19|20)[0-9]{2})\s*-\s+)(\S.*)$")
});
/// `Title (2003)`, `Title [2003]`
static YEAR_LAST: LazyLock<Regex> = LazyLock::new(|| names::pattern(r"^(.*\S)\s*[\[(]((?:19|20)[0-9]{2})[\])]\s*$"));
/// `01 Title`, `01. Title`, `1-01 Title`
static TRACK_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| names::pattern(r"^(?:[0-9]{1,2}-)?([0-9]{1,3})(?:[\s._)\-]|$)"));

/// `1-01 Title`, `101 Title`: disc and number
static DISC_AND_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| names::pattern(r"^(?:([0-9]{1,2})-([0-9]{2,3})|([1-9])([0-9]{2}))(?:[^0-9]|$)"));

/// Taken from tags and names; the NFO file goes first where it says something else.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AlbumFacts {
    pub title: String,
    pub year: Option<u16>,
    pub artist: String,
    pub genres: Vec<String>,
    pub labels: Vec<String>,
    pub ids: Vec<ExternalId>,
    pub tag_problems: Vec<TagProblem>,
}

/// Sets disc, number and title of the tracks: from the tags, else from the names.
pub fn name_tracks(tracks: &mut [Track]) {
    for track in tracks {
        let file = track.files.iter().find(|file| file.role == FileRole::Audio);
        let stem = file.and_then(|file| file.path.file_stem()).map(|stem| stem.to_string_lossy().into_owned());
        let stem = stem.unwrap_or_default();
        let by_folder = file.and_then(|file| file.part).map(u32::from);
        let by_album = || track.tags.album.as_deref().and_then(|album| split_disc(album).1);
        track.disc = track.tags.disc.or(by_folder).or_else(by_album);
        let by_name = || TRACK_NUMBER.captures(&stem)?.get(1)?.as_str().parse().ok();
        track.number = track.tags.number.or_else(by_name);
        track.title = track.tags.title.clone().unwrap_or(stem);
    }
}

/// Tracks whose tags lack the disc belong to the only one that the others name, unless their numbers are taken there.
/// When none has a disc, the file names can say it. `tracks` are all of an album and went through [`name_tracks`].
pub fn fill_in_disc(tracks: &mut [Track]) {
    if tracks.iter().all(|track| track.disc.is_none())
        && let Some(places) = places_in_names(tracks)
    {
        for (track, (disc, number)) in tracks.iter_mut().zip(places) {
            (track.disc, track.number) = (Some(disc), Some(number));
        }
        return;
    }
    let mut discs = tracks.iter().filter(|track| track.disc.is_some());
    // Beside the folder of a disc lie tracks of another one.
    let only = discs.next().and_then(|track| track.tags.disc);
    if only.is_none() || discs.any(|track| track.tags.disc != only) {
        return;
    }
    let numbers = |is_known: bool| {
        tracks.iter().filter(move |track| track.disc.is_some() == is_known).filter_map(|track| track.number)
    };
    let mut taken: HashSet<_> = numbers(true).collect();
    if numbers(false).all(|number| taken.insert(number)) {
        for track in tracks {
            track.disc = only;
        }
    }
}

/// Disc and number of all tracks by their file names, if there is no doubt: all have them, no tag says another number, no
/// place is taken twice, and the discs count from 1 without a gap. Else `101` is just a high number.
fn places_in_names(tracks: &[Track]) -> Option<Vec<(u32, u32)>> {
    let place = |track: &Track| {
        let file = track.files.iter().find(|file| file.role == FileRole::Audio)?;
        let stem = file.path.file_stem()?.to_str()?;
        let captures = DISC_AND_NUMBER.captures(stem)?;
        let part = |one, other| captures.get(one).or_else(|| captures.get(other))?.as_str().parse().ok();
        let (disc, number) = (part(1, 3)?, part(2, 4)?);
        (number > 0 && track.tags.number.is_none_or(|known| known == number)).then_some((disc, number))
    };
    let places: Vec<(u32, u32)> = tracks.iter().map(place).collect::<Option<_>>()?;
    let discs: BTreeSet<_> = places.iter().map(|(disc, _)| *disc).collect();
    let is_clear = discs.len() > 1
        && discs.iter().copied().eq(1..=u32::try_from(discs.len()).ok()?)
        && places.iter().collect::<HashSet<_>>().len() == places.len();
    is_clear.then_some(places)
}

/// `tracks` went through [`name_tracks`] and [`fill_in_disc`]. `folder` is empty for tracks directly in the root.
#[must_use]
pub fn album_facts(folder: &Path, tracks: &[Track]) -> AlbumFacts {
    let titles: Vec<&str> = tracks.iter().filter_map(|track| track.tags.album.as_deref()).map(title_of).collect();
    let folder = folder.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    let (folder_title, folder_year) = split_year(&folder);
    let title = most_common(titles.iter().copied()).map_or(folder_title, |(title, _)| title);
    AlbumFacts {
        title: title.to_owned(),
        year: most_common(tracks.iter().filter_map(|track| track.tags.year)).map(|(year, _)| year).or(folder_year),
        artist: artist_of(tracks).unwrap_or(VARIOUS_ARTISTS).to_owned(),
        genres: unique(tracks.iter().flat_map(|track| &track.tags.genres)),
        labels: unique(tracks.iter().filter_map(|track| track.tags.label.as_ref())),
        ids: shared_ids(tracks),
        tag_problems: tag_problems(tracks, &titles),
    }
}

/// Whether loose tracks are one album: all name the same. What cannot be read does not count.
#[must_use]
pub fn share_an_album(tracks: &[Track]) -> bool {
    let keys: Option<HashSet<_>> =
        readable(tracks).map(|track| track.tags.album.as_deref().map(|album| names::folded(title_of(album)))).collect();
    keys.is_some_and(|keys| keys.len() == 1)
}

fn readable(tracks: &[Track]) -> impl Iterator<Item = &Track> {
    tracks.iter().filter(|track| track.audio.is_some())
}

/// The album artist of most tracks, else the one artist of all.
fn artist_of(tracks: &[Track]) -> Option<&str> {
    let album_artists = tracks.iter().filter_map(|track| track.tags.album_artist.as_deref());
    let count = album_artists.clone().count();
    if let Some((artist, same)) = most_common_by(album_artists, |artist| artist_key(artist)) {
        return (same * 2 > count).then_some(artist);
    }
    let mut artists = tracks.iter().filter_map(|track| track.tags.artist.as_deref());
    let first = artists.next()?;
    artists.all(|artist| artist_key(artist) == artist_key(first)).then_some(first)
}

fn tag_problems(tracks: &[Track], titles: &[&str]) -> Vec<TagProblem> {
    let discs: HashSet<_> = tracks.iter().filter_map(|track| track.disc).collect();
    let mut places = HashSet::new();
    let twins = readable(tracks).filter(|track| track.number.is_some() && !places.insert((track.disc, track.number)));
    let (twins, unknown_twins): (Vec<_>, Vec<_>) = twins.partition(|track| track.disc.is_some());
    let lacks_disc = !discs.is_empty() && readable(tracks).any(|track| track.disc.is_none());
    let is_from_names = |track: &Track| track.disc.is_some() && track.tags.disc.is_none();
    let has_album_artist = readable(tracks).all(|track| track.tags.album_artist.is_some());
    let albums: HashSet<_> = titles.iter().map(|title| names::folded(title)).collect();
    let found = [
        (TagProblem::DiscUnknown, lacks_disc || !unknown_twins.is_empty()),
        (TagProblem::DiscNotInTags, discs.len() > 1 && readable(tracks).any(is_from_names)),
        (TagProblem::SameNumber, !twins.is_empty()),
        (TagProblem::TrackNumber, readable(tracks).any(|track| track.tags.number.is_none())),
        (TagProblem::AlbumName, titles.is_empty() && readable(tracks).next().is_some()),
        (TagProblem::AlbumArtist, !has_album_artist && artist_of(tracks).is_none()),
        (TagProblem::SeveralAlbums, albums.len() > 1),
        (TagProblem::Unreadable, tracks.iter().any(|track| track.audio.is_none())),
    ];
    found.into_iter().filter_map(|(problem, is_there)| is_there.then_some(problem)).collect()
}

/// Tracks of a compilation can carry different ids; then none is the one of the album.
fn shared_ids(tracks: &[Track]) -> Vec<ExternalId> {
    let mut ids: Vec<ExternalId> = Vec::new();
    let mut unclear = HashSet::new();
    for id in tracks.iter().flat_map(|track| &track.tags.ids) {
        match ids.iter().find(|known| known.provider == id.provider) {
            Some(known) if known.value != id.value => _ = unclear.insert(id.provider.clone()),
            Some(_) => {}
            None => ids.push(id.clone()),
        }
    }
    ids.retain(|id| !unclear.contains(&id.provider));
    ids
}

/// The album without its disc.
#[must_use]
pub fn title_of(album: &str) -> &str {
    split_disc(album).0
}

fn split_disc(album: &str) -> (&str, Option<u32>) {
    let Some(captures) = DISC_SUFFIX.captures(album) else { return (album.trim(), None) };
    let disc = captures.get(2).or_else(|| captures.get(3)).and_then(|number| number.as_str().parse().ok());
    (captures.get(1).map_or(album, |title| title.as_str()).trim(), disc)
}

fn split_year(folder: &str) -> (&str, Option<u16>) {
    let found = |title: Option<regex::Match<'_>>, year: Option<regex::Match<'_>>| {
        (title.map_or("", |title| title.as_str()).len(), year.and_then(|year| year.as_str().parse().ok()))
    };
    if let Some(captures) = YEAR_FIRST.captures(folder) {
        let (length, year) = found(captures.get(3), captures.get(1).or_else(|| captures.get(2)));
        return (folder[folder.len() - length..].trim_end(), year);
    }
    if let Some(captures) = YEAR_LAST.captures(folder) {
        let (length, year) = found(captures.get(1), captures.get(2));
        return (folder[..length].trim_start(), year);
    }
    (folder, None)
}

fn unique<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    values.filter(|value| seen.insert(names::folded(value))).cloned().collect()
}

fn most_common<T: Copy + Eq + std::hash::Hash>(values: impl Iterator<Item = T>) -> Option<(T, usize)> {
    most_common_by(values, |value| *value)
}

/// The first of those that are there most often.
fn most_common_by<T: Copy, K: Eq + std::hash::Hash>(
    values: impl Iterator<Item = T>,
    key: impl Fn(&T) -> K,
) -> Option<(T, usize)> {
    let mut counts: HashMap<K, (T, usize, usize)> = HashMap::new();
    for (place, value) in values.enumerate() {
        counts.entry(key(&value)).or_insert((value, 0, place)).1 += 1;
    }
    let best = counts.into_values().max_by_key(|(_, count, place)| (*count, std::cmp::Reverse(*place)))?;
    Some((best.0, best.1))
}

#[cfg(test)]
mod tests {
    use mm_domain::files::MediaFile;
    use mm_domain::ids::{MediaFileId, RootId, Timestamp, TrackId};
    use mm_domain::music::{AudioFormat, TrackTags};

    use super::*;

    fn track(path: &str, part: Option<u8>, tags: TrackTags) -> Track {
        let file = MediaFile {
            id: MediaFileId::NEW,
            root_id: RootId(1),
            path: path.into(),
            role: FileRole::Audio,
            size: 1,
            modified: Timestamp(1),
            part,
            version: None,
            info: None,
            missing: false,
        };
        let audio = AudioFormat {
            name: "FLAC".to_owned(),
            lossless: true,
            duration_seconds: 1,
            bitrate: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
        };
        let title = String::new();
        Track {
            id: TrackId::NEW,
            album_id: None,
            root_id: RootId(1),
            disc: None,
            number: None,
            title,
            tags,
            audio: Some(audio),
            files: vec![file],
        }
    }

    fn tags(album: &str, artist: &str, number: u32) -> TrackTags {
        let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        TrackTags { album: some(album), artist: some(artist), number: Some(number), ..TrackTags::default() }
    }

    #[test]
    fn a_disc_at_the_end_is_not_part_of_the_title() {
        for (album, title, disc) in [
            ("Long Night (Disc 2)", "Long Night", Some(2)),
            ("Long Night [CD1: Live]", "Long Night", Some(1)),
            ("Long Night - CD 3", "Long Night", Some(3)),
            ("Long Night Disc 1", "Long Night", Some(1)),
            ("Long Night, Vol. 2", "Long Night, Vol. 2", None),
            ("Disc 1", "Disc 1", None),
            ("Long Night (Deluxe)", "Long Night (Deluxe)", None),
            ("Discord 2", "Discord 2", None),
        ] {
            assert_eq!(split_disc(album), (title, disc), "{album}");
        }
    }

    #[test]
    fn the_year_of_a_folder_is_not_part_of_the_title() {
        for (folder, title, year) in [
            ("[2003] Long Night", "Long Night", Some(2003)),
            ("(2003) Long Night", "Long Night", Some(2003)),
            ("2003 - Long Night", "Long Night", Some(2003)),
            ("Long Night (2003)", "Long Night", Some(2003)),
            ("1984", "1984", None),
            ("2112 Live", "2112 Live", None),
        ] {
            assert_eq!(split_year(folder), (title, year), "{folder}");
        }
    }

    #[test]
    fn disc_and_number_come_from_names_when_the_tags_lack_them() {
        let mut tracks = [
            track("A/Disc 2/03 - Song.mp3", Some(2), TrackTags::default()),
            track("A/1-07 Other.mp3", None, tags("A (Disc 4)", "X", 9)),
            track("A/99Balloons.mp3", None, TrackTags::default()),
        ];
        name_tracks(&mut tracks);
        let places: Vec<_> = tracks.iter().map(|track| (track.disc, track.number, track.title.as_str())).collect();
        assert_eq!(
            places,
            [(Some(2), Some(3), "03 - Song"), (Some(4), Some(9), "1-07 Other"), (None, None, "99Balloons")]
        );
    }

    #[test]
    fn each_track_has_its_own_disc_problem() {
        let on = |disc, number| TrackTags { disc, ..tags("N", "X", number) };
        let found = |tracks: &[(&str, Option<u8>, TrackTags)]| {
            let mut tracks: Vec<_> = tracks.iter().map(|(path, part, tags)| track(path, *part, tags.clone())).collect();
            name_tracks(&mut tracks);
            fill_in_disc(&mut tracks);
            let discs: Vec<_> = tracks.iter().map(|track| track.disc).collect();
            (discs, album_facts(Path::new("N"), &tracks).tag_problems)
        };
        let some = |discs: &[u32]| discs.iter().copied().map(Some).collect::<Vec<_>>();

        // A copy does not make the discs of the others unknown.
        let copy =
            [("1.mp3", None, on(Some(1), 1)), ("1 (1).mp3", None, on(Some(1), 1)), ("2.mp3", None, on(Some(2), 1))];
        assert_eq!(found(&copy), (some(&[1, 1, 2]), vec![TagProblem::SameNumber]));
        // Nor does a disc number that is missing here and there.
        let gap = [("1.mp3", None, on(Some(1), 1)), ("2.mp3", None, on(None, 2))];
        assert_eq!(found(&gap), (some(&[1, 1]), Vec::new()));
        let clash = [("1.mp3", None, on(Some(1), 1)), ("1b.mp3", None, on(None, 1))];
        assert_eq!(found(&clash), (vec![Some(1), None], vec![TagProblem::DiscUnknown]));
        let two = [("1.mp3", None, on(Some(1), 1)), ("2.mp3", None, on(Some(2), 1)), ("3.mp3", None, on(None, 3))];
        assert_eq!(found(&two), (vec![Some(1), Some(2), None], vec![TagProblem::DiscUnknown]));
        let beside = [("1.mp3", None, on(None, 1)), ("Disc 2/2.mp3", Some(2), on(None, 2))];
        assert_eq!(found(&beside), (vec![None, Some(2)], vec![TagProblem::DiscUnknown]));

        let folders = [
            ("Disc 1/1.mp3", Some(1), on(None, 1)),
            ("Disc 2/1.mp3", Some(2), on(None, 1)),
            ("Disc 3/1.mp3", Some(3), on(None, 1)),
        ];
        assert_eq!(found(&folders), (some(&[1, 2, 3]), vec![TagProblem::DiscNotInTags]));
        let names = ["N (Disc 1)", "N (Disc 2)", "N (Disc 3)"].map(|album| (album, None, tags(album, "X", 1)));
        assert_eq!(found(&names), (some(&[1, 2, 3]), vec![TagProblem::DiscNotInTags]));
    }

    #[test]
    fn file_names_say_the_disc_only_without_a_doubt() {
        let found = |tracks: &[(&str, Option<u32>)]| {
            let tags = |number| TrackTags { number, ..TrackTags::default() };
            let mut tracks: Vec<_> = tracks.iter().map(|(path, number)| track(path, None, tags(*number))).collect();
            name_tracks(&mut tracks);
            fill_in_disc(&mut tracks);
            tracks.iter().map(|track| (track.disc, track.number)).collect::<Vec<_>>()
        };
        let on = |disc, number| (Some(disc), Some(number));
        assert_eq!(found(&[("1-01 A.mp3", Some(1)), ("2-01.mp3", None)]), [on(1, 1), on(2, 1)]);
        assert_eq!(
            found(&[("101 A.mp3", None), ("102 B.mp3", Some(2)), ("201.mp3", None)]),
            [on(1, 1), on(1, 2), on(2, 1)]
        );
        for doubt in [
            // The tags say it is number 101.
            [("101 A.mp3", Some(101)), ("201 B.mp3", Some(201))],
            [("101 A.mp3", None), ("102 B.mp3", None)],
            [("101 A.mp3", None), ("301 B.mp3", None)],
            [("101 A.mp3", None), ("101 B.mp3", None)],
            [("100 A.mp3", None), ("200 B.mp3", None)],
            [("101 A.mp3", None), ("2001 B.mp3", None)],
            [("101 A.mp3", None), ("B.mp3", None)],
        ] {
            assert!(found(&doubt).iter().all(|(disc, _)| disc.is_none()), "{doubt:?}");
        }
    }

    #[test]
    fn problems_of_tags_are_found() {
        let problems = |mut tracks: Vec<Track>| {
            name_tracks(&mut tracks);
            fill_in_disc(&mut tracks);
            let facts = album_facts(Path::new("Rock/[2003] Long Night"), &tracks);
            (facts.title, facts.artist, facts.tag_problems)
        };
        let is =
            |title: &str, artist: &str, found: &[TagProblem]| (title.to_owned(), artist.to_owned(), found.to_vec());

        let one_folder = vec![track("1.mp3", None, tags("N", "X", 1)), track("1b.mp3", None, tags("N", "X", 1))];
        assert_eq!(problems(one_folder), is("N", "X", &[TagProblem::DiscUnknown]));

        let folders = vec![
            track("a/1.mp3", Some(1), tags("N (Disc 1)", "The X", 1)),
            track("b/1.mp3", Some(2), tags("N (Disc 2)", "X", 1)),
        ];
        assert_eq!(problems(folders), is("N", "The X", &[TagProblem::DiscNotInTags]));

        let compilation = vec![track("1.mp3", None, tags("N", "X", 1)), track("2.mp3", None, tags("N", "Y", 2))];
        assert_eq!(problems(compilation), is("N", VARIOUS_ARTISTS, &[TagProblem::AlbumArtist]));

        let mixed = vec![track("1.mp3", None, tags("N", "X", 1)), track("2.mp3", None, tags("M", "X", 2))];
        assert_eq!(problems(mixed), is("N", "X", &[TagProblem::SeveralAlbums]));

        let mut bare = track("1.mp3", None, TrackTags::default());
        bare.tags.artist = Some("X".to_owned());
        assert_eq!(problems(vec![bare]), is("Long Night", "X", &[TagProblem::TrackNumber, TagProblem::AlbumName]));
    }
}
