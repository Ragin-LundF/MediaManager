//! What kind of file an extension stands for.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Video,
    Audio,
    Subtitle,
    Image,
    Nfo,
}

const VIDEO: &[&str] = &[
    "3gp", "asf", "asx", "avc", "avi", "bdmv", "bin", "bivx", "braw", "dat", "disc", "divx", "dv", "dvr-ms", "evo",
    "fli", "flv", "h264", "ifo", "img", "iso", "m2ts", "m2v", "m4v", "mk3d", "mkv", "mov", "mp4", "mpeg", "mpg",
    "mt2s", "mts", "nrg", "nsv", "nuv", "ogm", "pva", "qt", "rm", "rmvb", "strm", "svq3", "ts", "ty", "viv", "vob",
    "vp3", "webm", "wmv", "xvid",
];
const AUDIO: &[&str] = &[
    "a52", "aa3", "aac", "ac3", "adt", "adts", "aif", "aiff", "alac", "ape", "at3", "atrac", "au", "dts", "dtshd",
    "flac", "m4a", "m4b", "m4p", "mid", "midi", "mka", "mlp", "mp3", "mpa", "oga", "ogg", "pcm", "ra", "ram", "thd",
    "tta", "wav", "wave", "wma",
];
const SUBTITLE: &[&str] = &[
    "aqt", "ass", "cvd", "dks", "jss", "mpl", "pgs", "pjs", "psb", "rt", "smi", "srt", "ssa", "ssf", "sub", "sup",
    "svcd", "ttxt", "usf", "vobsub", "vtt",
];
const IMAGE: &[&str] = &["bmp", "gif", "jpeg", "jpg", "png", "tbn", "webp"];

fn type_of(extension: &str) -> Option<FileType> {
    let extension = extension.to_ascii_lowercase();
    let is_in = |list: &[&str]| list.contains(&extension.as_str());
    if is_in(VIDEO) {
        Some(FileType::Video)
    } else if is_in(IMAGE) {
        Some(FileType::Image)
    } else if is_in(SUBTITLE) {
        Some(FileType::Subtitle)
    } else if is_in(AUDIO) {
        Some(FileType::Audio)
    } else if extension == "nfo" {
        Some(FileType::Nfo)
    } else {
        None
    }
}

/// Splits a file name into its stem and type. Unknown extensions stay in the stem: they are often part of the title.
pub fn split(file_name: &str) -> (&str, Option<FileType>) {
    match file_name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => match type_of(extension) {
            Some(file_type) => (stem, Some(file_type)),
            None => (file_name, None),
        },
        _ => (file_name, None),
    }
}
