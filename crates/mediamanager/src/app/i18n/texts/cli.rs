use crate::app::i18n::Text;

/// Calls without a window.
pub const TEXTS: &[Text] = &[
    (
        "cli.help",
        "MediaManager opens the window. With a command it works without one:

  MediaManager scan   (--all | --library <name>...)
  MediaManager match  (--all | --library <name>...) [--write]
  MediaManager rename (--all | --library <name>...) [--write] [--trash]
  MediaManager --offline <folder>

  scan      finds new, changed and missing files; media folders stay as they are
  match     gets the metadata of titles that have none yet
  rename    gives files and folders the names of the rename templates

  --all              all libraries
  --library <name>   one library; can be there more than once
  --write            really change files. Without it nothing changes:
                     the changes are listed, one per line, with tabs between the parts.
                     match writes NFO files and images. An NFO file that is there is overwritten with
                     the new metadata; only what the app does not know in it is kept. Images are added
                     where one is missing. If a title turns out to be another one than before, its
                     images are replaced, and the old ones go to the Trash.
                     Trailers and own commands follow if you have switched that on in the settings
  --trash            with rename: also move unwanted files to the Trash, as the rename templates
                     say. Without it they stay, and their number is shown
  --offline <folder> opens a window with the offline library in this folder, only to look at
  -h, --help         this text
  -V, --version      the version

The list goes to the standard output, everything else to the error output.

Exit codes:
  0  done
  1  did not work
  2  wrong call, or no such library
  3  done, but some titles had problems
  4  the app is open or another call is running; nothing was done
  130  stopped, e.g. with Ctrl-C; what was done stays",
        "MediaManager öffnet das Fenster. Mit einem Befehl arbeitet es ohne:

  MediaManager scan   (--all | --library <Name>...)
  MediaManager match  (--all | --library <Name>...) [--write]
  MediaManager rename (--all | --library <Name>...) [--write] [--trash]
  MediaManager --offline <Ordner>

  scan      findet neue, geänderte und fehlende Dateien; Medienordner bleiben, wie sie sind
  match     holt die Metadaten von Titeln, die noch keine haben
  rename    gibt Dateien und Ordnern die Namen der Umbenennungsvorlagen

  --all              alle Bibliotheken
  --library <Name>   eine Bibliothek; auch mehrmals
  --write            Dateien wirklich ändern. Ohne das ändert sich nichts:
                     Die Änderungen werden aufgelistet, je Zeile eine, mit Tabs zwischen den Teilen.
                     match schreibt NFO-Dateien und Bilder. Eine vorhandene NFO-Datei wird mit den
                     neuen Metadaten überschrieben; nur was die App darin nicht kennt, bleibt. Bilder
                     kommen dazu, wo eines fehlt. Ist ein Titel ein anderer als bisher, werden seine
                     Bilder ersetzt, und die alten kommen in den Papierkorb.
                     Trailer und eigene Befehle folgen, wenn du das in den Einstellungen eingeschaltet
                     hast
  --trash            bei rename: auch unerwünschte Dateien in den Papierkorb legen, wie es die
                     Umbenennungsvorlagen sagen. Ohne das bleiben sie, und ihre Zahl wird genannt
  --offline <Ordner> öffnet ein Fenster mit der Offline-Bibliothek in diesem Ordner, nur zum Ansehen
  -h, --help         dieser Text
  -V, --version      die Version

Die Liste geht an die Standardausgabe, alles andere an die Fehlerausgabe.

Exit-Codes:
  0  erledigt
  1  hat nicht geklappt
  2  falscher Aufruf, oder die Bibliothek gibt es nicht
  3  erledigt, aber einige Titel hatten Probleme
  4  die App ist offen oder ein anderer Aufruf läuft; nichts wurde getan
  130  angehalten, z. B. mit Strg-C; was getan ist, bleibt",
    ),
    ("cli.see_help", "See MediaManager --help.", "Siehe MediaManager --help."),
    ("cli.unknown", "Unknown argument: {argument}", "Unbekanntes Argument: {argument}"),
    ("cli.no_command", "Say what to do: scan, match or rename.", "Sage, was zu tun ist: scan, match oder rename."),
    (
        "cli.no_library",
        "Say for which libraries: either --all or --library <name>.",
        "Sage, für welche Bibliotheken: entweder --all oder --library <Name>.",
    ),
    ("cli.folder_missing", "After --offline comes a folder.", "Nach --offline kommt ein Ordner."),
    ("cli.name_missing", "After --library comes a name.", "Nach --library kommt ein Name."),
    (
        "cli.scan_writes_nothing",
        "A scan changes no files, so it does not take --write.",
        "Das Einlesen ändert keine Dateien, deshalb gibt es dabei kein --write.",
    ),
    ("cli.only_rename_trashes", "Only a rename takes --trash.", "Nur beim Umbenennen gibt es --trash."),
    (
        "cli.unwanted_stay",
        "{name}: {n} unwanted files stay. Add --trash to move them to the Trash.",
        "{name}: {n} unerwünschte Dateien bleiben. Mit --trash kommen sie in den Papierkorb.",
    ),
    ("cli.stopped", "Stopped. What was done stays.", "Angehalten. Was getan ist, bleibt."),
    (
        "cli.unconfirmed",
        "The data folder {path} next to the app has not been used on this computer yet. Open the app once and agree to it \
         there, or choose another folder with the variable MEDIAMANAGER_DATA.",
        "Der Datenordner {path} neben der App wurde auf diesem Computer noch nie verwendet. Öffne die App einmal und \
         stimme dort zu, oder wähle mit der Variable MEDIAMANAGER_DATA einen anderen Ordner.",
    ),
    (
        "cli.no_libraries",
        "There is no library yet. Add one in the app.",
        "Es gibt noch keine Bibliothek. Lege eine in der App an.",
    ),
    ("cli.unknown_library", "There is no library “{name}”.", "Es gibt keine Bibliothek „{name}“."),
    (
        "cli.unclear_library",
        "There is more than one library “{name}”. Give them different names in the app.",
        "Es gibt mehr als eine Bibliothek „{name}“. Gib ihnen in der App verschiedene Namen.",
    ),
    (
        "cli.only_preview",
        "Only a preview, nothing was changed. Add --write to change files.",
        "Nur eine Vorschau, nichts wurde geändert. Mit --write werden Dateien geändert.",
    ),
    (
        "cli.interrupted",
        "A rename was interrupted. Open the app and decide what to do with it first.",
        "Ein Umbenennen wurde unterbrochen. Öffne die App und entscheide zuerst, was damit geschehen soll.",
    ),
    ("cli.done", "{name}: done ({n} titles)", "{name}: fertig ({n} Titel)"),
    ("cli.done_with_problems", "{name}: done with problems ({n} titles)", "{name}: fertig, mit Problemen ({n} Titel)"),
    ("cli.failed", "{name}: did not work", "{name}: hat nicht geklappt"),
];
