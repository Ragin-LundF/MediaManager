use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("menu.duplicates", "Duplicate Movies", "Doppelte Filme"),
    ("palette.duplicates", "Show movies that are there twice", "Doppelte Filme zeigen"),
    ("duplicates.count_one", "<b>1 movie</b> is there more than once", "<b>1 Film</b> ist mehrfach vorhanden"),
    ("duplicates.count", "<b>{n} movies</b> are there more than once", "<b>{n} Filme</b> sind mehrfach vorhanden"),
    ("duplicates.copies", "{n} copies", "{n} Kopien"),
    ("duplicates.none", "Every movie is there once", "Jeder Film ist nur einmal da"),
    (
        "duplicates.none_text",
        "Movies count as the same when a provider knows them under the same id. Without a match, title and year decide.",
        "Filme gelten als gleich, wenn ein Anbieter sie unter derselben ID führt. Ohne Zuordnung zählen Titel und Jahr.",
    ),
    ("duplicates.not_loaded", "The copies could not be compared", "Die Kopien ließen sich nicht vergleichen"),
    ("duplicates.open", "Open title", "Titel öffnen"),
    ("duplicates.merge", "Make them versions…", "Zu Versionen machen …"),
    ("versions.languages", "Languages", "Sprachen"),
    ("versions.path", "Path", "Pfad"),
    ("versions.count", "{n} versions", "{n} Versionen"),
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
