//! Any text is a possible file name, and a scan reads tens of thousands of them.

use std::hint::black_box;
use std::time::Instant;

use mm_domain::library::LibraryKind;
use mm_parser::{artwork_season, classify, find_stacks, parse_episode, parse_movie, season_folder};

fn parse_everything(name: &str) {
    let bad_words = ["x".to_owned(), "- -".to_owned()];
    black_box(parse_movie(Some(name), name, &bad_words));
    black_box(parse_episode(name, name, &bad_words));
    black_box(classify(name, LibraryKind::Tv));
    black_box(artwork_season(name));
    black_box(season_folder(name));
    black_box(find_stacks(&[name, name]));
}

/// Builds names from pieces that mean something to the parser, joined in every order.
#[test]
fn no_name_makes_the_parser_panic() {
    const PIECES: &[&str] = &[
        "",
        " ",
        ".",
        "-",
        "/",
        "\\",
        "[",
        "]",
        "(",
        "{",
        "}",
        "_",
        "S01E02",
        "1x02",
        "-07",
        "E",
        "s",
        "2009",
        "0000-00-00",
        "31.02.2020",
        "german",
        "DL",
        "WEB",
        "-GRP",
        "CD1",
        "part iv",
        "of 2",
        "[A1B2C3D4]",
        "{tmdb-1}",
        "tt1234567",
        "9999",
        "ü",
        "u\u{308}",
        "\u{29f8}",
        "ſ",
        "İ",
        "٣",
        "愛の",
        "\u{0}",
        "🎬",
        ".mkv",
        "aka",
        "'",
    ];
    for first in PIECES {
        for second in PIECES {
            parse_everything(&format!("{first}{second}"));
            for third in PIECES {
                let name = format!("{first}{second}{third}");
                black_box(parse_movie(None, &name, &[]));
                black_box(parse_episode("Show", &name, &[]));
            }
        }
    }
    parse_everything(&"[(".repeat(5000));
    parse_everything(&"S01E01".repeat(5000));
}

/// `cargo test -p mm-parser --release -- --ignored --nocapture`
#[test]
#[ignore = "measures time; run it in release"]
fn a_name_takes_less_than_100_microseconds() {
    const ROUNDS: u32 = 5000;
    parse_everything("warm up");
    let started = Instant::now();
    for _ in 0..ROUNDS {
        black_box(parse_movie(
            Some("Der Schuh des Manitu (2001)"),
            "Der.Schuh.des.Manitu.2001.German.DL.1080p.BluRay.x264-DETAiLS.mkv",
            &[],
        ));
    }
    let movie = started.elapsed() / ROUNDS;
    let started = Instant::now();
    for _ in 0..ROUNDS {
        black_box(parse_episode(
            "Dark (2017)",
            "Season 1/Dark.S01E01.Geheimnisse.German.DL.1080p.WEB.h264-GRP.mkv",
            &[],
        ));
    }
    let episode = started.elapsed() / ROUNDS;
    println!("movie {movie:?}, episode {episode:?}");
    assert!(movie.as_micros() < 100 && episode.as_micros() < 100);
}
