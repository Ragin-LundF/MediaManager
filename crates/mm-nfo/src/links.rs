//! Ids in links to IMDb, TMDB, TheTVDB and TVmaze: Kodi calls them "parsing URLs" and allows them after or instead of
//! the XML.

use mm_domain::metadata::{ExternalId, Provider};

/// What the ids of an NFO file belong to. It decides which links count and what a bare number means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Movie,
    MovieSet,
    Show,
    Season,
    Episode,
    /// An album or artist. Their ids have elements of their own, and links in the texts may lead anywhere.
    Music,
}

pub fn ids_in(text: &str, subject: Subject) -> Vec<ExternalId> {
    if subject == Subject::Music {
        return Vec::new();
    }
    let digits_after = |marker: &str| {
        text.match_indices(marker)
            .find_map(|(at, _)| Some(leading_digits(&text[at + marker.len()..])).filter(|id| !id.is_empty()))
    };
    // The TV links lead to the show, so they say nothing about an episode or season.
    let (tmdb, thetvdb, tvmaze) = match subject {
        Subject::Movie => (digits_after("themoviedb.org/movie/"), None, None),
        Subject::MovieSet => (digits_after("themoviedb.org/collection/"), None, None),
        Subject::Show => (
            digits_after("themoviedb.org/tv/"),
            digits_after("thetvdb.com/?tab=series&id=").or_else(|| digits_after("thetvdb.com/series/")),
            digits_after("tvmaze.com/shows/"),
        ),
        Subject::Season | Subject::Episode | Subject::Music => (None, None, None),
    };
    let ids = [
        (Provider::Imdb, imdb_id(text)),
        (Provider::Tmdb, tmdb),
        (Provider::Tvdb, thetvdb),
        (Provider::Tvmaze, tvmaze),
    ];
    ids.into_iter().filter_map(|(provider, id)| Some(ExternalId { provider, value: id?.to_owned() })).collect()
}

fn imdb_id(text: &str) -> Option<&str> {
    text.match_indices("tt").find_map(|(at, _)| {
        let starts_word = !text[..at].ends_with(|char: char| char.is_ascii_alphanumeric());
        let digits = leading_digits(&text[at + 2..]).len();
        (starts_word && digits >= 7).then(|| &text[at..at + 2 + digits])
    })
}

pub fn leading_digits(text: &str) -> &str {
    &text[..text.bytes().take_while(u8::is_ascii_digit).count()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_give_the_ids_of_the_right_kind() {
        let text = "x https://www.imdb.com/title/tt0499549/?ref=1 https://www.themoviedb.org/movie/19995-avatar
            https://www.themoviedb.org/tv/1399 https://thetvdb.com/?tab=series&id=121361 https://www.tvmaze.com/shows/82/x";
        let ids = |subject| {
            let ids = ids_in(text, subject);
            ids.iter().map(|id| format!("{}={}", id.provider.as_str(), id.value)).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(ids(Subject::Movie), "imdb=tt0499549 tmdb=19995");
        assert_eq!(ids(Subject::Show), "imdb=tt0499549 tmdb=1399 tvdb=121361 tvmaze=82");
        assert_eq!(ids(Subject::Episode), "imdb=tt0499549");
        assert_eq!(ids_in("att1234567 tt123 themoviedb.org/movie/", Subject::Movie), Vec::new());
    }
}
