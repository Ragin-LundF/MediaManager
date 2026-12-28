use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("firstrun.look", "Language and look", "Sprache und Aussehen"),
    ("firstrun.key", "Film database", "Filmdatenbank"),
    ("firstrun.step", "Step {n} of {of}", "Schritt {n} von {of}"),
    ("firstrun.next", "Next: {step}", "Weiter: {step}"),
    ("firstrun.fill", "Fill the shelf", "Regal füllen"),
    ("firstrun.skip_and_fill", "Skip and fill the shelf", "Überspringen und Regal füllen"),
    ("firstrun.title", "Your films deserve a tidy shelf", "Ordnung im Filmregal"),
    (
        "firstrun.text",
        "Four short steps, then the shelf fills itself. Everything can be changed later.",
        "Vier kurze Schritte, dann füllt sich das Regal von selbst. Alles lässt sich später ändern.",
    ),
    ("firstrun.servers_title", "Which media servers do you use?", "Welche Medienserver nutzt du?"),
    (
        "firstrun.servers_text",
        "The right files for each server are written next to your videos. Your videos are not changed.",
        "Neben deine Videos kommen die passenden Dateien für jeden Server. Deine Videos bleiben unverändert.",
    ),
    ("firstrun.libraries_title", "Where are your films and series?", "Wo liegen deine Filme und Serien?"),
    (
        "firstrun.libraries_text",
        "Add as many libraries as you like. Each one has its own folders, colour and rules.",
        "Lege beliebig viele Bibliotheken an. Jede hat eigene Ordner, eine eigene Farbe und eigene Regeln.",
    ),
    ("firstrun.no_library", "Add a library first.", "Füge zuerst eine Bibliothek hinzu."),
    (
        "firstrun.finish_library",
        "Add the new library first, or cancel it.",
        "Füge zuerst die neue Bibliothek hinzu oder brich ab.",
    ),
    ("firstrun.key_title", "Where do plots and posters come from?", "Woher kommen Texte und Poster?"),
    (
        "firstrun.key_text",
        "From TMDB, with a free key of your own. You can also add it later in the settings.",
        "Von TMDB, mit einem eigenen kostenlosen Schlüssel. Du kannst ihn auch später in den Einstellungen eintragen.",
    ),
];
