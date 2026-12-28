//! Versions of a movie: naming them, splitting one off, and merging movies into one. Only the library changes.

mod dialog;
mod duplicates;
mod merge;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, div, px, relative};
use mm_domain::files::{FileRole, MediaFile};

use crate::app::i18n;
use crate::ui::theme::theme;
use crate::ui::widgets::media::words::languages_text;
use crate::ui::widgets::media::{codec_text, file_path, hdr_text, resolution_text};

pub use dialog::open as edit;
pub use duplicates::page as duplicates_page;
pub use merge::{open as merge, open_for as merge_items};

/// What helps to choose between videos.
struct Quality {
    resolution: Option<&'static str>,
    hdr: Option<String>,
    codec: Option<String>,
    languages: Option<String>,
    size: u64,
}

impl Quality {
    /// Of a version with all its parts; the first one speaks for all.
    fn of(parts: &[&MediaFile]) -> Self {
        let info = parts.first().and_then(|file| file.info.as_ref());
        let video = info.and_then(|info| info.video.as_ref());
        Self {
            resolution: video.map(|video| resolution_text(video.resolution())),
            hdr: video.filter(|video| !video.hdr.is_empty()).map(|video| {
                let formats: Vec<_> = video.hdr.iter().map(|format| hdr_text(*format)).collect();
                formats.join(", ")
            }),
            codec: video.map(|video| codec_text(&video.codec)),
            languages: info
                .and_then(|info| languages_text(info.audio.iter().filter_map(|audio| audio.language.as_deref()))),
            size: parts.iter().map(|file| file.size).sum(),
        }
    }

    fn line(self) -> String {
        let parts = [self.resolution.map(str::to_owned), self.hdr, self.codec, self.languages];
        let parts = parts.into_iter().flatten().chain([i18n::size(self.size)]);
        parts.collect::<Vec<_>>().join(" · ")
    }
}

fn videos(files: &[MediaFile]) -> Vec<MediaFile> {
    files.iter().filter(|file| file.role == FileRole::Video && !file.missing).cloned().collect()
}

/// Quality and path of some videos, in small letters below their name.
fn description(parts: &[&MediaFile], cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let path = parts.first().and_then(|file| file_path(file, cx)).map(|path| path.display().to_string());
    let line = div().text_size(theme.text.small).line_height(relative(1.45)).text_color(theme.colors.text_muted);
    line.child(Quality::of(parts).line()).when_some(path, |lines, path| {
        // It may break after a slash.
        lines.child(div().mt(px(2.)).child(path.replace('/', "/\u{200b}")))
    })
}
