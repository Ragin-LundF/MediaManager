use std::path::{Path, PathBuf};

use gpui_kit::base::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};
use mm_domain::files::{FileRole, MediaFile};

use super::words::resolution_text;
use crate::app::commands;
use crate::app::i18n::{self, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::toast_problem;

/// Where a file is, as long as its library knows the folder.
pub fn file_path(file: &MediaFile, cx: &App) -> Option<PathBuf> {
    let mut roots = LibraryData::global(cx).libraries().iter().flat_map(|library| &library.roots);
    Some(roots.find(|root| root.id == file.root_id)?.path.join(&file.path))
}

/// Shows a file in the Finder, or plays it with the default player. A link to something else is only shown.
pub fn open_file(file: &MediaFile, plays: bool, window: &mut Window, cx: &mut App) {
    // The paths of an offline library can be from somebody else.
    if let Some(reason) = commands::locked(cx) {
        return toast_problem(reason, window, cx);
    }
    let Some(path) = file_path(file, cx) else {
        return toast_problem(t("error.not_found"), window, cx);
    };
    // One look at the disk after a click: the system would stay silent about a file that is gone.
    if !path.exists() {
        toast_problem(t("error.not_found"), window, cx);
    } else if let Some(target) = playable(&path).filter(|_| plays) {
        cx.open_with_system(&target);
    } else {
        cx.reveal_path(&path);
    }
}

/// The real file behind a video's path. A link named like a video could lead to a program, which the system would start,
/// so the target must be a file of the same type, or a folder for a disc.
fn playable(path: &Path) -> Option<PathBuf> {
    let target = path.canonicalize().ok()?;
    let is_same_kind = match (path.extension(), target.extension()) {
        (Some(named), Some(real)) => named.eq_ignore_ascii_case(real) && target.is_file(),
        (None, None) => target.is_dir(),
        _ => false,
    };
    is_same_kind.then_some(target)
}

/// The videos, one list per version; the parts of a split video stand together, in order.
pub fn versions(files: &[MediaFile]) -> Vec<Vec<&MediaFile>> {
    let mut versions: Vec<Vec<&MediaFile>> = Vec::new();
    for file in files.iter().filter(|file| file.role == FileRole::Video) {
        let fits = |version: &&mut Vec<&MediaFile>| {
            let first = version[0];
            file.part.is_some() && first.part.is_some() && first.part != file.part && first.version == file.version
        };
        match versions.iter_mut().find(fits) {
            Some(version) => version.push(file),
            None => versions.push(vec![file]),
        }
    }
    for version in &mut versions {
        version.sort_by_key(|file| file.part);
    }
    versions
}

/// What tells the versions apart: their label, else their resolution, else their number. No two are the same.
pub fn version_names(versions: &[Vec<&MediaFile>]) -> Vec<String> {
    let name = |version: &Vec<&MediaFile>| {
        let resolution = || Some(resolution_text(version[0].info.as_ref()?.video.as_ref()?.resolution()).to_owned());
        version[0].version.clone().or_else(resolution)
    };
    let names: Vec<Option<String>> = versions.iter().map(name).collect();
    let is_unique = |name: &Option<String>| names.iter().filter(|other| *other == name).count() == 1;
    let numbered = |(index, name): (usize, &Option<String>)| match name {
        Some(text) if is_unique(name) => text.clone(),
        Some(text) => format!("{text} ({})", index + 1),
        None => tr("media.version_number", &[("n", &(index + 1))]),
    };
    names.iter().enumerate().map(numbered).collect()
}

/// All files with their size. A click shows one in the Finder.
pub fn file_list(files: &[MediaFile], cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let mut files: Vec<&MediaFile> = files.iter().collect();
    files.sort_by_key(|file| (order(&file.role), file.part, &file.path));
    div().flex().flex_col().children(files.into_iter().enumerate().map(|(index, file)| {
        let name = file.path.file_name().unwrap_or(file.path.as_os_str()).to_string_lossy().into_owned();
        let tip = tr("media.reveal", &[("name", &name)]);
        let file = file.clone();
        Button::new(("file", index))
            .accessibility_label(tip.clone())
            .w_full()
            .min_h(px(32.))
            .px(px(4.))
            .gap(px(10.))
            .text_size(theme.text.body)
            .when(index > 0, |row| row.border_t_1().border_color(theme.colors.line))
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.bg(theme.colors.selected))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .child(icon(role_icon(&file.role), px(16.)).text_color(theme.colors.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(if file.missing {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(theme.colors.error)
                    .child(icon("circle-alert", px(14.)))
                    .child(t("media.missing"))
            } else {
                div().text_color(theme.colors.text_muted).child(i18n::size(file.size))
            })
            .on_click(move |_, window, cx| open_file(&file, false, window, cx))
    }))
}

fn order(role: &FileRole) -> u8 {
    match role {
        FileRole::Video => 0,
        FileRole::Audio => 1,
        FileRole::Subtitle(_) => 2,
        FileRole::Nfo => 3,
        FileRole::Artwork(_) => 4,
        FileRole::Trailer => 5,
        FileRole::Extra | FileRole::Sample | FileRole::Theme => 6,
        FileRole::Other => 7,
    }
}

fn role_icon(role: &FileRole) -> &'static str {
    match role {
        FileRole::Video => "clapperboard",
        FileRole::Trailer | FileRole::Extra | FileRole::Sample => "film",
        FileRole::Audio | FileRole::Theme => "music",
        FileRole::Subtitle(_) => "captions",
        FileRole::Nfo => "file-text",
        FileRole::Artwork(_) => "image",
        FileRole::Other => "file",
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{MediaFileId, RootId, Timestamp};

    use super::*;

    fn video(name: &str, part: Option<u8>, version: Option<&str>) -> MediaFile {
        MediaFile {
            id: MediaFileId(1),
            root_id: RootId(1),
            path: name.into(),
            role: FileRole::Video,
            size: 1,
            modified: Timestamp(0),
            part,
            version: version.map(str::to_owned),
            missing: false,
            info: None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_program_is_not_played() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        std::fs::write(at("real.MKV"), "").unwrap();
        std::fs::write(at("run.command"), "").unwrap();
        std::fs::write(at("tool"), "").unwrap();
        for name in ["VIDEO_TS", "Tool.app"] {
            std::fs::create_dir(at(name)).unwrap();
        }
        let links = [("film.mkv", "real.MKV"), ("a.mkv", "run.command"), ("b.mkv", "Tool.app"), ("BDMV", "Tool.app")];
        for (name, target) in links.into_iter().chain([("HVDVD_TS", "tool")]) {
            std::os::unix::fs::symlink(at(target), at(name)).unwrap();
        }
        let plays = |name: &str| playable(&at(name)).is_some();
        assert!(["real.MKV", "film.mkv", "VIDEO_TS"].into_iter().all(plays));
        assert!(!["a.mkv", "b.mkv", "BDMV", "HVDVD_TS", "gone.mkv"].into_iter().any(plays));
    }

    #[test]
    fn parts_belong_together_and_versions_apart() {
        let files = [
            video("a2", Some(2), None),
            video("a1", Some(1), None),
            video("b", None, Some("Final Cut")),
            video("c", None, None),
        ];
        let versions = versions(&files);
        let names: Vec<Vec<&str>> =
            versions.iter().map(|version| version.iter().filter_map(|file| file.path.to_str()).collect()).collect();
        assert_eq!(names, [vec!["a1", "a2"], vec!["b"], vec!["c"]]);
        assert_eq!(version_names(&versions)[1], "Final Cut");
        assert_ne!(version_names(&versions)[0], version_names(&versions)[2]);
    }
}
