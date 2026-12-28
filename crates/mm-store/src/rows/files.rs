use std::collections::HashMap;
use std::path::PathBuf;

use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::release::Resolution;
use mm_domain::rows::ImageRef;
use mm_domain::streams::HdrFormat;
use rusqlite::{Connection, Params, Row};

use crate::files::{FANART, NFO, POSTER, THUMB, VIDEO};
use crate::sql::{json, path, size};

/// What a list shows of the files of one item. Missing files do not count.
#[derive(Default)]
pub struct FileSummary {
    pub poster: Option<ImageRef>,
    pub thumb: Option<ImageRef>,
    pub has_fanart: bool,
    pub has_nfo: bool,
    pub has_video: bool,
    /// Of all videos, in bytes.
    pub video_size: u64,
    /// Of the best version, as are the HDR formats and the codec.
    pub resolution: Option<Resolution>,
    pub hdr: Vec<HdrFormat>,
    pub video_codec: Option<String>,
    pub audio_languages: Vec<String>,
    /// The first video.
    pub video: Option<MediaFileId>,
    pub video_path: Option<PathBuf>,
}

/// Summarises files per item. `owner` is the column with the id of the item, `source` the rest of the query after
/// FROM; the files are `f` in it. `is_home` tells whether a file lies where the item does: its images come first.
pub fn summarize(
    tx: &Connection,
    owner: &str,
    source: &str,
    is_home: &str,
    params: impl Params,
) -> rusqlite::Result<HashMap<i64, FileSummary>> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT {owner} AS owner, {is_home} AS is_home, f.id, f.path, f.role, f.size, f.modified, f.width, f.height, f.hdr, f.video_codec,
                (SELECT json_group_array(DISTINCT value ->> 'language') FROM json_each(f.info, '$.audio')
                 WHERE value ->> 'language' IS NOT NULL) AS audio_languages
         FROM {source} AND NOT f.missing
         ORDER BY is_home DESC, f.id"
    ))?;
    let mut rows = statement.query(params)?;
    let mut summaries: HashMap<i64, FileSummary> = HashMap::new();
    while let Some(row) = rows.next()? {
        summaries.entry(row.get("owner")?).or_default().add(row)?;
    }
    Ok(summaries)
}

impl FileSummary {
    fn add(&mut self, row: &Row<'_>) -> rusqlite::Result<()> {
        match row.get_ref("role")?.as_str()? {
            VIDEO => self.add_video(row)?,
            NFO => self.has_nfo = true,
            FANART => self.has_fanart = true,
            POSTER if self.poster.is_none() => self.poster = Some(image(row)?),
            THUMB if self.thumb.is_none() => self.thumb = Some(image(row)?),
            _ => {}
        }
        Ok(())
    }

    fn add_video(&mut self, row: &Row<'_>) -> rusqlite::Result<()> {
        self.has_video = true;
        if self.video.is_none() {
            self.video = Some(MediaFileId(row.get("id")?));
            self.video_path = Some(path(row, "path")?);
        }
        self.video_size += size(row, "size")?;
        for language in json::<Vec<String>>(row, "audio_languages")? {
            if !self.audio_languages.contains(&language) {
                self.audio_languages.push(language);
            }
        }
        let (width, height): (Option<u32>, Option<u32>) = (row.get("width")?, row.get("height")?);
        let resolution = width.zip(height).map(|(width, height)| Resolution::from_dimensions(width, height));
        if resolution > self.resolution {
            self.resolution = resolution;
            self.hdr = json::<Option<_>>(row, "hdr")?.unwrap_or_default();
            self.video_codec = row.get("video_codec")?;
        }
        Ok(())
    }
}

fn image(row: &Row<'_>) -> rusqlite::Result<ImageRef> {
    Ok(ImageRef { file_id: MediaFileId(row.get("id")?), modified: Timestamp(row.get("modified")?) })
}
