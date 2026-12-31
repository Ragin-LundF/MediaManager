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
        "The folder for the data of the app cannot be used. Make room on its drive, or check its permissions.",
        "Der Datenordner der App ist nicht benutzbar. Schaffe Platz auf seinem Laufwerk oder prüfe seine Rechte.",
    ),
    (
        "error.before_update",
        "This version of the app has to update your library, and makes a copy of it first. That copy failed, so nothing \
         was changed. Make room on the drive, or check the permissions of the folder for the data of the app, and start \
         again.",
        "Diese Version der App muss deine Bibliothek aktualisieren und legt vorher eine Kopie an. Das ging schief, deshalb \
         wurde nichts geändert. Schaffe Platz auf dem Laufwerk oder prüfe die Rechte des Datenordners der App, und starte \
         neu.",
    ),
    (
        "error.ends_early",
        "The end of the file is missing. The video may be damaged.",
        "Das Ende der Datei fehlt. Das Video könnte beschädigt sein.",
    ),
    (
        "error.cannot_check",
        "Not checked: these files do not say how long they should be. Most MKV, WebM, MP4 and MOV files do.",
        "Nicht geprüft: Diese Dateien geben nicht an, wie lang sie sein müssen. Die meisten MKV, WebM, MP4 und MOV tun es.",
    ),
    (
        "error.secrets",
        "The stored keys cannot be read or saved. If macOS asked about the keychain, start the app again and allow it.",
        "Die gespeicherten Schlüssel lassen sich nicht lesen oder sichern. Falls macOS nach dem Schlüsselbund gefragt hat, starte die App neu und erlaube es.",
    ),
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
    (
        "error.changed",
        "It has changed meanwhile, so nothing was written. Do it again to see a new preview.",
        "Es hat sich inzwischen geändert, deshalb wurde nichts geschrieben. Starte es noch einmal, um eine neue Vorschau zu sehen.",
    ),
    (
        "error.files_changed",
        "Something has changed since the preview, so nothing was written. Look at a new one.",
        "Seit der Vorschau hat sich etwas geändert, deshalb wurde nichts geschrieben. Bitte neu ansehen.",
    ),
    (
        "error.changed_meanwhile",
        "You changed this title while its data was on the way. It stays as you left it.",
        "Du hast den Titel geändert, während seine Daten unterwegs waren. Er bleibt, wie du ihn hast.",
    ),
    (
        "error.others_left",
        "Files that do not belong to the title stayed there.",
        "Dateien, die nicht zum Titel gehören, sind dort geblieben.",
    ),
    (
        "error.unclear",
        "Files that change names with each other: it is not certain whether that had happened. Check the names yourself.",
        "Dateien, die ihre Namen tauschen: Es ist nicht sicher, ob das schon passiert war. Prüfe die Namen selbst.",
    ),
    (
        "error.not_trashed",
        "Renamed, but an unwanted file could not go to the Trash. It is still there.",
        "Umbenannt, aber eine unerwünschte Datei konnte nicht in den Papierkorb. Sie ist noch da.",
    ),
    (
        "error.trash_failed",
        "This drive has no Trash that can be used, so the old file stayed. On a NAS, switch on the recycle bin of the shared folder, or allow deleting for good in Settings, System.",
        "Dieses Laufwerk hat keinen nutzbaren Papierkorb, deshalb ist die alte Datei geblieben. Schalte auf einem NAS den Papierkorb des freigegebenen Ordners ein, oder erlaube in Einstellungen, System das endgültige Löschen.",
    ),
    (
        "error.deleted_in_part",
        "Only some of its files could be deleted, for good. The log names them. The rest stayed.",
        "Nur ein Teil der Dateien ließ sich löschen, und das endgültig. Das Protokoll nennt sie. Der Rest ist geblieben.",
    ),
    (
        "error.in_trash",
        "The rename put this in the Trash, and it is still there. Put it back yourself if you need it.",
        "Das hat die Umbenennung in den Papierkorb gelegt, und dort liegt es noch. Hole es selbst zurück, wenn du es brauchst.",
    ),
    (
        "error.missing",
        "The file has none of these names any more. Everything else was finished.",
        "Die Datei gibt es unter keinem dieser Namen mehr. Alles andere ist erledigt.",
    ),
    ("error.invalid_path", "This path cannot be used.", "Dieser Pfad ist nicht benutzbar."),
    ("error.invalid_data", "The content cannot be read.", "Der Inhalt ist nicht lesbar."),
    (
        "error.not_an_artist",
        "This folder is a category, not an artist, but media servers take it for one because of this file. It stays as it is.",
        "Dieser Ordner ist eine Kategorie, kein Interpret, aber Medienserver halten ihn wegen dieser Datei für einen. Sie bleibt, wie sie ist.",
    ),
    (
        "error.no_own_folder",
        "It has no folder for itself alone, so there is no place for its files.",
        "Es hat keinen Ordner für sich allein, deshalb gibt es keinen Platz für die Dateien.",
    ),
    (
        "error.tool_missing",
        "ffprobe is not installed. Install FFmpeg to read video details.",
        "ffprobe ist nicht installiert. Installiere FFmpeg, um Videodaten zu lesen.",
    ),
    (
        "error.ytdlp_missing",
        "yt-dlp is not installed. Install it to load trailers, or choose it in Settings, System.",
        "yt-dlp ist nicht installiert. Installiere es, um Trailer zu laden, oder wähle es in Einstellungen, System.",
    ),
    (
        "error.trailer_failed",
        "The trailer could not be loaded. Choose it once more, or another one, in the menu of the title. If none works, update yt-dlp; the log file says more.",
        "Der Trailer ließ sich nicht laden. Wähle ihn im Menü des Titels noch einmal aus, oder einen anderen. Klappt keiner, aktualisiere yt-dlp; mehr steht in der Protokolldatei.",
    ),
    (
        "error.no_trailer",
        "No trailer is known. Another match may find one.",
        "Kein Trailer bekannt. Neu zuordnen findet vielleicht einen.",
    ),
    (
        "error.not_probed",
        "Its video data is not read yet, so subtitles inside it are unknown and none was loaded. Try again when it is there; it needs ffprobe (Settings, System).",
        "Die Videodaten sind noch nicht gelesen. Untertitel im Video sind damit unbekannt, und es wurde keiner geladen. Versuche es wieder, wenn sie da sind; dafür ist ffprobe nötig (Einstellungen, System).",
    ),
    ("error.no_subtitle", "A subtitle was not found in every language.", "Nicht in jeder Sprache gibt es Untertitel."),
    (
        "error.quota_used",
        "Your account has no downloads left today.",
        "Dein Konto hat heute keine Downloads mehr übrig.",
    ),
    ("error.network", "No connection to the server.", "Keine Verbindung zum Server."),
    ("error.rate_limited", "Too many requests. Try again later.", "Zu viele Anfragen. Versuche es später erneut."),
    ("error.unauthorized", "The API key is missing or wrong.", "Der API-Schlüssel fehlt oder ist falsch."),
    (
        "error.account_limit",
        "The account there is full. The rest was sent.",
        "Das Konto dort ist voll. Der Rest wurde übertragen.",
    ),
    (
        "error.unknown_folders",
        "The server has none of the changed folders. Check its folders in Settings, Connections.",
        "Der Server hat keinen der geänderten Ordner. Prüfe seine Ordner in Einstellungen, Verbindungen.",
    ),
    (
        "error.other_sync",
        "Another sync came first. Compare again when it is done.",
        "Ein anderer Abgleich kam zuvor. Vergleiche noch einmal, wenn er fertig ist.",
    ),
    ("error.stopped", "Cancelled.", "Abgebrochen."),
    ("error.no_match", "No title fits well enough.", "Kein Titel passt gut genug."),
    ("error.no_title", "A title is needed.", "Ein Titel ist nötig."),
    (
        "error.other_artist",
        "The tags of the tracks say who the artist is. Here only the spelling of the name can change.",
        "Die Tags der Titel sagen, wer der Interpret ist. Hier lässt sich nur die Schreibweise ändern.",
    ),
    ("error.locked", "This title is locked.", "Dieser Titel ist gesperrt."),
    (
        "error.episode_locked",
        "{episode} is locked. Unlock this episode first; nothing was changed.",
        "{episode} ist gesperrt. Entsperre diese Folge zuerst; nichts wurde geändert.",
    ),
    (
        "error.number_taken",
        "Another file is {number} already. Change the numbers of both files together.",
        "Eine andere Datei ist schon {number}. Ändere die Nummern beider Dateien zusammen.",
    ),
    ("error.not_matched", "Match this title first.", "Ordne diesen Titel zuerst zu."),
    (
        "error.unused_artwork",
        "None of your media servers shows this kind of image.",
        "Keiner deiner Medienserver zeigt diese Art von Bild.",
    ),
    ("error.template", "The naming rule has a mistake.", "Die Namensregel hat einen Fehler."),
];
