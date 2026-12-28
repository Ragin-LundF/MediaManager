//! Rewriting files this crate did not write, and files it cannot fully understand.

#![allow(clippy::unwrap_used, reason = "helpers of tests")]

mod common;

use common::{all_servers, fixture, options, utc};
use mm_domain::profile::MediaServer::{Emby, Jellyfin, Plex};
use mm_nfo::tv::episodes;
use mm_nfo::{NfoError, movies};

fn rewrite(existing: &str, edit: impl Fn(&mut movies::MovieNfo)) -> String {
    let mut nfo = movies::read(existing.as_bytes(), utc).unwrap().nfo;
    edit(&mut nfo);
    movies::write(&nfo, Some(existing.as_bytes()), &all_servers()).unwrap()
}

#[test]
fn unknown_elements_and_attributes_survive_an_edit() {
    let existing = r#"<?xml version="1.0"?>
<movie xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" custom="1">
  <resume>
    <position>754.0</position> <!-- seconds -->
  </resume>
  <title lang="en">Old</title>
  <showlink>Foo</showlink>
  <uniqueid type="imdb" default="true" checked="yes">tt0083658</uniqueid>
  <ratings source="web"><rating name="imdb" max="10"><value>8</value><votes>3</votes><trend>up</trend></rating></ratings>
  <actor clear="true"><name>Harrison Ford</name><role>Deckard</role><birthday>1942</birthday></actor>
  <thumb aspect="poster" preview="https://example.org/s.jpg">https://example.org/b.jpg</thumb>
  <thumb aspect="set.poster">https://example.org/set.jpg</thumb>
  <fileinfo><streamdetails><video><codec>h264</codec><width>1920</width><height>1080</height>
    <stereomode>split_vertical</stereomode></video></streamdetails></fileinfo>
  <showlink>Bar</showlink>
  <raw xsi:type="x"><![CDATA[a < b]]> &amp; <i>c</i>  d</raw>
</movie>"#;
    let written = rewrite(existing, |nfo| {
        nfo.metadata.title = "New".to_owned();
        nfo.metadata.cast[0].character = Some("Rick".to_owned());
    });
    for expected in [
        r#"<movie xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" custom="1">"#,
        "  <resume>\n    <position>754.0</position> <!-- seconds -->\n  </resume>\n  <showlink>Foo</showlink>\n  <showlink>Bar</showlink>\n",
        r#"<uniqueid type="imdb" default="true" checked="yes">tt0083658</uniqueid>"#,
        r#"<ratings source="web">"#,
        "<trend>up</trend>",
        r#"<actor clear="true">"#,
        "<role>Rick</role>",
        "<birthday>1942</birthday>",
        r#"<thumb aspect="poster" preview="https://example.org/s.jpg">https://example.org/b.jpg</thumb>"#,
        r#"<thumb aspect="set.poster">https://example.org/set.jpg</thumb>"#,
        "<stereomode>split_vertical</stereomode>",
        "  <raw xsi:type=\"x\"><![CDATA[a < b]]> &amp; <i>c</i>  d</raw>\n</movie>\n",
        "<title>New</title>",
    ] {
        assert!(written.contains(expected), "{expected}\nis missing in\n{written}");
    }
    assert!(!written.contains("Old") && !written.contains("Deckard"));
    assert_eq!(rewrite(&written, |_| ()), written);
}

#[test]
fn removed_values_do_not_come_back() {
    let existing =
        "<movie><title>A</title><overview>P</overview><tmm_locked>true</tmm_locked><imdbid>tt0083658</imdbid>
        <releasedate>1982-06-25</releasedate><set>S</set><genre>Drama</genre></movie>";
    let written = rewrite(existing, |nfo| {
        assert!(nfo.locked && nfo.metadata.plot.is_some() && nfo.metadata.release_date.is_some());
        *nfo = movies::MovieNfo::default();
        nfo.metadata.title = "A".to_owned();
    });
    let read = movies::read(written.as_bytes(), utc).unwrap().nfo;
    assert_eq!(read.metadata.title, "A");
    assert_eq!(written.lines().count(), 7, "{written}");
}

#[test]
fn links_and_technical_data_stay_when_there_is_nothing_newer() {
    let existing = String::from_utf8(fixture("movie/kodi17.0.nfo")).unwrap();
    let images = existing.matches("preview=").count();
    let written = rewrite(&existing, |nfo| nfo.artwork.clear());
    assert_eq!(written.matches("preview=").count(), images);
    let without = options(&[Plex]);
    let nfo = movies::read(existing.as_bytes(), utc).unwrap().nfo;
    let without = mm_nfo::WriteOptions { artwork_urls: false, ..without };
    assert!(!movies::write(&nfo, Some(existing.as_bytes()), &without).unwrap().contains("<thumb"));
}

