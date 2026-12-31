use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("settings.backups", "Backups", "Sicherungen"),
    ("settings.words_backup", "save export import copy", "speichern exportieren importieren kopie"),
    ("settings.backup", "Backup", "Sicherung"),
    (
        "settings.backup_text",
        "One file with library, settings, looks and saved views. API keys and passwords are not in it, they stay on \
         this computer. Your media files are not in it either. The arguments of your own commands are in it, so do not put \
         passwords there.",
        "Eine Datei mit Bibliothek, Einstellungen, Ansichten und gespeicherten Filtern. API-Schlüssel und Passwörter sind \
         nicht dabei, sie bleiben auf diesem Computer. Auch deine Mediendateien sind nicht dabei. Die Argumente \
         deiner eigenen Befehle sind dabei, also schreibe dort keine Passwörter hinein.",
    ),
    ("settings.weekly_backup", "Automatic backup", "Automatische Sicherung"),
    (
        "settings.weekly_backup_text",
        "When the app starts, once a week if something has changed. The last three are kept in the folder of the app data.",
        "Beim Start der App, einmal in der Woche, wenn sich etwas geändert hat. Die letzten drei bleiben im Datenordner der \
         App.",
    ),
    ("backup.weekly_last", "Last one: {time}", "Letzte: {time}"),
    ("backup.weekly_none", "There is none yet.", "Es gibt noch keine."),
    ("backup.weekly_restore", "Automatic: {time}…", "Automatische: {time} …"),
    ("settings.backup_do", "Back up…", "Sichern …"),
    ("settings.restore", "Restore", "Wiederherstellen"),
    (
        "settings.restore_text",
        "Replaces everything in the app with a backup and starts the app anew. The present state is kept as a backup.",
        "Ersetzt alles in der App durch eine Sicherung und startet die App neu. Der jetzige Stand bleibt als Sicherung.",
    ),
    ("settings.restore_do", "Restore…", "Wiederherstellen …"),
    ("backup.done", "The backup is written.", "Die Sicherung ist geschrieben."),
    ("backup.restore_title", "Replace everything with this backup?", "Alles durch diese Sicherung ersetzen?"),
    (
        "backup.facts",
        "It holds: libraries {libraries}, movies {movies}, shows {shows}.",
        "Darin sind: Bibliotheken {libraries}, Filme {movies}, Serien {shows}.",
    ),
    (
        "backup.consequences",
        "The app starts anew. The present state is kept in the folder “backups” of the app data. Media files are not \
         touched. API keys and passwords are not in a backup; those on this computer stay.",
        "Die App startet neu. Der jetzige Stand bleibt im Ordner „backups“ der App-Daten. Mediendateien werden nicht \
         angefasst. API-Schlüssel und Passwörter sind in keiner Sicherung; die auf diesem Computer bleiben.",
    ),
    (
        "backup.commands",
        "Its {n} own commands do not run before you allow them again.",
        "Ihre eigenen Befehle ({n}) laufen erst, wenn du sie wieder erlaubst.",
    ),
    ("backup.restore_now", "Replace and restart", "Ersetzen und neu starten"),
    ("backup.restored", "The backup is restored.", "Die Sicherung ist wiederhergestellt."),
    (
        "backup.not_restored",
        "The backup could not be restored. Everything is as it was. It is in the folder “restore.failed” of the app data.",
        "Die Sicherung ließ sich nicht wiederherstellen. Alles ist, wie es war. Sie liegt im Ordner „restore.failed“ der \
         App-Daten.",
    ),
    (
        "error.unusable_backup",
        "This is not a backup of MediaManager, or it is damaged.",
        "Das ist keine Sicherung von MediaManager, oder sie ist beschädigt.",
    ),
    (
        "error.in_use",
        "MediaManager is already open, or it is working without a window. Wait until it is done or quit it.",
        "MediaManager ist schon offen oder arbeitet gerade ohne Fenster. Warte, bis es fertig ist, oder beende es.",
    ),
];
