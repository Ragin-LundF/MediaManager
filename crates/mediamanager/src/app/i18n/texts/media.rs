use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("media.files", "Files", "Dateien"),
    ("media.missing", "not found", "nicht gefunden"),
    ("media.damaged", "The video may be damaged.", "Das Video könnte beschädigt sein."),
    ("media.problem_empty", "The file is empty.", "Die Datei ist leer."),
    ("media.problem_unreadable", "It cannot be read as a video.", "Es ist nicht als Video lesbar."),
    ("media.problem_no_video", "There is no picture in it.", "Es enthält kein Bild."),
    (
        "media.problem_short",
        "It is much shorter than the title should be.",
        "Es ist viel kürzer, als der Titel sein sollte.",
    ),
    ("media.problem_ends_early", "The end of the file is missing.", "Das Ende der Datei fehlt."),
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
