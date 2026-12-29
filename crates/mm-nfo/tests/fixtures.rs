//! Files in the notations of Kodi and Emby, old and new. All titles and people are invented.

#![allow(clippy::unwrap_used, reason = "helpers of tests")]

mod common;

use common::{all_servers, fixture, utc};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{Certification, PersonRole, Provider};
use mm_domain::tv::EpisodeNumber;
use mm_nfo::movies::{self, MovieNfo};
use mm_nfo::tv::{episodes, seasons, shows};
use mm_nfo::{ArtworkUrl, is_unchanged};
use time::macros::date;

fn movie(name: &str) -> MovieNfo {
    parse(&fixture(name))
}

fn parse(file: &[u8]) -> MovieNfo {
    let read = movies::read(file, utc).unwrap();
    assert!(!read.damaged);
    read.nfo
}

fn count(artwork: &[ArtworkUrl], kind: ArtworkKind) -> usize {
    artwork.iter().filter(|image| image.kind == kind).count()
}

#[test]
fn a_kodi_17_movie_is_read() {
    let nfo = movie("movie/kodi.nfo");
    let movie = &nfo.metadata;
    assert_eq!((movie.year, movie.release_date), (Some(2011), Some(date!(2011 - 03 - 24))));
    assert_eq!(movie.ratings.len(), 1);
    assert_eq!((movie.ratings[0].value, movie.ratings[0].votes), (6.8, 1520));
    assert_eq!(movie.certification, Some(Certification { country: None, value: "PG-13".to_owned() }));
    let ids: Vec<_> = movie.ids.iter().map(|id| (id.provider.as_str(), id.value.as_str())).collect();
    assert_eq!(ids, [("imdb", "tt9900001"), ("tmdb", "990001")]);
    assert_eq!((movie.cast.len(), movie.countries.len(), movie.studios.len()), (40, 2, 1));
    assert_eq!(movie.crew.iter().filter(|person| person.role == PersonRole::Writer).count(), 2);
    assert_eq!((count(&nfo.artwork, ArtworkKind::Poster), count(&nfo.artwork, ArtworkKind::Fanart)), (12, 7));
    assert_eq!((movie.top250, movie.outline.as_ref(), nfo.user.watched), (None, None, false));
    assert!(movie.set.is_some() && !movie.trailers.is_empty());
}

#[test]
fn an_old_movie_file_is_read_through_the_fallbacks() {
    let nfo = movie("movie/old_notations.nfo");
    let movie = &nfo.metadata;
    assert_eq!((movie.ratings[0].value, movie.ratings[0].votes), (5.9, 2417));
    assert_eq!(movie.set.as_ref().unwrap().name, "Clockwork Collection");
    assert_eq!(movie.certification, Some(Certification { country: Some("US".to_owned()), value: "PG-13".to_owned() }));
    let ids: Vec<_> = movie.ids.iter().map(|id| (id.provider.as_str(), id.value.as_str())).collect();
    assert_eq!(ids, [("tmdb", "990002"), ("imdb", "tt9900002"), ("trakt", "9902")]);
    assert!(nfo.user.watched, "a play count means watched");
    let first = &movie.cast[0];
    assert_eq!((first.character.as_deref(), first.ids[0].value.as_str()), (Some("7 (voice)"), "990100"));
    let casting = movie.crew.iter().find(|person| person.name == "Mara Brandt").unwrap();
    assert_eq!((casting.role, casting.character.as_deref()), (PersonRole::Producer, Some("Casting")));
}

#[test]
fn a_set_is_read_in_every_notation() {
    let set = |inside: &str| {
        parse(format!("<movie><title>A</title><set>{inside}</set></movie>").as_bytes()).metadata.set.unwrap()
    };
    assert_eq!(set("Old").name, "Old");
    for text in ["", "\n  Old\n  "] {
        let set = set(&format!("{text}<name>New</name><overview>Both films</overview>"));
        assert_eq!((set.name.as_str(), set.plot.as_deref()), ("New", Some("Both films")));
    }
}

#[test]
fn a_link_alone_gives_the_id() {
    let nfo = parse(b"https://www.imdb.com/title/tt9900004");
    assert_eq!(
        (nfo.metadata.ids[0].provider.clone(), nfo.metadata.ids[0].value.as_str()),
        (Provider::Imdb, "tt9900004")
    );
    assert_eq!(nfo.metadata.title, "");
}