#[test]
fn further_sets_of_emby_stay() {
    let existing =
        "<movie><title>A</title><set><name>One</name></set><set tmdbcolid=\"7\"><name>Two</name></set></movie>";
    let written = rewrite(existing, |_| ());
    assert!(written.contains("<set tmdbcolid=\"7\"><name>Two</name></set>"));
    let without_sets = rewrite(existing, |nfo| nfo.metadata.set = None);
    assert!(!without_sets.contains("<set"));
}

#[test]
fn each_episode_keeps_its_own_unknown_elements() {
    let existing =
        "<episodedetails><title>A</title><season>1</season><episode>1</episode><code>one</code></episodedetails>
        <?xml version=\"1.0\"?>
        <episodedetails><title>B</title><season>1</season><episode>2</episode><code>two</code></episodedetails>";
    let mut nfo = episodes::read(existing.as_bytes(), utc).unwrap().nfo;
    nfo.reverse();
    let written = episodes::write(&nfo, Some(existing.as_bytes()), &options(&[Emby, Jellyfin])).unwrap();
    let order = ["<title>B<", "<code>two<", "<title>A<", "<code>one<"].map(|text| written.find(text).unwrap());
    assert!(order.is_sorted(), "{written}");
}

#[test]
fn text_and_links_around_the_xml_are_tolerated() {
    let source = "\u{feff}junk\n<?xml version=\"1.0\" encoding=\"utf-16\"?><movie><title>A & B</title></movie>\n
        https://www.themoviedb.org/movie/78-x?a=1&b=2 https://www.imdb.com/title/tt0083658/";
    let read = movies::read(source.as_bytes(), utc).unwrap();
    let ids: Vec<_> = read.nfo.metadata.ids.iter().map(|id| id.value.as_str()).collect();
    assert_eq!(
        (read.nfo.metadata.title.as_str(), ids.as_slice(), read.damaged),
        ("A & B", ["tt0083658", "78"].as_slice(), false)
    );
}

#[test]
fn a_scene_file_gives_its_id_and_other_files_an_error() {
    let scene = b"\xdb\xdb <<- RELEASE ->> <b \xdb & http://www.imdb.com/title/tt0083658 \xdb";
    assert_eq!(movies::read(scene, utc).unwrap().nfo.metadata.ids[0].value, "tt0083658");
    let error = |source: &str| movies::read(source.as_bytes(), utc).unwrap_err();
    assert_eq!(error(""), NfoError::NotAnNfo);
    assert_eq!(error("just text"), NfoError::NotAnNfo);
    assert_eq!(error("<tvshow><id>tt0083658</id></tvshow>"), NfoError::WrongRoot("tvshow".to_owned()));
}

#[test]
fn an_unreadable_file_is_not_replaced_silently() {
    let nfo = movies::MovieNfo::default();
    assert!(movies::write(&nfo, Some(b"my private notes"), &all_servers()).is_err());
    assert!(movies::write(&nfo, Some(b" \n"), &all_servers()).is_ok());
}

/// Cuts and mutates real files: nothing panics, and whatever could be read is written as sound XML.
#[test]
fn damaged_files_never_lead_to_broken_output() {
    let options = all_servers();
    let mut seed = 42_u32;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        usize::try_from(seed >> 8).unwrap() % below
    };
    let garbage: [&[u8]; 9] = [b"<", b">", b"&", b"\"", b"</", b"<!--", b"]]>", b"<![CDATA[", b"\xff\x00"];
    for name in ["movie/kodi.nfo", "set_reference/MSmixed.nfo", "movie/emby_multiple_sets.nfo"] {
        let original = fixture(name);
        for _ in 0..300 {
            let mut bytes = original.clone();
            for _ in 0..=random(3) {
                let at = random(bytes.len());
                let end = (at + random(8)).min(bytes.len());
                bytes.splice(at..end, garbage[random(garbage.len())].iter().copied());
            }
            let Ok(read) = movies::read(&bytes, utc) else { continue };
            let first = movies::write(&read.nfo, Some(&bytes), &options).unwrap();
            let again = movies::read(first.as_bytes(), utc).unwrap();
            assert!(!again.damaged, "{first}");
            let second = movies::write(&again.nfo, Some(first.as_bytes()), &options).unwrap();
            assert_eq!(first, second);
        }
    }
}
