//! Tells whether an album on disk is a certain release: albums of the same name are common, and so are editions of one
//! album with other tracks.

use mm_domain::music::VARIOUS_ARTISTS;
use mm_domain::scraped::{MatchReason, SearchResult};

use super::titles::{SAME, similarity};
use super::{SIMILAR_TITLE, YEAR_CLOSE_PENALTY};
use crate::provider::{QueryTrack, SearchQuery};
use crate::text::is_generic_name;

/// Encoders and pressings differ a little.
const SECONDS_TOLERANCE: u32 = 5;
/// One track of this many may have another length, e.g. for a hidden one at the end.
const TRACKS_PER_OUTLIER: usize = 10;

/// With fewer tracks the lengths alone fit by chance.
const FEW_TRACKS: usize = 4;

const YEAR_DIFFERS_PENALTY: f32 = 0.15;
const TRACKS_DIFFER_PENALTY: f32 = 0.2;
const LENGTHS_DIFFER_PENALTY: f32 = 0.1;

/// Words in brackets, or after a dash, that name an edition and not another album. "Live" and "Remixes" do.
const EDITION_WORDS: [&str; 16] = [
    "remaster",
    "remastered",
    "deluxe",
    "edition",
    "expanded",
    "anniversary",
    "bonus",
    "reissue",
    "version",
    "explicit",
    "mono",
    "stereo",
    "disc",
    "disk",
    "cd",
    "vinyl",
];

/// One track of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditionTrack {
    pub title: String,
    pub seconds: Option<u32>,
}

/// The title without the edition: "Dawn" for "Dawn (Deluxe Edition)".
#[must_use]
pub fn base_title(title: &str) -> &str {
    let mut title = title.trim();
    while let Some(base) = without_edition(title) {
        title = base;
    }
    title
}

fn without_edition(title: &str) -> Option<&str> {
    let (base, edition) = match title.strip_suffix([')', ']']) {
        Some(inside) => inside.rsplit_once(['(', '['])?,
        None => title.rsplit_once(" - ")?,
    };
    let is_edition = |word: &str| EDITION_WORDS.iter().any(|known| word.eq_ignore_ascii_case(known));
    let names_one = edition.split(|letter: char| !letter.is_alphanumeric()).any(is_edition);
    let base = base.trim_end();
    (names_one && !base.is_empty()).then_some(base)
}

/// Before the names of guests: "Sunrise (feat. Wolves)".
const GUEST_WORDS: [&str; 4] = ["feat.", "feat ", "ft. ", "featuring "];
/// Between the names of a joint artist.
const JOINING_WORDS: [&str; 7] = [" & ", " and ", " und ", " with ", " x ", " vs. ", " vs "];

/// "Sunrise" for "Sunrise (feat. Wolves)".
fn without_guests(name: &str) -> &str {
    let small = name.to_ascii_lowercase();
    let is_start = |at: &usize| *at > 0 && small[..*at].ends_with([' ', '(', '[']);
    let guests = GUEST_WORDS.iter().filter_map(|word| small.find(word)).filter(is_start).min();
    guests.map_or(name, |at| name[..at].trim_end_matches([' ', '(', '[']))
}

/// Whether one of `names` is this artist.
#[must_use]
pub fn is_same_artist(artist: &str, names: &[String]) -> bool {
    let is_same = |name: &String| similarity(without_guests(artist), without_guests(name)) >= SAME;
    names.iter().any(|name| similarity(artist, name) >= SAME || is_same(name))
}

/// Whether an album by an artist with these names can be the one that is by `artist` on disk. One of several artists is
/// enough, and nobody knows how tags name an album by many.
pub fn can_be_by(artist: &str, names: &[String]) -> bool {
    let is_part = |part: &str, of: &str| parts(of).iter().any(|name| similarity(part, name) >= SAME);
    let is_various = |name: &str| similarity(name, VARIOUS_ARTISTS) >= SAME;
    is_same_artist(artist, names)
        || is_various(artist)
        || names.iter().any(|name| is_various(name) || is_part(artist, name) || is_part(name, artist))
}

fn parts(artist: &str) -> Vec<String> {
    let mut artist = artist.to_lowercase();
    for word in GUEST_WORDS.iter().chain(&JOINING_WORDS) {
        artist = artist.replace(word, ";");
    }
    artist.split([',', ';', '/']).map(str::trim).filter(|part| !part.is_empty()).map(ToOwned::to_owned).collect()
}

