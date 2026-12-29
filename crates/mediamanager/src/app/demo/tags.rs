use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Refusal, Result, TagChange, TagField, TagPreview, TagRun, TagRunId, TagWrites, WhyNot};
use mm_domain::ids::{AlbumId, ItemRef, Timestamp, TrackId};
use mm_domain::jobs::ErrorCode;
use time::OffsetDateTime;

use super::scrape::State;
use super::{MUSIC, music, titles};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;

/// The states `none`, `error` and `looking`.
pub fn preview(album: AlbumId, tracks: Option<&Arc<[TrackId]>>, cx: &App) -> Task<Result<Option<TagWrites>>> {
    if !cx.global::<SettingsModel>().0.write_mp3_tags {
        return Task::ready(Err(Error::File(ErrorCode::TagsNotAllowed)));
    }
    if State::is("looking", cx) {
        return cx.background_spawn(std::future::pending());
    }
    if State::is("error", cx) {
        return Task::ready(Err(Error::Internal));
    }
    let Some((album, all)) = music::album(album, cx) else { return Task::ready(Err(Error::NotFound)) };
    let title = &album.metadata.title;
    let mut writes = TagWrites::sample(MUSIC, album.id, Vec::new());
    let mut files = Vec::new();
    for (place, track) in all.iter().enumerate() {
        if tracks.is_some_and(|tracks| !tracks.contains(&track.id)) {
            continue;
        }
        let path: PathBuf = track.files[0].path.with_extension("mp3");
        let change = |field, old: Option<String>, new: &str| TagChange { field, old, new: new.to_owned() };
        let disc = track.disc.unwrap_or(1);
        let mut preview = TagPreview::sample(vec![
            change(TagField::Album, Some(format!("{title} (Disc {disc})")), title),
            change(TagField::Disc, None, &disc.to_string()),
        ]);
        match place % 9 {
            _ if State::is("none", cx) => writes.unchanged += 1,
            2 => {
                preview.changes.push(change(
                    TagField::Genre,
                    Some("Other".to_owned()),
                    &album.metadata.genres.join("; "),
                ));
                preview.other_in_ape = vec![TagField::Album];
                preview.left_out = vec![TagField::Year];
                files.push((path, preview));
            }
            3 => {
                preview.cut_in_id3v1 = vec![TagField::Album];
                files.push((path, preview));
            }
            5 => writes.refused.push((path, WhyNot::Refused(Refusal::Unsynchronised))),
            6 => writes.refused.push((path.with_extension("flac"), WhyNot::NoMp3)),
            7 => writes.unchanged += 1,
            _ => files.push((path, preview)),
        }
    }
    writes.files = TagWrites::sample(MUSIC, album.id, files).files;
    Task::ready(Ok(Some(writes)))
}

/// The state `tags`: a restored run, a finished one and one that a lost drive cut off.
pub fn runs(album: Option<AlbumId>, cx: &App) -> Vec<TagRun> {
    let first = AlbumId(titles::item_id(MUSIC, 0));
    let Some((shown, _)) = music::album(album.unwrap_or(first), cx).filter(|_| State::is("tags", cx)) else {
        return Vec::new();
    };
    let title = LibraryData::global(cx).find(ItemRef::Album(shown.id)).map(|(_, title)| title);
    let artist = title.and_then(|title| title.artist()).map_or_else(String::new, |(_, name)| name.to_owned());
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let run = |(days, restored, unfinished): (i64, usize, usize)| TagRun {
        id: TagRunId(days),
        library: MUSIC,
        album: shown.id,
        title: shown.metadata.title.clone(),
        artist: artist.clone(),
        time: Timestamp(now - days * 86_400),
        files: 12,
        restored,
        unfinished,
    };
    [(1, 0, 1), (3, 0, 0), (9, 12, 0)].map(run).into()
}
