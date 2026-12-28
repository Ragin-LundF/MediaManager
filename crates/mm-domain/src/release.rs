//! Facts about a release: edition, source and resolution.

use serde::{Deserialize, Serialize};

use crate::text_enum::text_enum;

text_enum! {
    /// A cut of a movie, with the name media servers show.
    Edition {
        DirectorsCut = "Director's Cut",
        Extended = "Extended Edition",
        Theatrical = "Theatrical Edition",
        Unrated = "Unrated",
        Uncut = "Uncut",
        Imax = "IMAX",
        Remastered = "Remastered",
        Collectors = "Collector's Edition",
        Ultimate = "Ultimate Edition",
        FinalCut = "Final Cut",
        Special = "Special Edition",
        Criterion = "Criterion Collection",
        OpenMatte = "Open Matte",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaSource {
    UhdBluray,
    Bluray,
    HdDvd,
    Dvd,
    DvdScreener,
    WebDl,
    WebRip,
    Stream,
    HdRip,
    Tv,
    DVhs,
    Vhs,
    LaserDisc,
    R5,
    Telecine,
    Telesync,
    Cam,
}

/// Resolution classes, smallest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// 480 lines and less.
    Sd,
    P576,
    P720,
    P1080,
    P1440,
    P2160,
    P4320,
}

impl Resolution {
    /// The class of a video. Cropped films lose lines (1920x800), 4:3 video loses columns (1440x1080), so either
    /// dimension is enough to reach a class.
    #[must_use]
    pub fn from_dimensions(width: u32, height: u32) -> Self {
        // A few pixels below the nominal size still count: encoders crop to multiples of 8 or 16.
        const CLASSES: [(u32, u32, Resolution); 5] = [
            (7600, 4300, Resolution::P4320),
            (3800, 2100, Resolution::P2160),
            (2500, 1400, Resolution::P1440),
            (1900, 1000, Resolution::P1080),
            (1200, 700, Resolution::P720),
        ];
        CLASSES
            .iter()
            .find(|(min_width, min_height, _)| width >= *min_width || height >= *min_height)
            .map_or(if height > 480 { Self::P576 } else { Self::Sd }, |(_, _, class)| *class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_and_narrow_videos_keep_their_class() {
        let cases = [
            ((3840, 1600), Resolution::P2160),
            ((1920, 800), Resolution::P1080),
            ((1440, 1080), Resolution::P1080),
            ((1280, 528), Resolution::P720),
            ((960, 720), Resolution::P720),
            ((720, 576), Resolution::P576),
            ((720, 480), Resolution::Sd),
        ];
        for ((width, height), expected) in cases {
            assert_eq!(Resolution::from_dimensions(width, height), expected, "{width}x{height}");
        }
    }

    #[test]
    fn editions_are_stored_as_text_and_keep_unknown_names() {
        let known: Edition = serde_json::from_str(r#""director's cut""#).unwrap();
        assert_eq!(known, Edition::DirectorsCut);
        let unknown: Edition = serde_json::from_str(r#""Fan Edit""#).unwrap();
        assert_eq!(serde_json::to_string(&unknown).unwrap(), r#""Fan Edit""#);
    }
}
