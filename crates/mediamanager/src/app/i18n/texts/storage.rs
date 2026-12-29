use super::Text;

pub const TEXTS: &[Text] = &[
    ("menu.storage", "Storage", "Speicherplatz"),
    ("palette.storage", "Show storage: drives and libraries", "Speicherplatz zeigen: Laufwerke und Bibliotheken"),
    ("storage.drives", "Drives", "Laufwerke"),
    ("storage.space", "{free} free of {total}", "{free} frei von {total}"),
    ("storage.asking", "Asking the drive…", "Das Laufwerk wird gefragt …"),
    ("storage.not_connected", "Not connected", "Nicht verbunden"),
    ("storage.no_answer", "The drive does not say how full it is", "Das Laufwerk sagt nicht, wie voll es ist"),
    ("storage.libraries", "Libraries", "Bibliotheken"),
    (
        "storage.note",
        "Size of the video files as of the last scan, in libraries with music that of the tracks. Trailers, extras, \
         subtitles and images do not count.",
        "Größe der Videodateien beim letzten Einlesen, in Bibliotheken mit Musik die der Titel. Trailer, Extras, \
         Untertitel und Bilder zählen nicht.",
    ),
    ("storage.videos", "Video files: {n}", "Videodateien: {n}"),
    ("storage.tracks", "Tracks: {n}", "Titel: {n}"),
    ("storage.unknown", "Resolution not known", "Auflösung nicht bekannt"),
    ("storage.none", "Nothing to add up", "Nichts zum Zusammenzählen"),
    (
        "storage.none_text",
        "Add a library first. Then you see here what its files take and how full its drives are.",
        "Füge zuerst eine Bibliothek hinzu. Dann siehst du hier, was ihre Dateien belegen und wie voll ihre Laufwerke sind.",
    ),
    ("storage.not_loaded", "The sizes could not be added up", "Die Größen ließen sich nicht zusammenzählen"),
];
