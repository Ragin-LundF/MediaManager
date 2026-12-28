//! New names of videos and of the files that follow them.

use std::path::{Path, PathBuf};

use mm_domain::files::MediaFile;

use crate::names::base_of;
use crate::paths::{file_name, split_extension, stem, strip_base};
use crate::sanitize;
use crate::template::resolution_name;

/// A name that files of a video start with, before and after the rename.
#[derive(Debug)]
pub struct Renamed {
    pub old_folder: PathBuf,
    pub new_folder: PathBuf,
    pub old: String,
    pub new: String,
    /// The video itself; `None` for the common name of its parts.
    pub video: Option<PathBuf>,
}

/// The names for all parts of all versions: the names of the parts themselves, and what they have in common.
/// `names` holds the new name of each version.
pub fn renamed(versions: &[Vec<&MediaFile>], names: &[String], new_folder: &Path) -> Vec<Renamed> {
    let mut renamed = Vec::new();
    for (parts, name) in versions.iter().zip(names) {
        let mut add = |file: &MediaFile, old: String, new: String, is_video: bool| {
            let old_folder = file.path.parent().unwrap_or(Path::new("")).to_owned();
            renamed.push(Renamed {
                old_folder,
                new_folder: new_folder.to_owned(),
                old,
                new,
                video: is_video.then(|| file.path.clone()),
            });
        };
        for file in parts {
            let old = stem(&file_name(&file.path)).to_owned();
            match file.part {
                Some(part) => add(file, old, format!("{name} cd{part}"), true),
                None => add(file, old, name.clone(), true),
            }
        }
        if parts.len() > 1 {
            add(parts[0], base_of(parts), name.clone(), false);
        }
    }
    renamed
}

/// New path of a video. The extension stays.
pub fn video_target(file: &MediaFile, renamed: &[Renamed]) -> Option<PathBuf> {
    let video = renamed.iter().find(|renamed| renamed.video.as_ref() == Some(&file.path))?;
    let name = file_name(&file.path);
    let name = match split_extension(&name) {
        (_, "") => video.new.clone(),
        (_, extension) => format!("{}.{extension}", video.new),
    };
    Some(video.new_folder.join(name))
}

/// Where a file goes that is named after a video: next to it, or in the same subfolder as before. `None` when the file
/// has a name of its own.
pub fn follow(path: &Path, renamed: &[Renamed]) -> Option<PathBuf> {
    let candidates = renamed.iter().filter_map(|video| {
        let rest = path.strip_prefix(&video.old_folder).ok()?;
        let mut has_name = false;
        let names = rest.iter().map(|name| {
            let name = name.to_string_lossy();
            match strip_base(&name, &video.old) {
                Some(tail) => {
                    has_name = true;
                    format!("{}{tail}", video.new)
                }
                None => name.into_owned(),
            }
        });
        let target = names.fold(video.new_folder.clone(), |folder, name| folder.join(name));
        has_name.then_some((video, target))
    });
    // The longest name is the most specific one: "Heat (1995) - 1080p" before "Heat (1995)".
    candidates.max_by_key(|(video, _)| video.old.len()).map(|(_, target)| target)
}

/// Tells versions apart: `Heat (1995) - 1080p`. Jellyfin and Emby want the folder name, then " - " and a label.
pub fn version_names(versions: &[Vec<&MediaFile>], names: Vec<String>, folder: Option<&str>) -> Vec<String> {
    if versions.len() < 2 {
        return names;
    }
    let with_label = |(parts, name): (&Vec<&MediaFile>, String)| {
        let video = parts[0].info.as_ref().and_then(|info| info.video.as_ref());
        let label = parts[0].version.clone().or_else(|| Some(resolution_name(video?.resolution()).to_owned()));
        let label = label.unwrap_or_default();
        let base = folder.filter(|folder| name.starts_with(*folder)).unwrap_or(&name);
        let details = name[base.len()..].trim_start_matches([' ', '-']);
        let label = if details.contains(&label) {
            details.to_owned()
        } else if label.contains(details) {
            label
        } else {
            format!("{details} - {label}")
        };
        sanitize(&format!("{base} - {label}"))
    };
    versions.iter().zip(names).map(with_label).collect()
}

/// Name for a file that leaves the folder of its episode and would no longer show where it belongs.
pub fn attached(path: &Path, base: &str) -> String {
    let name = file_name(path);
    let (stem, extension) = split_extension(&name);
    if extension.is_empty() { format!("{base}.{stem}") } else { format!("{base}.{stem}.{extension}") }
}
