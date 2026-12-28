use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("error.no_folder", "A library needs a folder.", "Eine Bibliothek braucht einen Ordner."),
    (
        "error.folder_overlaps",
        "{path} already belongs to {name}. Choose another folder.",
        "{path} gehört schon zu {name}. Wähle einen anderen Ordner.",
    ),
    ("error.gone", "This is no longer in the library.", "Das ist nicht mehr in der Bibliothek."),
    (
        "error.newer_database",
        "It was changed by a newer version of the app. Update the app.",
        "Sie wurde von einer neueren Version der App geändert. Aktualisiere die App.",
    ),
    (
        "error.data_folder",
        "The folder for the data of the app cannot be used. Check its permissions.",
        "Der Datenordner der App ist nicht benutzbar. Prüfe seine Rechte.",
    ),
    ("error.keychain", "The keychain refused access.", "Der Schlüsselbund hat den Zugriff verweigert."),
    ("error.database", "The library file cannot be read.", "Die Bibliotheksdatei ist nicht lesbar."),
    (
        "error.internal",
        "Something unexpected went wrong. Try again.",
        "Etwas Unerwartetes ging schief. Versuche es erneut.",
    ),
    (
        "error.not_found",
        "Not found. Check that the drive is connected.",
        "Nicht gefunden. Prüfe, ob das Laufwerk verbunden ist.",
    ),
    (
        "error.permission",
        "No permission. Allow access to the folder.",
        "Kein Zugriff. Erlaube den Zugriff auf den Ordner.",
    ),
    ("error.disk_full", "The drive is full.", "Das Laufwerk ist voll."),
    ("error.target_exists", "A file with this name exists already.", "Eine Datei mit diesem Namen gibt es schon."),
    ("error.invalid_path", "This path cannot be used.", "Dieser Pfad ist nicht benutzbar."),
    ("error.invalid_data", "The content cannot be read.", "Der Inhalt ist nicht lesbar."),
    (
        "error.tool_missing",
        "ffprobe is not installed. Install FFmpeg to read video details.",
        "ffprobe ist nicht installiert. Installiere FFmpeg, um Videodaten zu lesen.",
    ),
    ("error.network", "No connection to the server.", "Keine Verbindung zum Server."),
    ("error.rate_limited", "Too many requests. Try again later.", "Zu viele Anfragen. Versuche es später erneut."),
    ("error.unauthorized", "The API key is missing or wrong.", "Der API-Schlüssel fehlt oder ist falsch."),
    ("error.no_match", "No title fits well enough.", "Kein Titel passt gut genug."),
];
