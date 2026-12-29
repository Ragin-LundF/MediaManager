use crate::app::i18n::Text;

/// The page "Log". Not to be mistaken for the log file.
pub const TEXTS: &[Text] = &[
    ("menu.log", "Log", "Protokoll"),
    ("palette.log", "Show the log", "Protokoll zeigen"),
    ("activity.log", "Show log", "Protokoll zeigen"),
    ("logbook.title", "Log", "Protokoll"),
    ("logbook.all", "All", "Alles"),
    ("logbook.problems", "Problems", "Probleme"),
    ("logbook.problem", "Problem", "Problem"),
    ("logbook.hint", "Hint", "Hinweis"),
    ("logbook.copy", "Copy", "Kopieren"),
    ("logbook.copy_one", "Copy this entry", "Diesen Eintrag kopieren"),
    ("logbook.show_file", "Show log file", "Protokolldatei zeigen"),
    ("logbook.no_file", "There is no log file here", "Hier gibt es keine Protokolldatei"),
    ("logbook.empty", "Nothing has happened yet", "Noch ist nichts passiert"),
    (
        "logbook.empty_text",
        "Messages, finished jobs and changed files appear here until you quit the app.",
        "Hier stehen Meldungen, beendete Arbeiten und geänderte Dateien, bis du die App beendest.",
    ),
    ("logbook.no_problems", "No problems", "Keine Probleme"),
    (
        "logbook.no_problems_text",
        "Everything has worked since you opened the app.",
        "Seit dem Start der App hat alles geklappt.",
    ),
    ("logbook.title_one", "{n} title", "{n} Titel"),
    ("logbook.titles", "{n} titles", "{n} Titel"),
    ("logbook.of_titles", "{a} of {b} titles", "{a} von {b} Titeln"),
    ("logbook.file", "{n} file", "{n} Datei"),
    ("logbook.files", "{n} files", "{n} Dateien"),
    ("logbook.of_files", "{a} of {b} files", "{a} von {b} Dateien"),
    ("logbook.more", "And {n} more files", "Und {n} weitere Dateien"),
    ("logbook.more_one", "And {n} more file", "Und {n} weitere Datei"),
    ("logbook.more_problems", "And {n} more problems", "Und {n} weitere Probleme"),
    ("logbook.more_problems_one", "And {n} more problem", "Und {n} weiteres Problem"),
];
