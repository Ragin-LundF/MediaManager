use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("activity.title", "Activity", "Aktivität"),
    ("activity.stop", "Stop", "Anhalten"),
    ("activity.none", "Nothing is running.", "Gerade läuft nichts."),
    ("job.scan", "Scanning {name}", "{name} einlesen"),
    ("job.probe", "Reading video details of {name}", "Videodaten von {name} lesen"),
    ("job.scrape", "Matching {name}", "{name} zuordnen"),
    ("job.artwork", "Getting artwork for {name}", "Bilder für {name} laden"),
    ("job.change", "Changing titles in {name}", "Titel in {name} ändern"),
    ("job.nfo", "Writing NFO files for {name}", "NFO-Dateien für {name} schreiben"),
    ("job.trash", "Moving titles of {name} to the trash", "Titel aus {name} in den Papierkorb legen"),
    ("job.rename", "Renaming files of {name}", "Dateien von {name} umbenennen"),
    ("job.undo_rename", "Undoing names of {name}", "Namen von {name} zurücksetzen"),
    ("job.queued", "Waiting", "Wartet"),
    ("job.done", "Done", "Fertig"),
    ("job.cancelled", "Stopped", "Angehalten"),
    ("job.failed", "Did not work", "Hat nicht geklappt"),
    ("job.failed_because", "{job}: {cause}", "{job}: {cause}"),
    ("job.ended_with_problems", "{job}: {n} problems, see Activity", "{job}: {n} Probleme, siehe Aktivität"),
    ("job.errors", "{n} problems", "{n} Probleme"),
];