#[test]
fn the_date_added_is_optional() {
    assert_eq!(parse(b"<movie><title>A</title></movie>").added, None);
    let dated = b"<movie><title>A</title><dateadded>2015-02-03 04:05:06</dateadded></movie>";
    assert_eq!(parse(dated).added, Some(Timestamp(1_422_936_306)));
}

#[test]
fn a_kodi_show_is_read() {
    let show = shows::read(&fixture("show/kodi.nfo"), utc).unwrap().nfo;
    assert_eq!((show.metadata.title.as_str(), show.metadata.runtime_minutes), ("Harbour Nights", Some(45)));
    let seasons = |season| show.artwork.iter().filter(|image| image.season == season).count();
    assert_eq!((seasons(Some(-1)), seasons(Some(0))), (5, 2));
    let fanart = show.artwork.iter().find(|image| image.kind == ArtworkKind::Fanart).unwrap();
    assert_eq!(fanart.url, "http://thetvdb.com/banners/fanart/original/990-1.jpg", "relative links are resolved");
}

#[test]
fn both_episodes_of_a_file_are_read() {
    let read = episodes::read(&fixture("episode/two_in_one.nfo"), utc).unwrap();
    let titles: Vec<_> = read.nfo.iter().map(|episode| episode.metadata.title.as_str()).collect();
    assert_eq!((titles.as_slice(), read.damaged), (["High Tide (1)", "High Tide (2)"].as_slice(), false));
    let second = &read.nfo[1];
    assert_eq!(second.number, Some(EpisodeNumber { season: 1, episode: 2 }));
    assert_eq!(second.metadata.ids[0].provider, Provider::Tvdb);
    assert_eq!((second.metadata.first_aired, second.user.watched), (Some(date!(1991 - 09 - 02)), true));
}

#[test]
fn an_emby_season_is_read() {
    let season = seasons::read(&fixture("season/emby.nfo")).unwrap().nfo;
    assert_eq!((season.number, season.locked), (Some(1), false));
    assert_eq!(season.metadata.title, "Staffel 1 - Ebbe und Flut");
    assert!(season.metadata.plot.unwrap().starts_with("Die Geschichte beginnt an einem Hafen im Herbst."));
}

/// The first rewrite brings a foreign file into our form; from then on nothing moves. What was read stays the same.
#[test]
fn a_rewrite_of_every_fixture_is_stable_and_keeps_the_data() {
    let options = all_servers();
    for name in ["kodi.nfo", "old_notations.nfo", "mixed_notations.nfo", "emby.nfo"] {
        let old = fixture(&format!("movie/{name}"));
        let nfo = movies::read(&old, utc).unwrap().nfo;
        let first = movies::write(&nfo, Some(&old), &options).unwrap();
        let read = movies::read(first.as_bytes(), utc).unwrap();
        let second = movies::write(&read.nfo, Some(first.as_bytes()), &options).unwrap();
        assert_eq!(first, second, "{name}");
        assert!(is_unchanged(first.as_bytes(), &second) && !read.damaged);
        assert_eq!((&read.nfo.metadata.cast, &read.nfo.artwork), (&nfo.metadata.cast, &nfo.artwork), "{name}");
        assert_eq!(read.nfo.metadata.set.map(|set| set.name), nfo.metadata.set.map(|set| set.name), "{name}");
    }
    let old = fixture("show/kodi.nfo");
    let nfo = shows::read(&old, utc).unwrap().nfo;
    let first = shows::write(&nfo, Some(&old), &options).unwrap();
    let read = shows::read(first.as_bytes(), utc).unwrap().nfo;
    assert_eq!(shows::write(&read, Some(first.as_bytes()), &options).unwrap(), first);
    assert_eq!(read, nfo);

    let old = fixture("episode/two_in_one.nfo");
    let nfo = episodes::read(&old, utc).unwrap().nfo;
    let first = episodes::write(&nfo, &[], Some(&old), &options).unwrap();
    let read = episodes::read(first.as_bytes(), utc).unwrap().nfo;
    assert_eq!(episodes::write(&read, &[], Some(first.as_bytes()), &options).unwrap(), first);
    assert_eq!(read, nfo);

    let old = fixture("season/emby.nfo");
    let nfo = seasons::read(&old).unwrap().nfo;
    let first = seasons::write(&nfo, Some(&old), &options).unwrap();
    assert_eq!(seasons::write(&nfo, Some(first.as_bytes()), &options).unwrap(), first);
    assert_eq!(seasons::read(first.as_bytes()).unwrap().nfo, nfo);
    assert!(first.contains("<lockedfields>Name</lockedfields>") && first.contains("<outline><![CDATA["));
}
