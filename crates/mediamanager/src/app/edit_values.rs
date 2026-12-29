//! Between the data of an item and the texts of a form: shows values, and reads what the user typed. Every function that
//! reads gives a text for the user when it cannot.

use mm_domain::ids::ItemRef;
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Rating, Trailer};
use time::Date;

use super::i18n::{self, t};

pub type Problem = &'static str;

pub fn optional(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

pub fn date_text(date: Date) -> String {
    let (year, month, day) = (date.year(), u8::from(date.month()), date.day());
    if i18n::is_german() { format!("{day:02}.{month:02}.{year}") } else { format!("{year}-{month:02}-{day:02}") }
}

/// Reads both ways of writing, whatever the language is.
pub fn date(text: &str) -> Result<Option<Date>, Problem> {
    if text.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = text.split(['-', '.']).map(str::trim).collect();
    let [first, month, last] = parts[..] else { return Err(t("form.bad_date")) };
    let (year, day) = if text.contains('.') { (last, first) } else { (first, last) };
    let read = || {
        let month = month.parse::<u8>().ok()?.try_into().ok()?;
        let year = year.parse().ok().filter(|year| (1000..=9999).contains(year))?;
        Date::from_calendar_date(year, month, day.parse().ok()?).ok()
    };
    read().map(Some).ok_or(t("form.bad_date"))
}

pub fn year(text: &str) -> Result<Option<u16>, Problem> {
    whole_number(text, 1870..=2200).map_err(|_| t("form.bad_year"))
}

pub fn whole_number<N>(text: &str, range: std::ops::RangeInclusive<N>) -> Result<Option<N>, Problem>
where
    N: std::str::FromStr + PartialOrd,
{
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().ok().filter(|number| range.contains(number)).map(Some).ok_or(t("form.bad_number"))
}

/// "8.5" or "8,5".
pub fn decimal(text: &str) -> Option<f32> {
    text.replace(',', ".").parse().ok().filter(|number: &f32| number.is_finite() && *number >= 0.)
}

/// The rating of the user, 0 to 10.
pub fn own_rating(text: &str) -> Result<Option<f32>, Problem> {
    if text.is_empty() {
        return Ok(None);
    }
    decimal(text).filter(|rating| *rating <= 10.).map(Some).ok_or(t("form.bad_rating"))
}

/// A new value keeps the country of the old one.
pub fn certification(text: String, old: Option<&Certification>) -> Option<Certification> {
    let country = old.and_then(|old| old.country.clone());
    optional(text).map(|value| Certification { country, value })
}

/// Name and role of everybody who plays.
pub fn cast_rows(cast: &[Person]) -> Vec<Vec<String>> {
    cast.iter().map(|person| vec![person.name.clone(), person.character.clone().unwrap_or_default()]).collect()
}

/// Known people keep their picture and ids.
pub fn cast(rows: Vec<Vec<String>>, old: &[Person]) -> Result<Vec<Person>, Problem> {
    let mut old: Vec<&Person> = old.iter().collect();
    let person = |row: Vec<String>| {
        let [name, character] = <[String; 2]>::try_from(row).map_err(|_| t("form.no_name"))?;
        if name.is_empty() {
            return Err(t("form.no_name"));
        }
        let same_role = |person: &&Person| person.name == name && person.character.as_ref() == Some(&character);
        let known = old.iter().position(same_role).or_else(|| old.iter().position(|person| person.name == name));
        let known = known.map(|index| old.remove(index).clone());
        let person = known.unwrap_or(new_person(name, PersonRole::Actor));
        Ok(Person { character: optional(character), ..person })
    };
    rows.into_iter().map(person).collect()
}

pub fn names(people: &[Person], role: PersonRole) -> Vec<String> {
    people.iter().filter(|person| person.role == role).map(|person| person.name.clone()).collect()
}

/// Replaces the people with `role`; the others stay as they are.
pub fn set_names(people: &mut Vec<Person>, role: PersonRole, names: Vec<String>) {
    let (mut old, others) = std::mem::take(people).into_iter().partition::<Vec<_>, _>(|person| person.role == role);
    people.extend(names.into_iter().map(|name| match old.iter().position(|person| person.name == name) {
        Some(known) => old.remove(known),
        None => new_person(name, role),
    }));
    people.extend(others);
}

fn new_person(name: String, role: PersonRole) -> Person {
    Person { name, role, character: None, image_url: None, ids: Vec::new() }
}

pub fn provider_name(provider: &Provider) -> &str {
    match provider {
        Provider::Imdb => "IMDb",
        Provider::Tmdb => "TMDB",
        Provider::Tvdb => "TVDB",
        Provider::Tvmaze => "TVmaze",
        Provider::Trakt => "Trakt",
        Provider::Wikidata => "Wikidata",
        Provider::FanartTv => "fanart.tv",
        Provider::Omdb => "OMDb",
        Provider::Metacritic => "Metacritic",
        Provider::RottenTomatoes => "Rotten Tomatoes",
        Provider::MusicBrainz
        | Provider::MusicBrainzAlbum
        | Provider::MusicBrainzReleaseGroup
        | Provider::MusicBrainzArtist => "MusicBrainz",
        Provider::TheAudioDb | Provider::AudioDbAlbum | Provider::AudioDbArtist => "TheAudioDB",
        Provider::Discogs | Provider::DiscogsMaster | Provider::DiscogsRelease | Provider::DiscogsArtist => "Discogs",
        Provider::Other(name) => name,
    }
}

/// Like [`provider_name`], but [`provider`] finds the same one again: albums have ids of several kinds at one source.
fn id_name(provider: &Provider) -> &str {
    match provider {
        Provider::MusicBrainzAlbum => "MusicBrainz album",
        Provider::MusicBrainzReleaseGroup => "MusicBrainz release group",
        Provider::MusicBrainzArtist => "MusicBrainz artist",
        Provider::AudioDbAlbum => "AudioDB album",
        Provider::AudioDbArtist => "AudioDB artist",
        Provider::DiscogsMaster => "Discogs master",
        Provider::DiscogsRelease => "Discogs release",
        Provider::DiscogsArtist => "Discogs artist",
        other => provider_name(other),
    }
}

fn provider(text: &str) -> Provider {
    let letters: String = text.chars().filter(|letter| letter.is_alphanumeric()).collect();
    match Provider::from(letters) {
        Provider::Other(_) => Provider::Other(text.to_owned()),
        known => known,
    }
}

/// The page of an item at the provider. Ids can come from a file of somebody else, so only plain ones become a link.
pub fn id_link(id: &ExternalId, item: ItemRef) -> Option<String> {
    let value = &id.value;
    if value.is_empty() || !value.chars().all(|letter| letter.is_ascii_alphanumeric()) {
        return None;
    }
    let is_movie = matches!(item, ItemRef::Movie(_));
    match (&id.provider, item) {
        (Provider::Imdb, _) => Some(format!("https://www.imdb.com/title/{value}/")),
        (Provider::Tmdb, ItemRef::MovieSet(_)) => Some(format!("https://www.themoviedb.org/collection/{value}")),
        (Provider::Tmdb, ItemRef::Movie(_) | ItemRef::Show(_)) => {
            Some(format!("https://www.themoviedb.org/{}/{value}", if is_movie { "movie" } else { "tv" }))
        }
        (Provider::Tvdb, ItemRef::Movie(_) | ItemRef::Show(_)) => {
            Some(format!("https://thetvdb.com/dereferrer/{}/{value}", if is_movie { "movie" } else { "series" }))
        }
        (Provider::Tvmaze, ItemRef::Show(_)) => Some(format!("https://www.tvmaze.com/shows/{value}")),
        (Provider::Wikidata, _) => Some(format!("https://www.wikidata.org/wiki/{value}")),
        _ => None,
    }
}

pub fn id_rows(ids: &[ExternalId]) -> Vec<Vec<String>> {
    ids.iter().map(|id| vec![id_name(&id.provider).to_owned(), id.value.clone()]).collect()
}

pub fn ids(rows: Vec<Vec<String>>) -> Result<Vec<ExternalId>, Problem> {
    let mut ids: Vec<ExternalId> = Vec::new();
    for row in rows {
        let [name, value] = &row[..] else { return Err(t("form.incomplete")) };
        if name.is_empty() || value.is_empty() {
            return Err(t("form.incomplete"));
        }
        let provider = provider(name);
        let digits = |text: &str| !text.is_empty() && text.chars().all(|letter| letter.is_ascii_digit());
        let fits = match provider {
            Provider::Imdb => value.strip_prefix("tt").is_some_and(digits),
            Provider::Tmdb
            | Provider::Tvdb
            | Provider::Tvmaze
            | Provider::AudioDbAlbum
            | Provider::AudioDbArtist
            | Provider::DiscogsMaster
            | Provider::DiscogsRelease
            | Provider::DiscogsArtist => digits(value),
            Provider::MusicBrainzAlbum | Provider::MusicBrainzReleaseGroup | Provider::MusicBrainzArtist => {
                value.len() == 36 && value.chars().all(|letter| letter.is_ascii_hexdigit() || letter == '-')
            }
            _ => true,
        };
        if !fits {
            return Err(t("form.bad_id"));
        }
        if ids.iter().any(|id| id.provider == provider) {
            return Err(t("form.twice"));
        }
        ids.push(ExternalId { provider, value: value.clone() });
    }
    Ok(ids)
}

pub fn rating_rows(ratings: &[Rating]) -> Vec<Vec<String>> {
    let number = |value: f32| if value.fract() == 0. { format!("{value:.0}") } else { value.to_string() };
    ratings
        .iter()
        .map(|rating| {
            let mut value = number(rating.value);
            if i18n::is_german() {
                value = value.replace('.', ",");
            }
            vec![provider_name(&rating.provider).to_owned(), value, number(rating.max), rating.votes.to_string()]
        })
        .collect()
}

pub fn ratings(rows: Vec<Vec<String>>) -> Result<Vec<Rating>, Problem> {
    let mut ratings: Vec<Rating> = Vec::new();
    for row in rows {
        let [name, value, max, votes] = &row[..] else { return Err(t("form.incomplete")) };
        if name.is_empty() || value.is_empty() {
            return Err(t("form.incomplete"));
        }
        let provider = provider(name);
        let max = if max.is_empty() { Some(10.) } else { decimal(max).filter(|max| *max > 0.) };
        let value = decimal(value).zip(max).filter(|(value, max)| value <= max);
        let votes = whole_number(votes, 0..=u32::MAX)?.unwrap_or_default();
        let Some((value, max)) = value else { return Err(t("form.bad_rating_row")) };
        if ratings.iter().any(|rating| rating.provider == provider) {
            return Err(t("form.twice"));
        }
        ratings.push(Rating { provider, value, max, votes });
    }
    Ok(ratings)
}

pub fn trailer_rows(trailers: &[Trailer]) -> Vec<Vec<String>> {
    trailers.iter().map(|trailer| vec![trailer.name.clone(), trailer.url.clone()]).collect()
}

pub fn trailers(rows: Vec<Vec<String>>) -> Result<Vec<Trailer>, Problem> {
    let trailer = |row: Vec<String>| {
        let [name, url] = <[String; 2]>::try_from(row).map_err(|_| t("form.incomplete"))?;
        let fits = ["https://", "http://"].iter().any(|start| url.len() > start.len() && url.starts_with(start));
        if fits { Ok(Trailer { name, url }) } else { Err(t("form.bad_link")) }
    };
    rows.into_iter().map(trailer).collect()
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::MovieId;
    use time::macros::date;

    use super::*;

    fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|row| row.iter().map(|text| (*text).to_owned()).collect()).collect()
    }

    #[test]
    fn dates_are_read_in_both_languages() {
        for text in ["1982-06-25", "25.06.1982", "25.6.1982"] {
            assert_eq!(date(text), Ok(Some(date!(1982 - 06 - 25))), "{text}");
        }
        assert_eq!(date(""), Ok(None));
        for text in ["1982", "31.02.1982", "06/25/1982", "25.06.82", "a-b-c"] {
            assert!(date(text).is_err(), "{text}");
        }
    }

    #[test]
    fn numbers_outside_their_range_are_refused() {
        assert_eq!((year("1999"), year("")), (Ok(Some(1999)), Ok(None)));
        assert!(year("99").is_err() && year("19x9").is_err());
        assert_eq!(own_rating("8,5"), Ok(Some(8.5)));
        assert!(own_rating("11").is_err() && own_rating("-1").is_err() && own_rating("NaN").is_err());
    }

    #[test]
    fn known_people_keep_their_picture_when_the_list_changes() {
        let old = [Person { image_url: Some("a".into()), ..new_person("Ada Quill".into(), PersonRole::Actor) }];
        let new = cast(rows(&[&["Tom Brandt", ""], &["Ada Quill", "The pilot"]]), &old).unwrap();
        assert_eq!((new[0].image_url.as_deref(), new[1].image_url.as_deref()), (None, Some("a")));
        assert_eq!(new[1].character.as_deref(), Some("The pilot"));
        assert!(cast(rows(&[&["", "The pilot"]]), &old).is_err());
    }

    #[test]
    fn new_directors_leave_the_writers_alone() {
        let mut crew = vec![
            new_person("Ada".into(), PersonRole::Director),
            new_person("Ben".into(), PersonRole::Writer),
            new_person("Cyd".into(), PersonRole::Other),
        ];
        set_names(&mut crew, PersonRole::Director, vec!["Dan".into(), "Ada".into()]);
        assert_eq!(names(&crew, PersonRole::Director), ["Dan", "Ada"]);
        assert_eq!((names(&crew, PersonRole::Writer).len(), names(&crew, PersonRole::Other).len()), (1, 1));
    }

    #[test]
    fn the_ids_of_music_stay_what_they_are() {
        use Provider as P;
        let uuid = "11111111-2222-3333-4444-555555555555";
        let id = |provider, value: &str| ExternalId { provider, value: value.into() };
        let music = [P::MusicBrainzAlbum, P::MusicBrainzReleaseGroup, P::MusicBrainzArtist].map(|it| id(it, uuid));
        let numbers = [P::AudioDbAlbum, P::AudioDbArtist, P::DiscogsMaster, P::DiscogsRelease, P::DiscogsArtist];
        let music = [music.to_vec(), numbers.map(|it| id(it, "77")).to_vec()].concat();
        assert_eq!(ids(id_rows(&music)).unwrap(), music);
        assert!(ids(rows(&[&["MusicBrainz album", "77"]])).is_err());
    }

    #[test]
    fn ids_are_checked_and_linked() {
        let read = ids(rows(&[&["imdb", "tt0083658"], &["TMDB", "78"], &["My shop", "a/b"]])).unwrap();
        assert_eq!((&read[0].provider, &read[2].provider), (&Provider::Imdb, &Provider::Other("My shop".into())));
        assert_eq!(id_rows(&read)[0], ["IMDb", "tt0083658"]);
        let movie = ItemRef::Movie(MovieId(1));
        assert_eq!(id_link(&read[1], movie).as_deref(), Some("https://www.themoviedb.org/movie/78"));
        assert_eq!(id_link(&read[2], movie), None);
        let strange = ExternalId { provider: Provider::Imdb, value: "../x?y".into() };
        assert_eq!(id_link(&strange, movie), None);
        for wrong in [["imdb", "83658"], ["tmdb", "x"], ["tmdb", ""]] {
            assert!(ids(rows(&[&wrong])).is_err(), "{wrong:?}");
        }
        assert!(ids(rows(&[&["tmdb", "1"], &["TMDB", "2"]])).is_err());
    }

    #[test]
    fn ratings_survive_the_form() {
        let before = vec![
            Rating { provider: Provider::Tmdb, value: 7.9, max: 10., votes: 138 },
            Rating { provider: Provider::RottenTomatoes, value: 88., max: 100., votes: 0 },
        ];
        assert_eq!(ratings(rating_rows(&before)), Ok(before));
        assert!(ratings(rows(&[&["TMDB", "11", "10", ""]])).is_err());
    }
}
