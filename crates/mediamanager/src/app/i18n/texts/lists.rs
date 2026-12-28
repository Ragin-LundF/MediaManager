//! Saved views and exported lists.

use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("views.title", "Saved views", "Gespeicherte Ansichten"),
    ("views.save", "Save this view…", "Diese Ansicht speichern…"),
    ("views.save_title", "Save this view", "Diese Ansicht speichern"),
    ("views.rename", "Rename “{name}”…", "„{name}“ umbenennen…"),
    ("views.rename_title", "Rename the view", "Ansicht umbenennen"),
    ("views.remove", "Delete “{name}”", "„{name}“ löschen"),
    ("views.removed", "“{name}” is deleted", "„{name}“ ist gelöscht"),
    ("views.saved", "“{name}” is saved. ⌘K finds it too.", "„{name}“ ist gespeichert. ⌘K findet sie auch."),
    ("views.name", "Name", "Name"),
    ("views.holds", "It keeps the filter, the search and the order:", "Sie merkt sich Filter, Suche und Sortierung:"),
    ("views.all", "all titles", "alle Titel"),
    ("views.replace", "Replace", "Ersetzen"),
    (
        "views.taken",
        "There is a view with this name. It will be replaced.",
        "Es gibt schon eine Ansicht mit diesem Namen. Sie wird ersetzt.",
    ),
    ("export.open", "Export list…", "Liste exportieren…"),
    ("export.title", "Export list", "Liste exportieren"),
    ("export.which", "Titles", "Titel"),
    ("export.selected", "Selected ({n})", "Ausgewählte ({n})"),
    ("export.shown", "Shown ({n})", "Gezeigte ({n})"),
    ("export.all", "Whole library ({n})", "Ganze Bibliothek ({n})"),
    ("export.format", "Format", "Format"),
    ("export.html", "Web page", "Webseite"),
    ("export.html_text", "A page to look at, print or send.", "Eine Seite zum Ansehen, Drucken oder Verschicken."),
    (
        "export.csv_text",
        "A table for Numbers or Excel. It also holds where the files are.",
        "Eine Tabelle für Numbers oder Excel. Sie enthält auch, wo die Dateien liegen.",
    ),
    (
        "export.json_text",
        "All facts, for other programs. It also holds where the files are.",
        "Alle Angaben, für andere Programme. Enthält auch, wo die Dateien liegen.",
    ),
    ("export.choose", "Choose a place…", "Ort wählen…"),
    ("export.done", "{n} titles exported", "{n} Titel exportiert"),
    ("export.done_one", "1 title exported", "1 Titel exportiert"),
    ("export.count_one", "1 title", "1 Titel"),
    ("export.count", "{n} titles", "{n} Titel"),
];
