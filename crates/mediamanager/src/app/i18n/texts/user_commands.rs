use crate::app::i18n::Text;

/// Programs of the user.
pub const TEXTS: &[Text] = &[
    ("settings.commands", "Commands", "Befehle"),
    ("settings.words_command", "program script run", "programm skript ausführen"),
    ("settings.user_command", "Command", "Befehl"),
    (
        "settings.user_command_detail",
        "A program of yours that runs for the titles you choose, from their menu.",
        "Ein eigenes Programm, das für ausgewählte Titel läuft, aus deren Menü.",
    ),
    ("settings.add_command", "New command", "Neuer Befehl"),
    ("settings.command_name", "Command {n}", "Befehl {n}"),
    ("settings.command_label", "Name of the command", "Name des Befehls"),
    ("settings.delete_command", "Delete command", "Befehl löschen"),
    ("settings.delete_command_ask", "Delete “{name}”?", "„{name}“ löschen?"),
    ("settings.delete_command_text", "The program itself stays where it is.", "Das Programm selbst bleibt, wo es ist."),
    ("settings.program", "Program", "Programm"),
    ("settings.program_detail", "Its whole path. No shell is involved.", "Der ganze Pfad. Es läuft ohne Shell."),
    ("settings.arguments", "Arguments", "Argumente"),
    (
        "settings.arguments_detail",
        "One per line; spaces and quotes are part of it. Stand-ins, each on a line of its own: {path} is the video of a \
         movie or the folder of a show, also {folder}, {nfo} and {year}. The same is always in the environment variables \
         MM_PATH, MM_FOLDER, MM_NFO and MM_YEAR, and the title in MM_TITLE only, because it comes from the \
         internet. No passwords here: arguments are part of backups.",
        "Je Zeile eines; Leerzeichen und Anführungszeichen gehören dazu. Platzhalter, je in einer eigenen Zeile: {path} \
         ist das Video eines Films oder der Ordner einer Serie, dazu {folder}, {nfo} und {year}. Dasselbe steht \
         immer in den Umgebungsvariablen MM_PATH, MM_FOLDER, MM_NFO und MM_YEAR, der Titel nur in MM_TITLE, weil er \
         aus dem Internet kommt. Keine Passwörter hier: Argumente sind Teil der Sicherungen.",
    ),
    ("settings.time_limit", "Time limit for each title", "Zeitlimit je Titel"),
    ("settings.limit_minute", "1 minute", "1 Minute"),
    ("settings.limit_ten_minutes", "10 minutes", "10 Minuten"),
    ("settings.limit_hour", "1 hour", "1 Stunde"),
    ("settings.limit_six_hours", "6 hours", "6 Stunden"),
    ("settings.after_match_run", "Run after matching", "Nach dem Zuordnen ausführen"),
    ("settings.after_rename_run", "Run after renaming", "Nach dem Umbenennen ausführen"),
    (
        "settings.follow_detail",
        "By itself for every title where it worked, also without a window.",
        "Von selbst für jeden Titel, bei dem es geklappt hat, auch ohne Fenster.",
    ),
    ("settings.permission", "Permission", "Erlaubnis"),
    (
        "settings.is_allowed",
        "Allowed. A change of program or arguments asks again.",
        "Erlaubt. Ändern sich Programm oder Argumente, wird neu gefragt.",
    ),
    ("settings.not_allowed", "It does not run before you allow it.", "Er läuft erst, wenn du ihn erlaubst."),
    ("settings.allow", "Check and allow…", "Prüfen und erlauben …"),
    ("command.unfinished", "Finish it in the settings", "In den Einstellungen fertigstellen"),
    ("command.no_program", "Choose a program with its whole path.", "Wähle ein Programm mit ganzem Pfad."),
    ("command.unknown_stand_in", "There is no stand-in {{name}}.", "Den Platzhalter {{name}} gibt es nicht."),
    (
        "command.not_alone",
        "{{name}} has to be on a line of its own. The environment variables, such as MM_TITLE, can be used anywhere.",
        "{{name}} muss in einer eigenen Zeile stehen. Die Umgebungsvariablen, z. B. MM_TITLE, gehen überall.",
    ),
    (
        "command.titles_as_code",
        "A title could run as code here, and titles come from the internet. Use the environment variable, such as \
         \"$MM_TITLE\". The other stand-ins work when the program is a script file.",
        "Hier könnte ein Titel als Code laufen, und Titel kommen aus dem Internet. Nimm die Umgebungsvariable, z. B. \
         \"$MM_TITLE\". Die anderen Platzhalter gehen, wenn das Programm eine Skriptdatei ist.",
    ),
    ("command.allow_title", "Allow “{name}”?", "„{name}“ erlauben?"),
    (
        "command.allow_text",
        "This program runs with your rights and can change or delete files. It gets each of these lines as one argument:",
        "Dieses Programm läuft mit deinen Rechten und kann Dateien ändern oder löschen. Es bekommt jede dieser Zeilen als \
         ein Argument:",
    ),
    (
        "command.allow_after_match",
        "It also runs by itself after every match.",
        "Er läuft auch von selbst nach jedem Zuordnen.",
    ),
    (
        "command.allow_after_rename",
        "It also runs by itself after every rename.",
        "Er läuft auch von selbst nach jedem Umbenennen.",
    ),
    ("command.no_arguments", "No arguments", "Keine Argumente"),
    ("command.allow", "Allow", "Erlauben"),
    ("command.no_output", "The command has written nothing.", "Der Befehl hat nichts geschrieben."),
    ("job.command", "Running commands for {name}", "Befehle für {name} ausführen"),
    ("job.output", "Show output", "Ausgabe anzeigen"),
    ("job.output_title", "Output", "Ausgabe"),
    ("error.command_failed", "The command reported an error.", "Der Befehl hat einen Fehler gemeldet."),
    ("error.timed_out", "It took too long and was stopped.", "Es hat zu lange gedauert und wurde beendet."),
    (
        "error.looks_like_option",
        "Left out: the name begins with “-”, and the command could take it for an option. Put the argument -- before it \
         if the program knows that.",
        "Ausgelassen: Der Name beginnt mit „-“, und der Befehl könnte ihn für eine Option halten. Setze das Argument -- \
         davor, wenn das Programm es kennt.",
    ),
];
