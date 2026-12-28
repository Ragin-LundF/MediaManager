use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("settings.offline", "Offline mode", "Offline-Modus"),
    ("settings.words_offline", "notebook travel nas copy away", "notebook reise nas kopie unterwegs"),
    ("settings.offline_folder", "Offline library", "Offline-Bibliothek"),
    (
        "settings.offline_folder_detail",
        "Keeps a copy of the library with small images in a folder, to look things up while your drives are away. It \
         follows the library by itself. Choose an empty folder.",
        "Hält eine Kopie der Bibliothek mit kleinen Bildern in einem Ordner bereit, zum Nachsehen, wenn deine Laufwerke \
         nicht da sind. Sie folgt der Bibliothek von selbst. Wähle einen leeren Ordner.",
    ),
    ("settings.offline_open", "Open an offline library", "Offline-Bibliothek öffnen"),
    (
        "settings.offline_open_detail",
        "Opens a second window. Nothing can be changed there.",
        "Öffnet ein zweites Fenster. Dort lässt sich nichts ändern.",
    ),
    ("offline.written", "Last updated: {time}", "Zuletzt aktualisiert: {time}"),
    (
        "offline.away",
        "The folder cannot be reached. It will be updated later.",
        "Der Ordner ist nicht erreichbar. Er wird später aktualisiert.",
    ),
    (
        "offline.foreign",
        "The folder belongs to another library now. Choose it again to use it for this one.",
        "Der Ordner gehört jetzt zu einer anderen Bibliothek. Wähle ihn neu, um ihn für diese zu nutzen.",
    ),
    ("offline.update", "Update now", "Jetzt aktualisieren"),
    ("offline.other", "Another folder…", "Anderer Ordner …"),
    ("offline.turn_off", "Turn off", "Ausschalten"),
    (
        "offline.off_text",
        "Turning it off deletes nothing: the folder stays as it is.",
        "Das Ausschalten löscht nichts: Der Ordner bleibt, wie er ist.",
    ),
    ("offline.open", "Open offline library…", "Offline-Bibliothek öffnen …"),
    ("offline.open_last", "Open “{name}”", "„{name}“ öffnen"),
    ("offline.replace_title", "Replace this offline library?", "Diese Offline-Bibliothek ersetzen?"),
    (
        "offline.replace_text",
        "There is an offline library in this folder already. This library takes its place.",
        "In diesem Ordner ist schon eine Offline-Bibliothek. Diese Bibliothek kommt an ihre Stelle.",
    ),
    ("offline.replace", "Replace", "Ersetzen"),
    ("offline.line", "Offline library · as of {time} · read only", "Offline-Bibliothek · Stand {time} · nur lesen"),
    ("offline.not_opened", "The offline library cannot be opened", "Die Offline-Bibliothek lässt sich nicht öffnen"),
    (
        "offline.none_there",
        "There is no offline library in this folder.",
        "In diesem Ordner ist keine Offline-Bibliothek.",
    ),
    (
        "offline.damaged",
        "The offline library is damaged. Update it on the computer with the library.",
        "Die Offline-Bibliothek ist beschädigt. Aktualisiere sie auf dem Computer mit der Bibliothek.",
    ),
    (
        "offline.not_empty",
        "There is something else in this folder. Choose an empty one.",
        "In diesem Ordner ist schon etwas anderes. Wähle einen leeren.",
    ),
    ("offline.empty", "This offline library is empty", "Diese Offline-Bibliothek ist leer"),
    (
        "offline.empty_text",
        "There was no library yet when it was written.",
        "Als sie geschrieben wurde, gab es noch keine Bibliothek.",
    ),
];
