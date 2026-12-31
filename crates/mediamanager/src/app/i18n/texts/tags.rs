//! Writing tags into MP3 files.

use super::Text;

pub const TEXTS: &[Text] = &[
    ("tags.write", "Write tags…", "Tags schreiben…"),
    ("tags.write_track", "Write tags of this track…", "Tags dieses Titels schreiben…"),
    ("tags.title", "Write tags", "Tags schreiben"),
    (
        "tags.about",
        "The app writes what it shows here into the MP3 files. It empties no field, and the sound and the covers \
         stay. The old tags are saved, so you can restore them on the page of the album.",
        "Die App schreibt in die MP3-Dateien, was sie hier zeigt. Sie leert kein Feld, und Ton und Cover bleiben. Die \
         alten Tags werden gesichert, du kannst sie auf der Seite des Albums wiederherstellen.",
    ),
    ("tags.reading", "Reading the files", "Dateien werden gelesen"),
    (
        "tags.reading_text",
        "The app reads each file as a whole to see what would change. Nothing is written yet.",
        "Die App liest jede Datei ganz, um zu sehen, was sich ändern würde. Noch wird nichts geschrieben.",
    ),
    ("tags.failed", "The tags cannot be compared", "Die Tags lassen sich nicht vergleichen"),
    ("tags.nothing", "Nothing to write", "Nichts zu schreiben"),
    ("tags.nothing_text", "These files have all values already: {n}.", "Diese Dateien haben schon alle Werte: {n}."),
    ("tags.nothing_possible", "No file can get new tags.", "Keine Datei kann neue Tags bekommen."),
    ("tags.unchanged", "Files that have all values already: {n}.", "Dateien, die schon alle Werte haben: {n}."),
    ("tags.stay", "These files stay as they are", "Diese Dateien bleiben, wie sie sind"),
    ("tags.picked", "{n} of {all} files picked", "{n} von {all} Dateien gewählt"),
    ("tags.none", "empty", "leer"),
    ("tags.change", "{field}: {old}, new: {new}", "{field}: {old}, neu: {new}"),
    ("tags.field_title", "Title", "Titel"),
    ("tags.field_artist", "Artist", "Interpret"),
    ("tags.field_album_artist", "Album artist", "Albuminterpret"),
    ("tags.field_album", "Album", "Album"),
    ("tags.field_track", "Track", "Titelnummer"),
    ("tags.field_disc", "Disc", "CD"),
    ("tags.field_year", "Year", "Jahr"),
    ("tags.field_genre", "Genre", "Genre"),
    (
        "tags.left_out",
        "Not written, because the file stores it in two ways: {fields}.",
        "Nicht geschrieben, weil die Datei es auf zwei Arten speichert: {fields}.",
    ),
    (
        "tags.cut",
        "The file also has an old, short tag. It cannot hold these in full: {fields}. Only very old players read it.",
        "Die Datei hat auch ein altes, kurzes Tag. Dieses fasst nicht alles: {fields}. Nur sehr alte Player lesen \
         es.",
    ),
    (
        "tags.ape",
        "The file also has an APE tag with other values. It stays, and some players show it: {fields}.",
        "Die Datei hat auch ein APE-Tag mit anderen Werten. Es bleibt, und manche Player zeigen es: {fields}.",
    ),
    ("tags.write_one", "Write 1 file", "1 Datei schreiben"),
    ("tags.write_many", "Write {n} files", "{n} Dateien schreiben"),
    ("tags.ask", "Write tags into {n} MP3 files of “{album}”?", "Tags in {n} MP3-Dateien von „{album}“ schreiben?"),
    ("tags.ask_one", "Write tags into 1 MP3 file of “{album}”?", "Tags in 1 MP3-Datei von „{album}“ schreiben?"),
    (
        "tags.ask_text",
        "The new tags are written into the files. The sound stays the same. The old tags are saved, so you can restore \
         them. A file without room for the new tags is replaced by a copy: Finder tags and special access rights of \
         that file get lost.",
        "Die neuen Tags werden in die Dateien geschrieben. Der Ton bleibt gleich. Die alten Tags werden gesichert, du \
         kannst sie wiederherstellen. Eine Datei ohne Platz für die neuen Tags wird durch eine Kopie ersetzt: Ihre \
         Finder-Tags und besonderen Zugriffsrechte gehen verloren.",
    ),
    // Why a file stays
    ("tags.no_mp3", "The app writes tags only into MP3 files.", "Die App schreibt Tags nur in MP3-Dateien."),
    ("tags.why_link", "It is a link to another file.", "Es ist ein Verweis auf eine andere Datei."),
    (
        "tags.why_names",
        "The file has several names (hard links), and only one would get the new tags.",
        "Die Datei hat mehrere Namen (Hardlinks), und nur einer bekäme die neuen Tags.",
    ),
    ("tags.why_read_only", "The file is write-protected.", "Die Datei ist schreibgeschützt."),
    ("tags.why_too_large", "The file is too large.", "Die Datei ist zu groß."),
    (
        "tags.why_no_sound",
        "The app does not recognise it as an intact MP3 file.",
        "Die App erkennt darin keine intakte MP3-Datei.",
    ),
    (
        "tags.why_unusual",
        "Its tags are stored in an unusual way. So that nothing gets lost, the app leaves it alone. Use a tag \
         editor.",
        "Ihre Tags sind ungewöhnlich gespeichert. Damit nichts verloren geht, lässt die App sie in Ruhe. Nimm dafür \
         einen Tag-Editor.",
    ),
    (
        "tags.why_field",
        "This is stored in an unusual way: {field}. So that nothing gets lost, the app leaves the file alone. Use a \
         tag editor.",
        "Das ist ungewöhnlich gespeichert: {field}. Damit nichts verloren geht, lässt die App die Datei in Ruhe. Nimm \
         dafür einen Tag-Editor.",
    ),
    (
        "tags.why_value",
        "The new value cannot be stored: {field}.",
        "Der neue Wert lässt sich nicht speichern: {field}.",
    ),
    (
        "tags.why_unconfirmed",
        "A check of the new tags did not find what was meant to be there.",
        "Eine Prüfung der neuen Tags hat nicht gefunden, was dort stehen sollte.",
    ),
    // Runs
    ("tags.runs", "Written tags", "Geschriebene Tags"),
    ("tags.runs_mp3", "Tags in MP3 files", "Tags in MP3-Dateien"),
    ("tags.run_one", "1 file", "1 Datei"),
    ("tags.run", "{n} files", "{n} Dateien"),
    ("tags.restored", "old tags restored", "alte Tags wiederhergestellt"),
    ("tags.restored_some", "old tags restored in {n}", "alte Tags in {n} wiederhergestellt"),
    (
        "tags.unfinished",
        "{n} unfinished: the drive went away while a file was written, or the app ended. The whole song lies beside \
         its place, and its name starts with “.mm-write-”. Do not delete it: the app puts it back when it finds the \
         drive.",
        "{n} nicht abgeschlossen: Das Laufwerk war beim Schreiben plötzlich weg, oder die App wurde beendet. Das \
         ganze Lied liegt neben seinem Platz, und sein Name beginnt mit „.mm-write-“. Lösche es nicht: Die App setzt \
         es zurück, sobald sie das Laufwerk findet.",
    ),
    ("tags.restore", "Restore old tags", "Alte Tags wiederherstellen"),
    ("tags.restore_ask", "Restore the old tags of “{album}”?", "Die alten Tags von „{album}“ wiederherstellen?"),
    (
        "tags.restore_text",
        "The files become what they were before the tags were written on {time}. A file that has changed since then \
         stays as it is.",
        "Die Dateien werden wieder, was sie vor dem Schreiben der Tags am {time} waren. Eine Datei, die sich seitdem \
         geändert hat, bleibt, wie sie ist.",
    ),
    // Errors
    (
        "tags.not_allowed",
        "The settings do not allow it. Switch on “Allow writing tags into MP3 files” in Settings, System.",
        "Die Einstellungen erlauben es nicht. Schalte „Schreiben von Tags in MP3-Dateien erlauben“ unter \
         Einstellungen, System ein.",
    ),
    (
        "tags.refused",
        "Something about the file is unclear, so its tags stay. A new preview says why.",
        "An der Datei ist etwas unklar, deshalb bleiben ihre Tags. Eine neue Vorschau sagt, warum.",
    ),
    (
        "tags.copy_differs",
        "The drive did not keep the new file as it was written. The old one is untouched.",
        "Das Laufwerk hat die neue Datei nicht so gespeichert, wie sie geschrieben wurde. Die alte ist unberührt.",
    ),
    (
        "tags.half_written",
        "The drive failed while the tags were written. The sound is untouched. The app puts the old tags back when it \
         finds the drive.",
        "Das Laufwerk hat beim Schreiben der Tags versagt. Der Ton ist unberührt. Die App setzt die alten Tags zurück, \
         sobald sie das Laufwerk findet.",
    ),
    (
        "tags.left_beside",
        "The drive failed in the last step. The whole song lies beside its place, and its name starts with \
         “.mm-write-”. Do not delete it: the app puts it back when it finds the drive.",
        "Das Laufwerk hat im letzten Schritt versagt. Das ganze Lied liegt neben seinem Platz, und sein Name beginnt \
         mit „.mm-write-“. Lösche es nicht: Die App setzt es zurück, sobald sie das Laufwerk findet.",
    ),
    (
        "tags.copy_beside",
        "A hidden copy of a song from a write that was cut off. There is a file in its place, so the app leaves the copy \
         where it is. If that file plays, you can delete the copy.",
        "Eine versteckte Kopie eines Lieds von einem abgebrochenen Schreiben. An seinem Platz liegt eine Datei, deshalb \
         lässt die App die Kopie, wo sie ist. Wenn sich diese Datei abspielen lässt, kannst du die Kopie löschen.",
    ),
    // Settings
    (
        "tags.may_write",
        "The app can write what it shows here into MP3 files. For everything else use a tag editor, then scan again.",
        "Die App kann in MP3-Dateien schreiben, was sie hier zeigt. Nimm für alles andere einen Tag-Editor und lies \
         dann neu ein.",
    ),
    ("tags.backups_none", "Nothing is saved.", "Nichts ist gesichert."),
    ("tags.backups_remove", "Remove…", "Entfernen…"),
    ("tags.backups_ask", "Remove all saved old tags?", "Alle gesicherten alten Tags entfernen?"),
    (
        "tags.backups_ask_text",
        "The music files stay as they are, but their old tags can never be restored again.",
        "Die Musikdateien bleiben, wie sie sind, aber ihre alten Tags lassen sich nie mehr wiederherstellen.",
    ),
    ("tags.backups_do", "Remove for good", "Endgültig entfernen"),
    (
        "tags.backups_odd",
        "Some stay because their record cannot be read, in the folder “tag-backups” of the app data: {n}.",
        "Einige bleiben, weil ihr Verzeichnis nicht lesbar ist, im Ordner „tag-backups“ der App-Daten: {n}.",
    ),
    ("tags.backups_kept", "Some are still needed and stay: {n}.", "Einige werden noch gebraucht und bleiben: {n}."),
];
