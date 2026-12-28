//! Name patterns: `<base>` stands for the video name, `#` for the number of an extra background.

use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::Profile;

use super::{Image, clean_extension};
use crate::paths::fold;
use crate::sanitize;

pub const BASE: &str = "<base>";

/// The word media servers know a kind by.
pub fn word_of(kind: ArtworkKind) -> &'static str {
    match kind {
        ArtworkKind::Poster => "poster",
        ArtworkKind::Fanart => "fanart",
        ArtworkKind::Banner => "banner",
        ArtworkKind::Landscape => "landscape",
        ArtworkKind::Thumb => "thumb",
        ArtworkKind::Clearlogo => "clearlogo",
        ArtworkKind::Clearart => "clearart",
        ArtworkKind::Disc => "disc",
        ArtworkKind::Characterart => "characterart",
        ArtworkKind::Keyart => "keyart",
        ArtworkKind::Squareart => "squareart",
        ArtworkKind::Extrafanart => "extrafanart",
    }
}

/// The names the user set for a kind. Without `<base>` a name can only be used once per folder.
pub fn own_patterns(profile: &Profile, kind: ArtworkKind) -> Vec<String> {
    let names = profile.artwork_names.get(&kind).into_iter().flatten();
    let patterns = names.map(|name| {
        let parts: Vec<String> = name.split(BASE).map(clean_part).collect();
        parts.join(BASE)
    });
    patterns.filter(|pattern| !pattern.trim_matches(['.', ' ']).is_empty()).collect()
}

/// The pattern for files that go without the video name: `poster` instead of `<base>-poster`.
pub fn without_base(pattern: &str) -> String {
    pattern.replace(BASE, "").trim_matches(['-', '.', ' ', '_']).to_owned()
}

/// `sanitize` would trim the separators around `<base>`.
fn clean_part(part: &str) -> String {
    part.chars().filter(|character| *character == '#' || !sanitize(&format!("a{character}a")).eq("aa")).collect()
}

/// File names without repetitions, not even in another case.
pub fn expand(patterns: impl IntoIterator<Item = String>, base: &str, image: Image) -> Vec<String> {
    let extension = clean_extension(image.extension);
    let mut names: Vec<String> = Vec::new();
    for pattern in patterns {
        let mut pattern = pattern;
        if image.kind == ArtworkKind::Extrafanart {
            if !pattern.contains('#') {
                pattern.push('#');
            }
            pattern = pattern.replace('#', &image.number.to_string());
        }
        let name = format!("{}.{extension}", pattern.replace(BASE, base));
        if !names.iter().any(|known| fold(known) == fold(&name)) {
            names.push(name);
        }
    }
    names
}
