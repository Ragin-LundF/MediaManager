use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("menu.duplicates", "Duplicates", "Duplikate"),
    (
        "palette.duplicates",
        "Show duplicate movies, versions and episodes",
        "Doppelte Filme, Versionen und Folgen zeigen",
    ),
    ("duplicates.movies", "Movies", "Filme"),
    ("duplicates.versions", "Versions", "Versionen"),
    ("duplicates.episodes", "Episodes", "Folgen"),
    ("duplicates.spare", "Titles: {n} · smaller copies: {size}", "Titel: {n} · kleinere Kopien: {size}"),
    ("duplicates.copies", "{n} copies", "{n} Kopien"),
    ("duplicates.none", "Everything is there once", "Alles ist nur einmal da"),
    (
        "duplicates.none_text",
        "Movies count as the same when a provider knows them under the same id. Without a match, title and year decide. \
         Movies and episodes with several versions show here as well.",
        "Filme gelten als gleich, wenn ein Anbieter sie unter derselben ID führt. Ohne Zuordnung zählen Titel und Jahr. \
         Filme und Folgen mit mehreren Versionen stehen ebenfalls hier.",
    ),
    ("duplicates.not_loaded", "The copies could not be compared", "Die Kopien ließen sich nicht vergleichen"),
    ("duplicates.open", "Open title", "Titel öffnen"),
    ("duplicates.merge", "Make them versions…", "Zu Versionen machen …"),
    ("versions.trash_ask", "Move this version to the Trash?", "Diese Version in den Papierkorb legen?"),
    (
        "versions.trash_text",
        "The other versions stay, and so do your notes and marks.",
        "Die anderen Versionen bleiben, ebenso deine Notizen und Markierungen.",
    ),
    ("versions.trash_named", "Move {name} to the Trash", "{name} in den Papierkorb legen"),
    (
        "versions.last_video",
        "No other whole video of this title was found, so this one stays. Move the title to the Trash instead.",
        "Kein anderes vollständiges Video dieses Titels gefunden, daher bleibt dieses. Lege stattdessen den Titel in den \
         Papierkorb.",
    ),
    (
        "versions.linked_to",
        "Another file in your libraries is a link that leads to this one, or could not be checked. Nothing was removed.",
        "Eine andere Datei in deinen Bibliotheken ist eine Verknüpfung auf diese oder war nicht prüfbar. Nichts wurde \
         entfernt.",
    ),
    (
        "versions.is_disc",
        "A version that is a disc cannot be removed here.",
        "Eine Version, die eine Disc ist, lässt sich hier nicht entfernen.",
    ),
    ("versions.languages", "Languages", "Sprachen"),
    ("versions.path", "Path", "Pfad"),
    ("versions.count", "{n} versions", "{n} Versionen"),
    ("versions.parts", "{n} parts", "{n} Teile"),
    ("versions.edit", "Versions…", "Versionen …"),
    ("versions.title", "Versions of {name}", "Versionen von {name}"),
    (
        "versions.text",
        "Names tell the versions apart, also when you rename the files. An empty name goes back to what the file says. \
         Nothing changes in your folders here.",
        "Die Namen unterscheiden die Versionen, auch beim Umbenennen der Dateien. Ein leerer Name wird wieder zu dem, \
         was die Datei sagt. In deinen Ordnern ändert sich hier nichts.",
    ),
    ("versions.name", "Name of the version", "Name der Version"),
    ("versions.split", "Make it a movie of its own", "Zu einem eigenen Film machen"),
    ("versions.split_done", "The version becomes a movie of its own", "Die Version wird ein eigener Film"),
    ("versions.save", "Save names", "Namen speichern"),
    ("bulk.merge", "Merge into one movie…", "Zu einem Film zusammenfassen …"),
    ("merge.title", "Which movie stays?", "Welcher Film bleibt?"),
    (
        "merge.text",
        "The videos of the others become versions of it. Watched, your rating and your note are taken over where it has \
         none. Title, plot, tags and other details of the others are forgotten. Nothing changes in your folders.",
        "Die Videos der anderen werden Versionen davon. Gesehen, deine Wertung und deine Notiz werden übernommen, wo \
         er keine hat. Titel, Handlung, Tags und andere Angaben der anderen werden vergessen. In deinen Ordnern \
         ändert sich nichts.",
    ),
    ("merge.do", "Merge {n} movies", "{n} Filme zusammenfassen"),
    (
        "merge.other_folder",
        "Only movies in the same folder of a library can become one.",
        "Nur Filme im selben Ordner einer Bibliothek können einer werden.",
    ),
];