/// The title of a track without all that rips add: numbers, guests and the edition. `None` when nothing is left that
/// tells songs apart.
fn song(title: &str, number: usize) -> Option<&str> {
    if u32::try_from(number).is_ok_and(|number| is_generic_name(title, number)) {
        return None;
    }
    let title = title.trim_start_matches(|letter: char| !letter.is_alphabetic());
    Some(base_title(without_guests(base_title(title)))).filter(|title| !title.is_empty())
}

/// How well the titles of the tracks fit, as far as both sides have some.
#[derive(PartialEq, Eq)]
enum Songs {
    Same,
    Unclear,
    Different,
}

fn compare_songs(tracks: &[QueryTrack], discs: &[Vec<EditionTrack>]) -> Songs {
    let (mut known, mut same, mut similar) = (0, 0, 0);
    for ((index, track), found) in tracks.iter().enumerate().zip(discs.iter().flatten()) {
        let number = track.number.and_then(|number| usize::try_from(number).ok()).unwrap_or(index + 1);
        let Some((title, found)) = song(&track.title, number).zip(song(&found.title, number)) else { continue };
        let likeness = similarity(title, found);
        // File names have more in them: "Foxes - Sunrise".
        let is_same = likeness >= SAME || contains(title, found);
        known += 1;
        same += usize::from(is_same);
        similar += usize::from(is_same || likeness >= SIMILAR_TITLE);
    }
    if same == tracks.len() {
        Songs::Same
    } else if similar * 2 < known {
        Songs::Different
    } else {
        Songs::Unclear
    }
}

fn contains(title: &str, song: &str) -> bool {
    let letters =
        |text: &str| text.to_lowercase().chars().filter(|letter| letter.is_alphanumeric()).collect::<String>();
    let song = letters(song);
    song.chars().count() >= 4 && letters(title).contains(&song)
}

/// How the tracks on disk compare with those of a release, one list for each disc.
pub fn compare(tracks: &[QueryTrack], discs: &[Vec<EditionTrack>]) -> Vec<MatchReason> {
    let count = discs.iter().map(Vec::len).sum::<usize>();
    if tracks.is_empty() || count == 0 {
        return Vec::new();
    }
    if tracks.len() != count || !is_complete(tracks) || !has_discs(tracks, discs) {
        return vec![MatchReason::TracksDiffer];
    }
    let pairs = tracks.iter().zip(discs.iter().flatten());
    let known = pairs.filter_map(|(track, found)| track.seconds.zip(found.seconds));
    let differences: Vec<u32> = known.map(|(track, found)| track.abs_diff(found)).collect();
    let has_lengths = differences.len() * 2 >= count;
    let outliers = differences.iter().filter(|difference| **difference > SECONDS_TOLERANCE).count();
    let songs = compare_songs(tracks, discs);
    let more = if has_lengths && outliers > count / TRACKS_PER_OUTLIER {
        Some(MatchReason::LengthsDiffer)
    } else if songs == Songs::Different {
        Some(MatchReason::TrackTitlesDiffer)
    } else if has_lengths {
        (count >= FEW_TRACKS || songs == Songs::Same).then_some(MatchReason::LengthsFit)
    } else {
        (songs == Songs::Same).then_some(MatchReason::TrackTitlesFit)
    };
    std::iter::once(MatchReason::TracksFit).chain(more).collect()
}

/// Whether the numbers of each disc have no gap, as far as they are known.
fn is_complete(tracks: &[QueryTrack]) -> bool {
    if tracks.iter().any(|track| track.number.is_none()) {
        return true;
    }
    let mut last = (None, 0);
    tracks.iter().all(|track| {
        let number = track.number.unwrap_or_default();
        let expected = if track.disc == last.0 { last.1 + 1 } else { 1 };
        last = (track.disc, number);
        number == expected
    })
}

/// Whether the discs of the files are those of the release. Files without discs can be of any.
fn has_discs(tracks: &[QueryTrack], discs: &[Vec<EditionTrack>]) -> bool {
    let sizes: Vec<usize> = tracks.chunk_by(|track, next| track.disc == next.disc).map(<[QueryTrack]>::len).collect();
    let found = discs.iter().map(Vec::len).filter(|size| *size > 0);
    sizes.len() == 1 || sizes.into_iter().eq(found)
}

/// The better of two comparisons is the lower one.
pub fn rank(reasons: &[MatchReason]) -> u8 {
    let has = |reason| reasons.contains(&reason);
    if has(MatchReason::LengthsFit) {
        0
    } else if has(MatchReason::TrackTitlesFit) {
        1
    } else if has(MatchReason::LengthsDiffer) || has(MatchReason::TrackTitlesDiffer) {
        3
    } else if has(MatchReason::TracksFit) {
        2
    } else if has(MatchReason::TracksDiffer) {
        4
    } else {
        5
    }
}

