//! Which artwork an image is, from the names media servers use.

use mm_domain::artwork::ArtworkKind;
use mm_domain::library::LibraryKind;

/// The kind of an image name without extension. `None` for unknown names, and for `movieset-*`: that artwork belongs
/// to the set, not to the movie it lies next to.
pub fn kind_of(stem: &str, folder: Option<&str>, library: LibraryKind) -> Option<ArtworkKind> {
    let stem = stem.to_lowercase();
    if stem.starts_with("movieset-") {
        return None;
    }
    if folder.is_some_and(|folder| folder.eq_ignore_ascii_case("extrafanart")) || is_numbered_fanart(&stem) {
        return Some(ArtworkKind::Extrafanart);
    }
    if let Some(kind) = kind_of_whole_name(&stem) {
        return Some(kind);
    }
    let suffix = stem.rsplit(['-', '.']).next().filter(|suffix| suffix.len() < stem.len())?;
    if suffix == "thumb" && library == LibraryKind::Tv {
        return Some(ArtworkKind::Thumb);
    }
    kind_of_word(suffix)
}

/// Season of a season image (`season01-poster`, `season-specials-poster`).
#[must_use]
pub fn artwork_season(file_name: &str) -> Option<u32> {
    let name = file_name.to_ascii_lowercase();
    let rest = name.strip_prefix("season")?;
    if rest.starts_with("-specials") {
        return Some(0);
    }
    let digits = rest.find(|character: char| !character.is_ascii_digit()).unwrap_or(rest.len());
    rest[..digits].parse().ok()
}

/// `fanart1`, `movie-fanart2`, `backdrop-3`
fn is_numbered_fanart(stem: &str) -> bool {
    let word = stem.trim_end_matches(|character: char| character.is_ascii_digit());
    if word.len() == stem.len() {
        return false;
    }
    let word = word.trim_end_matches('-');
    matches!(word.rsplit(['-', '.']).next(), Some("fanart" | "backdrop"))
}

fn kind_of_whole_name(stem: &str) -> Option<ArtworkKind> {
    match stem {
        "folder" | "movie" | "show" | "default" | "season-specials" => Some(ArtworkKind::Poster),
        "background" | "art" => Some(ArtworkKind::Fanart),
        "square" => Some(ArtworkKind::Squareart),
        _ if artwork_season(stem).is_some() && !stem.contains('-') => Some(ArtworkKind::Poster),
        _ => kind_of_word(stem),
    }
}

fn kind_of_word(word: &str) -> Option<ArtworkKind> {
    Some(match word {
        "poster" | "cover" => ArtworkKind::Poster,
        "fanart" | "backdrop" => ArtworkKind::Fanart,
        "banner" => ArtworkKind::Banner,
        "landscape" | "thumb" => ArtworkKind::Landscape,
        "clearlogo" | "logo" => ArtworkKind::Clearlogo,
        "clearart" => ArtworkKind::Clearart,
        "disc" | "discart" | "cdart" => ArtworkKind::Disc,
        "keyart" => ArtworkKind::Keyart,
        "characterart" => ArtworkKind::Characterart,
        "squareart" | "backgroundsquare" => ArtworkKind::Squareart,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_images_name_their_season() {
        assert_eq!(artwork_season("season01-poster.jpg"), Some(1));
        assert_eq!(artwork_season("Season10.jpg"), Some(10));
        assert_eq!(artwork_season("season-specials-banner.jpg"), Some(0));
        assert_eq!(artwork_season("season-all-poster.jpg"), None);
        assert_eq!(artwork_season("poster.jpg"), None);
    }
}
