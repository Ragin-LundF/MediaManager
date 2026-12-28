//! The file that stands for a disc folder.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::ProbeError;

/// Blu-ray: the largest `.m2ts`. HD DVD: the largest `.evo`. DVD: the first part of the largest title set.
pub fn main_title(folder: &Path) -> Result<PathBuf, ProbeError> {
    let name = folder.file_name().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
    let found = match name.as_str() {
        "BDMV" => {
            let stream = entries(folder)?.into_iter().find(|path| upper_name(path) == "STREAM");
            stream.map(|dir| largest(&dir, ".M2TS")).transpose()?.flatten()
        }
        "HVDVD_TS" => largest(folder, ".EVO")?,
        "VIDEO_TS" => main_title_set(folder)?,
        _ => None,
    };
    found.ok_or(ProbeError::NoDiscTitle)
}

fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    fs::read_dir(dir)?.map(|entry| Ok(entry?.path())).collect()
}

fn upper_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_ascii_uppercase()
}

fn size(path: &Path) -> u64 {
    path.metadata().map_or(0, |metadata| metadata.len())
}

fn largest(dir: &Path, suffix: &str) -> io::Result<Option<PathBuf>> {
    Ok(entries(dir)?.into_iter().filter(|path| upper_name(path).ends_with(suffix)).max_by_key(|path| size(path)))
}

fn main_title_set(folder: &Path) -> io::Result<Option<PathBuf>> {
    // Per title set: total size and the first part. Part 0 is the menu.
    let mut sets = BTreeMap::<String, (u64, (String, PathBuf))>::new();
    for path in entries(folder)? {
        let name = upper_name(&path);
        let Some((set, part)) =
            name.strip_prefix("VTS_").and_then(|rest| rest.strip_suffix(".VOB")).and_then(|rest| rest.split_once('_'))
        else {
            continue;
        };
        if part == "0" {
            continue;
        }
        let bytes = size(&path);
        let entry = sets.entry(set.to_owned()).or_insert_with(|| (0, (part.to_owned(), path.clone())));
        entry.0 += bytes;
        if part < entry.1.0.as_str() {
            entry.1 = (part.to_owned(), path);
        }
    }
    Ok(sets.into_values().max_by_key(|(total, _)| *total).map(|(_, (_, first))| first))
}