/// Whether the tracks speak against it.
pub fn contradicts(tracks: &[MatchReason]) -> bool {
    matches!(rank(tracks), 3 | 4)
}

/// Fills in the score of an album and the reasons for it. `artists`: all names its artist goes by. `years`: when it came
/// out first, and those of its editions. `tracks`: what [`compare`] said.
pub fn rate(
    result: &mut SearchResult,
    query: &SearchQuery,
    artists: &[String],
    years: &[u16],
    tracks: Vec<MatchReason>,
) {
    let title = similarity(&query.title, &result.title).max(similarity(base_title(&query.title), &result.title));
    let mut score = title;
    let mut reasons = vec![title_reason(title)];
    if let Some(wanted) = query.artist.as_deref() {
        let artist = artists.iter().map(|artist| similarity(wanted, artist)).fold(0.0, f32::max);
        score = score.min(artist);
        reasons.push(if artist >= SAME { MatchReason::SameArtist } else { MatchReason::ArtistDiffers });
    }
    // The first year may be far away, while an edition is of the wanted one.
    if let Some(distance) = query.year.and_then(|wanted| years.iter().map(|year| year.abs_diff(wanted)).min()) {
        let (penalty, reason) = match distance {
            0 => (0.0, MatchReason::YearFits),
            1 => (YEAR_CLOSE_PENALTY, MatchReason::YearClose),
            _ => (YEAR_DIFFERS_PENALTY, MatchReason::YearDiffers),
        };
        score -= penalty;
        reasons.push(reason);
    }
    if tracks.contains(&MatchReason::TracksDiffer) {
        score -= TRACKS_DIFFER_PENALTY;
    } else if contradicts(&tracks) {
        score -= LENGTHS_DIFFER_PENALTY;
    }
    reasons.extend(tracks);
    result.score = score.clamp(0.0, 1.0);
    result.reasons = reasons;
}

pub fn title_reason(similarity: f32) -> MatchReason {
    if similarity >= SAME {
        MatchReason::SameTitle
    } else if similarity >= SIMILAR_TITLE {
        MatchReason::SimilarTitle
    } else {
        MatchReason::TitleDiffers
    }
}

/// The album that can be taken without asking the user: the only one of this artist and title whose tracks are those on
/// disk. `None` as well when another one of the same name was not looked at, or may be it too.
#[must_use]
pub fn clear_album(results: &[SearchResult]) -> Option<&SearchResult> {
    let has = |result: &SearchResult, reason| result.reasons.contains(&reason);
    let of_name =
        || results.iter().filter(|result| has(result, MatchReason::SameTitle) && has(result, MatchReason::SameArtist));
    // Everything that nothing speaks against.
    let mut possible = of_name().filter(|result| !contradicts(&result.reasons));
    let only = possible.next()?;
    let is_sure = rank(&only.reasons) <= 1 && !has(only, MatchReason::YearDiffers);
    // A few tracks can be a single, or what is left of the album it is from.
    let tracks = only.music.as_ref().and_then(|music| music.tracks).and_then(|tracks| usize::try_from(tracks).ok());
    let is_alone =
        possible.next().is_none() && (tracks.is_none_or(|tracks| tracks >= FEW_TRACKS) || of_name().count() == 1);
    (is_sure && is_alone).then_some(only)
}

#[cfg(test)]
mod tests {
    use mm_domain::metadata::{ExternalId, Provider};
    use mm_domain::scraped::MusicFacts;

    use super::*;

    fn song_title(disc: u32, number: u32) -> String {
        ["Sunrise", "Bramble", "Den of Thieves"][disc as usize % 3].repeat(number as usize)
    }

    fn on_disk(discs: &[&[u32]]) -> Vec<QueryTrack> {
        let mut tracks = Vec::new();
        for (disc, lengths) in (1..).zip(discs) {
            for (number, seconds) in (1..).zip(*lengths) {
                let title = song_title(disc, number);
                tracks.push(QueryTrack { disc: Some(disc), number: Some(number), title, seconds: Some(*seconds) });
            }
        }
        tracks
    }

