//! Albums, artists and their pages.

use crate::app::i18n::Text;

pub const TEXTS: &[Text] = &[
    // True whether tags may be written or not.
    (
        "music.read_only",
        "The app changes audio files only if you allow it to write MP3 tags, and then only when you ask for it.",
        "Die App ändert Audiodateien nur, wenn du ihr das Schreiben von MP3-Tags erlaubst, und dann nur auf deinen Wunsch.",
    ),
    (
        "music.kind_hint",
        "Music is never mixed with movies or series.",
        "Musik wird nie mit Filmen oder Serien gemischt.",
    ),
    ("music.albums", "Albums", "Alben"),
    ("music.artists", "Artists", "Interpreten"),
    ("music.album", "Album", "Album"),
    ("music.artist", "Artist", "Interpret"),
    ("music.covers", "Covers", "Cover"),
    ("music.cover", "Cover", "Cover"),
    ("music.picture", "Picture", "Bild"),
    ("music.one_album", "{n} album", "{n} Album"),
    ("music.count_albums", "{n} albums", "{n} Alben"),
    ("music.library_label", "{name}, {n} albums", "{name}, {n} Alben"),
    // Facts and columns
    ("music.label", "Label", "Label"),
    ("music.format", "Format", "Format"),
    ("music.mixed_formats", "Mixed", "Gemischt"),
    ("music.length", "Length", "Länge"),
    ("music.discs", "Discs", "CDs"),
    ("music.tracks", "Tracks", "Titel"),
    ("music.folder", "Folder", "Ordner"),
    ("music.artist_folder", "Artist folder", "Interpretenordner"),
    ("music.has_folder", "Yes", "Ja"),
    ("music.no_folder", "No folder", "Kein Ordner"),
    // Filter
    ("music.sound", "Sound", "Klang"),
    ("music.lossless", "Lossless", "Verlustfrei"),
    ("music.lossy", "Lossy", "Verlustbehaftet"),
    ("music.tag_problem", "Tag problem", "Problem in den Tags"),
    ("music.no_disc", "Disc number missing", "CD-Nummer fehlt"),
    ("music.same_number", "Track number twice", "Titelnummer doppelt"),
    ("music.no_number", "Track number missing", "Titelnummer fehlt"),
    ("music.no_album", "Album name missing", "Albumname fehlt"),
    ("music.no_album_artist", "Album artist missing", "Albuminterpret fehlt"),
    ("music.several_albums", "Several albums in one folder", "Mehrere Alben in einem Ordner"),
    ("music.unreadable", "Could not be read", "Nicht lesbar"),
    ("music.find_artist", "Find artist", "Interpret suchen"),
    ("music.no_such_artist", "No artist has this name.", "Kein Interpret heißt so."),
    // States
    ("music.empty", "No albums yet", "Noch keine Alben"),
    ("music.empty_text", "Nothing with audio files in {path}.", "In {path} liegen keine Audiodateien."),
    ("music.closed_match", "Everything in {name} is matched.", "In {name} ist alles zugeordnet."),
    ("music.closed_cover", "Every album in {name} has a cover.", "Jedes Album in {name} hat ein Cover."),
    (
        "music.closed_picture",
        "Every artist with a folder in {name} has a picture.",
        "Jeder Interpret mit Ordner in {name} hat ein Bild.",
    ),
    ("music.closed_nfo", "No NFO file is missing in {name}.", "In {name} fehlt keine NFO-Datei."),
    ("music.closed_tags", "The tags in {name} are complete.", "Die Tags in {name} sind vollständig."),
    ("music.fix_match", "<b>{n} albums</b> are not matched yet.", "<b>{n} Alben</b> sind noch nicht zugeordnet."),
    ("music.fix_match_do", "Match {n} albums", "{n} Alben zuordnen"),
    (
        "music.fix_match_artists",
        "<b>{n} artists</b> are not matched yet.",
        "<b>{n} Interpreten</b> sind noch nicht zugeordnet.",
    ),
    ("music.fix_match_artists_do", "Match {n} artists", "{n} Interpreten zuordnen"),
    ("music.fix_match_album", "Nobody knows yet which album this is.", "Noch ist unbekannt, welches Album das ist."),
    (
        "music.fix_match_artist",
        "Nobody knows yet which artist this is.",
        "Noch ist unbekannt, welcher Interpret das ist.",
    ),
    ("music.match_album", "Match this album", "Album zuordnen"),
    ("music.match_artist", "Match this artist", "Interpret zuordnen"),
    ("music.fix_cover", "<b>{n} albums</b> have no cover.", "<b>{n} Alben</b> haben kein Cover."),
    ("music.fix_cover_do", "Get {n} covers", "{n} Cover holen"),
    (
        "music.fix_picture",
        "<b>{n} artists</b> with a folder have no picture.",
        "<b>{n} Interpreten</b> mit Ordner haben kein Bild.",
    ),
    ("music.fix_picture_do", "Get {n} pictures", "{n} Bilder holen"),
    ("music.fix_cover_album", "This album has no cover.", "Dieses Album hat kein Cover."),
    ("music.choose_cover", "Choose a cover", "Cover wählen"),
    ("music.fix_picture_artist", "This artist has no picture.", "Dieser Interpret hat kein Bild."),
    ("music.choose_picture", "Choose a picture", "Bild wählen"),
    ("music.fix_nfo", "<b>{n} albums</b> have no NFO file.", "<b>{n} Alben</b> haben keine NFO-Datei."),
    (
        "music.fix_nfo_artists",
        "<b>{n} artists</b> with a folder have no NFO file.",
        "<b>{n} Interpreten</b> mit Ordner haben keine NFO-Datei.",
    ),
    (
        "music.fix_names",
        "<b>{n} albums</b> do not follow your naming rule.",
        "<b>{n} Alben</b> folgen nicht deiner Namensregel.",
    ),
    (
        "music.fix_names_artists",
        "The folders of <b>{n} artists</b> do not follow your naming rule.",
        "Die Ordner von <b>{n} Interpreten</b> folgen nicht deiner Namensregel.",
    ),
    (
        "music.fix_name_artist",
        "The folder of this artist does not follow your naming rule.",
        "Der Ordner dieses Interpreten folgt nicht deiner Namensregel.",
    ),
    (
        "music.fix_name",
        "The names of this album do not follow your naming rule.",
        "Die Namen dieses Albums folgen nicht deiner Namensregel.",
    ),
    ("music.fix_tags", "<b>{n} albums</b> have incomplete tags.", "<b>{n} Alben</b> haben unvollständige Tags."),
    ("music.loose", "No album", "Ohne Album"),
    ("music.loose_reason", "No album in the tags", "Kein Album in den Tags"),
    (
        "music.loose_help",
        "These tracks do not lie in the folder of an album, and their tags name none. Move each into a folder named after \
         its album, or set the album in a tag editor. Then scan again.",
        "Diese Titel liegen nicht im Ordner eines Albums, und ihre Tags nennen keines. Verschiebe jeden in einen Ordner \
         mit dem Namen des Albums oder trage das Album mit einem Tag-Editor ein. Lies dann neu ein.",
    ),
    // Pages
    ("music.not_there", "Not in the library", "Nicht in der Bibliothek"),
    ("music.less", "Less", "Weniger"),
    ("music.previous", "Previous album (←)", "Voriges Album (←)"),
    ("music.next", "Next album (→)", "Nächstes Album (→)"),
    ("music.discs_tracks", "Discs / tracks", "CDs / Titel"),
    ("music.match", "Match", "Zuordnung"),
    ("music.formed", "Formed", "Gegründet"),
    ("music.disbanded", "Disbanded", "Aufgelöst"),
    ("music.review", "Review", "Rezension"),
    ("music.biography", "Biography", "Biografie"),
    ("music.sort_name", "Sort name", "Sortiername"),
    (
        "music.name_hint",
        "Only the spelling can change, as the tags name the artist",
        "Nur die Schreibweise ist änderbar, denn die Tags nennen den Interpreten",
    ),
    ("music.style", "Style", "Stil"),
    ("music.disc", "Disc {n}", "CD {n}"),
    ("music.disc_unknown", "Disc unknown", "CD unbekannt"),
    ("music.track", "track {n}", "Titel {n}"),
    ("music.one_track", "{n} track", "{n} Titel"),
    ("music.count_tracks", "{n} tracks", "{n} Titel"),
    (
        "music.album_unknown",
        "Not matched yet, so there is no description. The tracks come from your files.",
        "Noch nicht zugeordnet, deshalb gibt es keine Beschreibung. Die Titel stammen aus deinen Dateien.",
    ),
    (
        "music.artist_unknown",
        "Not matched yet, so there is no biography.",
        "Noch nicht zugeordnet, deshalb gibt es keine Biografie.",
    ),
    ("music.show_folders", "Show folders", "Ordner zeigen"),
    (
        "music.no_artist_folder",
        "No artist folder. Picture and biography stay in this app: artist.nfo and images are not written, so Jellyfin does \
         not get them. To change that, put these albums into one folder named “{artist}”.",
        "Kein Interpretenordner. Bild und Biografie bleiben in dieser App: artist.nfo und Bilder werden nicht \
         geschrieben, Jellyfin bekommt sie also nicht. Lege diese Alben dafür in einen Ordner namens „{artist}“.",
    ),
    (
        "music.shared_artist_folder",
        "The folder of this artist also holds albums by others. Picture and biography stay in this app: artist.nfo and \
         images are not written there.",
        "Im Ordner dieses Interpreten liegen auch Alben von anderen. Bild und Biografie bleiben in dieser App: artist.nfo \
         und Bilder werden dort nicht geschrieben.",
    ),
    ("music.copy_files", "Copy file list", "Dateiliste kopieren"),
    ("music.copy_path", "Copy path", "Pfad kopieren"),
    ("music.scan_again", "Scan again", "Neu einlesen"),
    (
        "music.use_tag_editor",
        "Correct the tags in a tag editor, then scan again.",
        "Korrigiere die Tags mit einem Tag-Editor und lies dann neu ein.",
    ),
    (
        "music.note_disc",
        "{n} track numbers appear up to {k} times, so the app cannot tell which disc a track is on.",
        "{n} Titelnummern kommen bis zu {k}-mal vor. Deshalb ist nicht erkennbar, auf welcher CD ein Titel liegt.",
    ),
    (
        "music.note_disc_one",
        "A track number appears {k} times, so the app cannot tell which disc a track is on.",
        "Eine Titelnummer kommt {k}-mal vor. Deshalb ist nicht erkennbar, auf welcher CD ein Titel liegt.",
    ),
    (
        "music.note_disc_some",
        "Neither the tags nor the names tell the disc of some tracks: {n}. They stand at the end.",
        "Bei einigen Titeln nennen weder Tags noch Namen die CD: {n}. Sie stehen am Ende.",
    ),
    (
        "music.note_twin",
        "Track {n} of disc {disc} is there {k} times. Maybe one of the files is a copy.",
        "Titel {n} von CD {disc} ist {k}-mal da. Vielleicht ist eine der Dateien eine Kopie.",
    ),
    (
        "music.note_twins",
        "{n} track numbers are there more than once on the same disc. Maybe some of the files are copies.",
        "{n} Titelnummern sind auf derselben CD mehrfach da. Vielleicht sind einige der Dateien Kopien.",
    ),
    (
        "music.note_disc_folder",
        "The discs come from the names of the folders or albums. Media servers such as Jellyfin read them from the tags \
         only and mix the discs.",
        "Die CDs stammen aus den Namen der Ordner oder Alben. Medienserver wie Jellyfin lesen sie nur aus den Tags und \
         mischen die CDs.",
    ),
    (
        "music.note_number",
        "Track numbers are missing, so the order comes from the file names.",
        "Titelnummern fehlen, die Reihenfolge stammt aus den Dateinamen.",
    ),
    (
        "music.note_album",
        "The album name is missing in the tags, so it comes from album.nfo or the folder name.",
        "Der Albumname fehlt in den Tags und stammt aus album.nfo oder dem Ordnernamen.",
    ),
    (
        "music.note_album_artist",
        "The album artist is missing, so this album is listed under Various Artists.",
        "Der Albuminterpret fehlt, deshalb steht das Album unter Various Artists.",
    ),
    (
        "music.note_several",
        "This folder holds tracks of several albums.",
        "In diesem Ordner liegen Titel aus mehreren Alben.",
    ),
    (
        "music.unreadable_text",
        "The file is damaged, or its type cannot be read.",
        "Die Datei ist beschädigt, oder ihr Typ kann nicht gelesen werden.",
    ),
];
