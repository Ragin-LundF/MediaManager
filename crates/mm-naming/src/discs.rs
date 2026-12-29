//! DVDs and Blu-rays: many files with fixed names, which only work together.

use std::path::Path;

use mm_parser::season_folder;

use crate::paths::{file_name, split_extension, stem};

const FOLDERS: [&str; 3] = ["VIDEO_TS", "BDMV", "HVDVD_TS"];
/// Folders inside of `BDMV`.
const BLURAY_FOLDERS: [&str; 4] = ["STREAM", "PLAYLIST", "CLIPINF", "BACKUP"];

/// What has to move in one piece and keep its name: the disc folder a path is or lies in, or a loose disc file itself.
#[must_use]
pub fn piece_of(path: &Path) -> Option<&Path> {
    let folder = path.ancestors().filter(|path| is_named(path, &FOLDERS)).last();
    folder.or_else(|| home_of_loose(path).map(|_| path))
}

/// The folder a disc lies in; its name stands for the video.
pub fn home_of(path: &Path) -> Option<&Path> {
    home_of_loose(path).or_else(|| piece_of(path)?.parent())
}

/// The same for a disc without its `VIDEO_TS` or `BDMV` folder.
pub fn home_of_loose(path: &Path) -> Option<&Path> {
    if path.ancestors().any(|path| is_named(path, &FOLDERS)) {
        return None;
    }
    let name = file_name(path).to_ascii_lowercase();
    let folder = path.parent()?;
    match split_extension(&name) {
        (stem, "ifo" | "vob" | "bup") if stem == "video_ts" || stem.starts_with("vts_") => Some(folder),
        (_, "bdmv" | "m2ts" | "ssif" | "mpls" | "clpi") if is_named(folder, &BLURAY_FOLDERS) => folder.parent(),
        ("index" | "movieobject", "bdmv") => Some(folder),
        _ => None,
    }
}

/// Name of a video without extension. A disc has the name of its folder, unless that is just a season.
pub fn video_name(path: &Path) -> String {
    let home = home_of(path).map(file_name).filter(|name| !name.is_empty() && season_folder(name).is_none());
    home.unwrap_or_else(|| stem(&file_name(path)).to_owned())
}

fn is_named(path: &Path, names: &[&str]) -> bool {
    path.file_name().is_some_and(|name| names.iter().any(|known| name.eq_ignore_ascii_case(known)))
}