    fn release(discs: &[&[u32]]) -> Vec<Vec<EditionTrack>> {
        let track = |(disc, number, seconds): (u32, u32, u32)| EditionTrack {
            title: song_title(disc, number),
            seconds: Some(seconds),
        };
        let disc = |(disc, lengths): (u32, &&[u32])| {
            (1..).zip(*lengths).map(|(number, seconds)| track((disc, number, *seconds))).collect()
        };
        (1..).zip(discs).map(disc).collect()
    }

    fn fits(tracks: &[QueryTrack], discs: &[Vec<EditionTrack>]) -> bool {
        rank(&compare(tracks, discs)) <= 1
    }

    #[test]
    fn an_edition_is_no_other_album() {
        for (title, base) in [
            ("Dawn (Deluxe Edition)", "Dawn"),
            ("Dawn [2011 Remaster] (Disc 2)", "Dawn"),
            ("Dawn - Remastered", "Dawn"),
            ("Dawn (Live)", "Dawn (Live)"),
            ("Dawn - The Remixes", "Dawn - The Remixes"),
            ("(Deluxe)", "(Deluxe)"),
            ("Dawn (Part II)", "Dawn (Part II)"),
        ] {
            assert_eq!(base_title(title), base);
        }
    }

    #[test]
    fn the_same_lengths_are_the_same_album() {
        let ten = [200, 210, 220, 230, 240, 250, 260, 270, 280, 290];
        assert!(fits(&on_disk(&[&ten]), &release(&[&[203, 208, 220, 230, 240, 250, 260, 270, 280, 500]])));
        assert!(!fits(&on_disk(&[&ten]), &release(&[&[203, 208, 220, 230, 240, 250, 260, 270, 350, 500]])));
        assert!(!fits(&on_disk(&[&[200, 210]]), &release(&[&[200, 300]])), "a few tracks have no outlier");
    }

    #[test]
    fn missing_and_further_tracks_are_no_match() {
        let three = release(&[&[200, 210, 220]]);
        assert!(!fits(&on_disk(&[&[200, 210]]), &three));
        assert!(!fits(&on_disk(&[&[200, 210, 220, 230]]), &three));
        let mut with_a_gap = on_disk(&[&[200, 210, 220]]);
        with_a_gap[2].number = Some(4);
        assert!(!fits(&with_a_gap, &three), "a track of a longer edition, but the count of a shorter one");
        assert_eq!(compare(&[], &three), [], "nothing is known, so nothing speaks against it");
    }

    #[test]
    fn discs_have_to_be_the_same_unless_the_files_know_none() {
        let two = release(&[&[200, 210], &[220]]);
        assert!(fits(&on_disk(&[&[200, 210], &[220]]), &two));
        assert!(!fits(&on_disk(&[&[200], &[210, 220]]), &two));
        let mut in_one = on_disk(&[&[200, 210], &[220]]);
        (in_one[2].disc, in_one[2].number) = (Some(1), Some(3));
        assert!(fits(&in_one, &two));
        for track in &mut in_one {
            track.disc = None;
        }
        assert!(fits(&in_one, &two));
    }

    #[test]
    fn without_lengths_all_titles_have_to_fit() {
        let mut disk = on_disk(&[&[200, 210]]);
        let mut found = release(&[&[200, 210]]);
        found[0].iter_mut().for_each(|track| track.seconds = None);
        assert_eq!(compare(&disk, &found), [MatchReason::TracksFit, MatchReason::TrackTitlesFit]);
        disk[1].title = "Something else".to_owned();
        assert_eq!(compare(&disk, &found), [MatchReason::TracksFit]);
    }

    fn named(titles: &[&str]) -> (Vec<QueryTrack>, Vec<Vec<EditionTrack>>) {
        let lengths = vec![200; titles.len()];
        let mut disk = on_disk(&[&lengths]);
        for (track, title) in disk.iter_mut().zip(titles) {
            (*title).clone_into(&mut track.title);
        }
        (disk, release(&[&lengths]))
    }

