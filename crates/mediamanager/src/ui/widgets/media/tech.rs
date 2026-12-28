use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px, relative,
};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::streams::MediaInfo;

use super::Fact;
use super::words::{audio_text, codec_text, hdr_text, languages_text, resolution_text};
use crate::app::i18n::{self, decimal, t};
use crate::ui::theme::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nfo {
    Present,
    Missing,
    /// The library writes none.
    Off,
}

/// The box on the back of a case. `videos` are the parts of one version, `files` all files of the item. `narrow` leaves
/// out the size.
pub fn tech_box(
    videos: &[&MediaFile],
    files: &[MediaFile],
    nfo: Nfo,
    narrow: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let unknown = || t("media.unknown").to_owned();
    let info = videos.first().and_then(|file| file.info.as_ref());
    let video = info.and_then(|info| info.video.as_ref());
    let picture = video.map_or_else(unknown, |video| resolution_text(video.resolution()).to_owned());
    let codec = video.map_or(t("media.not_probed").to_owned(), |video| {
        let hdr = video.hdr.iter().max().map(|format| hdr_text(*format));
        std::iter::once(codec_text(&video.codec)).chain(hdr.map(str::to_owned)).collect::<Vec<_>>().join(", ")
    });
    let audio = info.map_or_default(|info| &info.audio[..]);
    let languages = languages_text(audio.iter().filter_map(|stream| stream.language.as_deref()));
    let sound = audio.iter().find(|stream| stream.default).or(audio.first()).map_or_else(String::new, audio_text);
    let subtitles = languages_text(subtitle_languages(info, files)).unwrap_or(t("media.no_subtitles").to_owned());
    let container = info.map(|info| info.container.to_uppercase()).filter(|name| !name.is_empty() && name.len() < 6);
    let container = container.or_else(|| {
        let ending = videos.first()?.path.extension()?;
        Some(ending.to_string_lossy().to_uppercase())
    });
    let size = i18n::size(videos.iter().map(|file| file.size).sum());
    let (nfo_text, nfo_missing) = match nfo {
        Nfo::Present => (t("media.nfo_current"), false),
        Nfo::Missing => (t("media.nfo_missing"), true),
        Nfo::Off => (t("media.nfo_off"), false),
    };
    let mut cells = vec![
        (picture, codec, false),
        (languages.unwrap_or(t("media.audio").to_owned()), sound, false),
        (t("media.subtitles").to_owned(), subtitles, false),
        (size, container.unwrap_or_default(), false),
        ("NFO".to_owned(), nfo_text.to_owned(), nfo_missing),
    ];
    if narrow {
        cells.remove(3);
    }
    div()
        .debug_selector(|| "tech".into())
        .flex()
        .flex_none()
        .w_full()
        .overflow_hidden()
        .border(px(1.5))
        .border_color(theme.colors.text)
        .rounded(theme.radius_case)
        .children(cells.into_iter().enumerate().map(|(index, (strong, small, is_warning))| {
            div()
                .flex_auto()
                .min_w_0()
                .py(px(8.))
                .px(px(if narrow { 9. } else { 12. }))
                .line_height(relative(1.35))
                .when(index > 0, |cell| cell.border_l(px(1.5)).border_color(theme.colors.text))
                .child(div().truncate().font_weight(FontWeight::BOLD).text_size(theme.text.lead).child(strong))
                .child(
                    div()
                        .truncate()
                        .text_size(theme.text.small)
                        .text_color(if is_warning { theme.colors.warn } else { theme.colors.text_muted })
                        .child(small),
                )
        }))
}

fn subtitle_languages<'a>(info: Option<&'a MediaInfo>, files: &'a [MediaFile]) -> impl Iterator<Item = &'a str> {
    let inside = info.into_iter().flat_map(|info| &info.subtitles).filter_map(|stream| stream.language.as_deref());
    let beside = files.iter().filter_map(|file| match &file.role {
        FileRole::Subtitle(tags) => tags.language.as_deref(),
        _ => None,
    });
    inside.chain(beside)
}

/// Every stream of a video in words.
pub fn stream_facts(info: &MediaInfo) -> Vec<Fact> {
    let mut facts = Vec::new();
    if let Some(video) = &info.video {
        let mut parts = vec![codec_text(&video.codec), format!("{} × {}", video.width, video.height)];
        parts.extend(video.hdr.iter().rev().map(|format| hdr_text(*format).to_owned()));
        parts.extend(video.bit_depth.map(|bits| format!("{bits} bit")));
        parts.extend(video.frame_rate.map(|rate| format!("{} fps", trimmed(rate))));
        parts.extend(video.bitrate.map(bitrate));
        facts.push(Fact::new(t("media.video"), parts.join(", ")));
    }
    for (index, stream) in info.audio.iter().enumerate() {
        let mut parts: Vec<String> = stream.language.as_deref().map(i18n::language).into_iter().collect();
        parts.push(audio_text(stream));
        parts.extend(stream.bitrate.map(bitrate));
        parts.extend(stream.title.clone());
        facts.push(Fact::new(if index == 0 { t("media.audio") } else { "" }, parts.join(", ")));
    }
    if !info.subtitles.is_empty() {
        let mut names: Vec<String> = Vec::new();
        for stream in &info.subtitles {
            let mut name = stream.language.as_deref().map_or(t("media.unknown").to_owned(), i18n::language);
            if stream.forced {
                name = format!("{name} ({})", t("media.forced"));
            }
            if !names.contains(&name) {
                names.push(name);
            }
        }
        facts.push(Fact::new(t("media.subtitles"), names.join(", ")));
    }
    facts
}

#[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "one decimal place is shown")]
fn bitrate(bits: u64) -> String {
    if bits < 1_000_000 {
        format!("{} kbit/s", bits / 1000)
    } else {
        format!("{} Mbit/s", decimal((bits as f64 / 1e6) as f32))
    }
}

/// 23.976 stays, 25.0 becomes 25.
fn trimmed(rate: f32) -> String {
    let text = format!("{rate:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if i18n::is_german() { text.replace('.', ",") } else { text.to_owned() }
}
