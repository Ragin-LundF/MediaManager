use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{MediaFileId, RootId};
use mm_scan::{FileChange, ScannedFile};

use super::index::FileIndex;

/// The files of an item after a scan: the found ones, and of the old ones those the scan says nothing about or that are
/// gone. A gone file makes room for a new one of the same role.
pub fn merge(found: &[ScannedFile], old: &[MediaFile], root: RootId, index: &FileIndex) -> Vec<MediaFile> {
    let mut files: Vec<_> = found.iter().map(|file| media_file(file, old, root)).collect();
    let is_replaced =
        |old: &MediaFile| found.iter().any(|file| file.change == FileChange::New && file.role == old.role);
    for file in old.iter().filter(|file| !index.is_found(file.id)) {
        let missing = index.is_gone(file.id);
        if !missing || !is_replaced(file) {
            files.push(MediaFile { missing, ..file.clone() });
        }
    }
    sort(&mut files);
    files
}

/// So that two lists can be compared.
pub fn sort(files: &mut [MediaFile]) {
    files.sort_by(|a, b| a.path.cmp(&b.path));
}

fn media_file(file: &ScannedFile, old: &[MediaFile], root: RootId) -> MediaFile {
    let id = match file.change {
        FileChange::New => MediaFileId::NEW,
        FileChange::Changed(id) | FileChange::Unchanged(id) => id,
    };
    let old = old.iter().find(|old| id != MediaFileId::NEW && old.id == id);
    let same_content = old.filter(|old| old.size == file.size && old.modified == file.modified);
    let old_version = old.and_then(|old| old.version.clone());
    MediaFile {
        id,
        root_id: root,
        path: file.path.clone(),
        role: file.role.clone(),
        size: file.size,
        modified: file.modified,
        part: file.part,
        // The user may have given the version another name.
        version: file.version.clone().map(|version| old_version.unwrap_or(version)),
        missing: false,
        info: same_content.and_then(|old| old.info.clone()),
    }
}

/// Name of the first video.
pub fn video_name(files: &[MediaFile]) -> Option<String> {
    let video = files.iter().find(|file| file.role == FileRole::Video && !file.missing)?;
    Some(video.path.file_name()?.to_string_lossy().into_owned())
}