    #[test]
    fn other_songs_of_the_same_lengths_are_another_album() {
        use MatchReason::{LengthsFit, TrackTitlesDiffer, TracksFit};
        let with = |disk: &[&str], found: &[&str]| {
            let (tracks, _) = named(disk);
            let (found, _) = named(found);
            let song = |track: QueryTrack| EditionTrack { title: track.title, seconds: track.seconds };
            compare(&tracks, &[found.into_iter().map(song).collect()])
        };
        assert_eq!(with(&["My Own", "Song"], &["Completely", "Different"]), [TracksFit, TrackTitlesDiffer]);
        let many = ["Sunrise", "Bramble", "Moonlit", "Vixen"];
        assert_eq!(with(&["Harbour", "Granite", "Oxygen", "Quill"], &many), [TracksFit, TrackTitlesDiffer]);
        let rips = ["01 SUNRISE", "Bramble (feat. Wolves)", "Foxes - Moonlit", "Vixen - Remastered 2009"];
        assert_eq!(with(&rips, &many), [TracksFit, LengthsFit]);
        assert_eq!(with(&rips[..2], &many[..2]), [TracksFit, LengthsFit]);
        assert_eq!(with(&["Track 1", "Track 2", "03", ""], &many), [TracksFit, LengthsFit], "they say nothing");
        assert_eq!(with(&["Track 1", "Bramble"], &many[..2]), [TracksFit], "too little for two tracks");
        assert_eq!(with(&["Sunrise", "Bramble", "Oxygen", "Quill"], &many), [TracksFit, LengthsFit], "half of them");
    }

    #[test]
    fn an_artist_has_many_spellings() {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        for (artist, others) in [
            ("The Foxes", &["Foxes"][..]),
            ("Fox and Hound", &["Fox & Hound"]),
            ("Foxes feat. Wolves", &["Foxes"]),
            ("Les Renards", &["Foxes", "Les Renards"]),
        ] {
            assert!(is_same_artist(artist, &names(others)) && can_be_by(artist, &names(others)), "{artist}");
        }
        for (artist, other) in [("Foxes", "Foxes & Wolves"), ("Foxes, Wolves", "Wolves"), ("Various Artists", "Foxes")]
        {
            assert!(!is_same_artist(artist, &names(&[other])) && can_be_by(artist, &names(&[other])), "{artist}");
        }
        for (artist, other) in [("Wolves", "Foxes"), ("Simon", "Paul Simon"), ("Daft Punk", "Daft")] {
            assert!(!can_be_by(artist, &names(&[other])), "{artist}");
        }
    }

    #[test]
    fn a_single_and_the_rest_of_an_album_look_alike() {
        let of = |tracks: u32, reasons: &[MatchReason]| {
            let mut result = found("Dawn", reasons, 1999);
            result.music = Some(MusicFacts { tracks: Some(tracks), ..MusicFacts::default() });
            result
        };
        let fits = [MatchReason::TracksFit, MatchReason::LengthsFit];
        let album = of(10, &[MatchReason::TracksDiffer]);
        assert!(clear_album(&[of(1, &fits), album.clone()]).is_none());
        assert!(clear_album(&[of(1, &fits)]).is_some() && clear_album(&[of(4, &fits), album]).is_some());
    }

    fn found(title: &str, tracks: &[MatchReason], year: u16) -> SearchResult {
        let mut result = SearchResult {
            id: ExternalId { provider: Provider::MusicBrainzReleaseGroup, value: title.to_owned() },
            title: title.to_owned(),
            original_title: None,
            year: Some(year),
            overview: None,
            poster_url: None,
            score: 0.0,
            reasons: Vec::new(),
            music: None,
        };
        let query = SearchQuery {
            title: "Dawn (Deluxe Edition)".to_owned(),
            artist: Some("Foxes".to_owned()),
            year: Some(1999),
            ..SearchQuery::default()
        };
        rate(&mut result, &query, &["Foxes".to_owned()], &[year], tracks.to_vec());
        result
    }

    #[test]
    fn only_one_album_that_nothing_speaks_against_is_clear() {
        use MatchReason::{LengthsDiffer, LengthsFit, TracksDiffer, TracksFit};
        let same = found("Dawn", &[TracksFit, LengthsFit], 1999);
        let single = found("Dawn", &[TracksDiffer], 1998);
        let live = found("Dawn", &[TracksFit, LengthsDiffer], 1999);
        let is_clear = |results: &[SearchResult]| clear_album(results).is_some();
        assert!(is_clear(&[same.clone(), single, live]));
        assert!(!is_clear(&[same.clone(), same.clone()]));
        assert!(!is_clear(&[same.clone(), found("Dawn", &[], 1999)]), "nobody looked at the other one");
        assert!(!is_clear(&[same.clone(), found("Dawn", &[TracksFit], 1999)]), "its lengths are not known");
        assert!(!is_clear(&[found("Dawn", &[TracksFit], 1999)]));
        assert!(!is_clear(&[found("Dawn", &[TracksFit, LengthsFit], 1985)]), "another year");
        assert!(!is_clear(&[found("Dawn Live", &[TracksFit, LengthsFit], 1999)]));
    }
}
