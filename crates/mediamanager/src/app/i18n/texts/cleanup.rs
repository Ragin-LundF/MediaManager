use super::Text;

pub const TEXTS: &[Text] = &[
    ("menu.cleanup", "Clean Up", "Aufräumen"),
    ("palette.cleanup", "Clean up what deleted videos leave behind", "Aufräumen, was gelöschte Videos zurücklassen"),
    ("cleanup.libraries", "Look through", "Durchsuchen"),
    ("cleanup.look", "Look", "Nachsehen"),
    ("cleanup.start", "What deleted videos leave behind", "Was gelöschte Videos zurücklassen"),
    (
        "cleanup.start_text",
        "The app looks for empty folders, folders without a video, samples, and files on your list in Settings, \
         Renaming. Looking changes nothing. Scan your libraries first, so that the app knows what belongs to your \
         titles. Files that changed in the last 24 hours and new folders are left out.",
        "Die App sucht leere Ordner, Ordner ohne Video, Samples und Dateien auf deiner Liste in Einstellungen, \
         Umbenennen. Das Nachsehen ändert nichts. Lies deine Bibliotheken vorher ein, damit die App weiß, was zu \
         deinen Titeln gehört. Dateien, die sich in den letzten 24 Stunden geändert haben, und neue Ordner bleiben außen vor.",
    ),
    ("cleanup.no_library", "Nothing to look through", "Nichts zum Durchsuchen"),
    (
        "cleanup.no_library_text",
        "This is for libraries with movies or series. Add one first.",
        "Das ist für Bibliotheken mit Filmen oder Serien. Füge zuerst eine hinzu.",
    ),
    ("cleanup.looking", "Looking…", "Sieht nach …"),
    ("cleanup.folders", "Folders so far: {n}", "Ordner bisher: {n}"),
    ("cleanup.failed", "That did not work", "Das hat nicht geklappt"),
    ("cleanup.none", "Nothing was left behind", "Nichts ist zurückgeblieben"),
    (
        "cleanup.none_text",
        "What the app is not sure about is not listed: unknown files, hidden files, and folders that anything in your \
         libraries still uses.",
        "Was die App nicht sicher einordnen kann, steht hier nicht: unbekannte Dateien, versteckte Dateien und Ordner, \
         die etwas in deinen Bibliotheken noch benutzt.",
    ),
    (
        "cleanup.away",
        "Not looked at, because the drive is away: {folders}",
        "Nicht durchsucht, weil das Laufwerk fehlt: {folders}",
    ),
    (
        "cleanup.incomplete",
        "Nothing is listed for {folders}: most videos that the app knows there are missing, so a part of the drive may \
         be away. If you deleted them yourself, remove these titles from the library first (filter “Video not found”).",
        "Für {folders} steht hier nichts: Die meisten Videos, die die App dort kennt, fehlen. Vielleicht ist ein Teil \
         des Laufwerks nicht da. Hast du sie selbst gelöscht, entferne diese Titel zuerst aus der Bibliothek (Filter \
         „Video nicht gefunden“).",
    ),
    ("cleanup.empty", "Empty folders", "Leere Ordner"),
    ("cleanup.no_video", "Folders without a video", "Ordner ohne Video"),
    ("cleanup.no_video_hint", "only NFO files, images and subtitles", "nur NFO-Dateien, Bilder und Untertitel"),
    ("cleanup.samples", "Samples", "Samples"),
    (
        "cleanup.samples_hint",
        "short videos beside their movie or episode",
        "kurze Videos neben ihrem Film oder ihrer Folge",
    ),
    ("cleanup.unwanted", "Unwanted files", "Unerwünschte Dateien"),
    (
        "cleanup.unwanted_hint",
        "in the folders of your titles, on your list in Settings, Renaming",
        "in den Ordnern deiner Titel, auf deiner Liste in Einstellungen, Umbenennen",
    ),
    ("cleanup.all_of", "All: {name}", "Alle: {name}"),
    ("cleanup.files", "Files: {n}", "Dateien: {n}"),
    ("cleanup.picked", "Picked: {n} · {size}", "Ausgewählt: {n} · {size}"),
    ("cleanup.pick", "Pick what should go", "Wähle aus, was weg soll"),
    ("cleanup.running", "The last ones are still on their way.", "Die letzten sind noch unterwegs."),
    ("cleanup.ask", "Move {n} leftovers to the Trash?", "{n} Überbleibsel in den Papierkorb legen?"),
    ("cleanup.ask_one", "Move “{name}” to the Trash?", "„{name}“ in den Papierkorb legen?"),
    (
        "cleanup.ask_text",
        "Folders go as a whole. Each entry is looked at again before. What is not exactly as it was shown stays, and \
         the activity says so.",
        "Ordner gehen als Ganzes. Jeder Eintrag wird vorher noch einmal geprüft. Was nicht mehr genau so ist wie \
         gezeigt, bleibt, und die Aktivität sagt es.",
    ),
    ("job.cleanup", "Moving leftovers to the Trash", "Überbleibsel in den Papierkorb legen"),
    (
        "job.cleanup_changed",
        "It is not as it was shown any more, so it stayed. Look again to see what it is now.",
        "Es ist nicht mehr so wie gezeigt und blieb deshalb liegen. Sieh noch einmal nach, was es jetzt ist.",
    ),
];
