//! What a file of a music library is for. Folder names mean nothing here: an album may be called "Extras".

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::music::COVERS;

use crate::extensions::{self, FileType};

/// Audio types that only matter in music libraries.
const MORE_AUDIO: &[&str] = &["aifc", "dff", "dsf", "mp+", "mp2", "mpc", "mpp", "opus", "spx", "wv"];

/// A `.txt` with the name of a track holds its lyrics too, but only whoever knows the tracks can tell.
pub fn classify(file_name: &str) -> FileRole {
    let (stem, file_type) = extensions::split(file_name);
    match file_type {
        Some(FileType::Audio) => FileRole::Audio,
        Some(FileType::Nfo) => FileRole::Nfo,
        Some(FileType::Image) => artwork_of(stem).map_or(FileRole::Other, FileRole::Artwork),
        Some(FileType::Video | FileType::Subtitle) => FileRole::Other,
        None => {
            let extension = file_name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
            match extension.as_deref() {
                Some("lrc" | "elrc") => FileRole::Lyrics,
                Some(extension) if MORE_AUDIO.contains(&extension) => FileRole::Audio,
                _ => FileRole::Other,
            }
        }
    }
}

/// Only whole names count. `backdrop2` and `fanart-3` are further backgrounds.
fn artwork_of(stem: &str) -> Option<ArtworkKind> {
    let stem = stem.to_ascii_lowercase();
    let word = stem.trim_end_matches(|character: char| character.is_ascii_digit());
    if word.len() < stem.len() {
        return matches!(word.trim_end_matches('-'), "backdrop" | "fanart").then_some(ArtworkKind::Extrafanart);
    }
    Some(match word {
        "backdrop" | "fanart" => ArtworkKind::Fanart,
        "logo" | "clearlogo" => ArtworkKind::Clearlogo,
        "banner" => ArtworkKind::Banner,
        "landscape" | "thumb" => ArtworkKind::Landscape,
        "cdart" | "disc" => ArtworkKind::Disc,
        cover if COVERS.contains(&cover) => ArtworkKind::Poster,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_an_album_get_their_role() {
        let art = FileRole::Artwork;
        for (name, role) in [
            ("01 Song.MP3", FileRole::Audio),
            ("song.opus", FileRole::Audio),
            ("song.trailer.flac", FileRole::Audio),
            ("clip.mp4", FileRole::Other),
            ("clip.webm", FileRole::Other),
            ("song.lrc", FileRole::Lyrics),
            ("song.ELRC", FileRole::Lyrics),
            ("album.nfo", FileRole::Nfo),
            ("Folder.jpg", art(ArtworkKind::Poster)),
            ("AlbumArt.jpg", art(ArtworkKind::Poster)),
            ("AlbumArtSmall.jpg", FileRole::Other),
            ("back-cover.jpg", FileRole::Other),
            ("fanart.png", art(ArtworkKind::Fanart)),
            ("backdrop2.jpg", art(ArtworkKind::Extrafanart)),
            ("cover2.jpg", FileRole::Other),
            ("cdart.png", art(ArtworkKind::Disc)),
            ("desktop.ini", FileRole::Other),
        ] {
            assert_eq!(classify(name), role, "{name}");
        }
    }
}
