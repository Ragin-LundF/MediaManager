use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    ("sets.new", "New set", "Neue Filmreihe"),
    ("sets.edit", "Edit set", "Filmreihe bearbeiten"),
    ("sets.count", "<b>{n} sets</b>", "<b>{n} Filmreihen</b>"),
    ("sets.movies", "{n} movies", "{n} Filme"),
    ("sets.one_movie", "1 movie", "1 Film"),
    ("sets.none", "No sets yet", "Noch keine Filmreihen"),
    (
        "sets.none_text",
        "Movies that belong together stand together here. Matching finds most sets on its own.",
        "Hier stehen Filme beisammen, die zusammengehören. Beim Zuordnen entstehen die meisten Reihen von selbst.",
    ),
    ("sets.not_loaded", "The sets could not be loaded", "Die Filmreihen konnten nicht geladen werden"),
    ("sets.not_there", "This set cannot be shown", "Diese Filmreihe lässt sich nicht zeigen"),
    ("sets.no_name", "A name is needed", "Ein Name ist nötig"),
    ("sets.delete", "Delete set", "Filmreihe löschen"),
    ("sets.delete_ask", "Delete the set “{name}”?", "Filmreihe „{name}“ löschen?"),
    (
        "sets.delete_text",
        "Its movies stay in the library, without a set.",
        "Ihre Filme bleiben in der Bibliothek, ohne Filmreihe.",
    ),
    ("sets.earlier", "Move forward", "Nach vorn"),
    ("sets.later", "Move back", "Nach hinten"),
    ("sets.take_out", "Remove from the set", "Aus der Filmreihe nehmen"),
    ("sets.taken_out", "“{name}” is no longer in the set", "„{name}“ ist nicht mehr in der Filmreihe"),
    ("sets.add", "Add movies", "Filme hinzufügen"),
    ("sets.add_one", "Add {name}", "{name} hinzufügen"),
    ("sets.search", "Search your movies", "In deinen Filmen suchen"),
    ("sets.leaves", "Now in {name}", "Jetzt in {name}"),
];
