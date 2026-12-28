use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("media.files", "Files", "Dateien"),
    ("media.missing", "not found", "nicht gefunden"),
    ("media.reveal", "Show {name} in the Finder", "{name} im Finder zeigen"),
    ("media.subtitles", "Subtitles", "Untertitel"),
    ("media.no_subtitles", "None", "Keine"),
    ("media.unknown", "Unknown", "Unbekannt"),
    ("media.not_probed", "Not read yet", "Noch nicht gelesen"),
    ("media.nfo_current", "On disk", "Vorhanden"),
    ("media.nfo_missing", "Missing", "Fehlt"),
    ("media.nfo_off", "Switched off", "Ausgeschaltet"),
    ("media.video", "Video", "Video"),
    ("media.audio", "Audio", "Ton"),
    ("media.forced", "forced", "erzwungen"),
    ("media.version", "Version", "Version"),
    ("media.version_number", "Version {n}", "Version {n}"),
];
