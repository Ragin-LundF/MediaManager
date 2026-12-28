-- Metadata, locks and numbers are JSON documents. Columns that lists need are generated from them, so they can never
-- disagree. Big columns come last: SQLite then reads the small ones without touching the overflow pages.
-- AUTOINCREMENT keeps ids unique over time; caches and the rename journal hold on to them.

CREATE TABLE settings (
    id    INTEGER PRIMARY KEY CHECK (id = 1),
    value TEXT NOT NULL
) STRICT;

CREATE TABLE libraries (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    name              TEXT NOT NULL,
    kind              TEXT NOT NULL,
    color             TEXT NOT NULL,
    icon              TEXT NOT NULL,
    metadata_language TEXT NOT NULL,
    set_info_folder   TEXT,
    profile           TEXT
) STRICT;

CREATE TABLE library_roots (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id INTEGER NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    path       TEXT NOT NULL UNIQUE,
    offline    INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX library_roots_library ON library_roots (library_id);

CREATE TABLE movie_sets (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL,
    sort_name TEXT,
    plot      TEXT,
    ids       TEXT NOT NULL,
    locked    TEXT NOT NULL
) STRICT;

CREATE TABLE movies (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id        INTEGER NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    root_id           INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    set_id            INTEGER REFERENCES movie_sets (id) ON DELETE SET NULL,
    set_position      INTEGER,
    needs_review      INTEGER NOT NULL DEFAULT 0,
    folder            TEXT NOT NULL,
    layout            TEXT NOT NULL,
    edition           TEXT,
    source            TEXT,
    added             INTEGER NOT NULL,
    original_filename TEXT,
    watched           INTEGER NOT NULL,
    play_count        INTEGER NOT NULL,
    last_played       INTEGER,
    user_rating       REAL,
    title             TEXT NOT NULL GENERATED ALWAYS AS (metadata ->> '$.title') STORED,
    original_title    TEXT GENERATED ALWAYS AS (metadata ->> '$.original_title') STORED,
    sort_title        TEXT GENERATED ALWAYS AS (metadata ->> '$.sort_title') STORED,
    year              INTEGER GENERATED ALWAYS AS (metadata ->> '$.year') STORED,
    genres            TEXT NOT NULL GENERATED ALWAYS AS (metadata -> '$.genres') STORED,
    tags              TEXT NOT NULL GENERATED ALWAYS AS (metadata -> '$.tags') STORED,
    certification     TEXT GENERATED ALWAYS AS (metadata ->> '$.certification.value') STORED,
    rating            REAL GENERATED ALWAYS AS
        ((metadata ->> '$.ratings[0].value') * 10.0 / (metadata ->> '$.ratings[0].max')) STORED,
    runtime_minutes   INTEGER GENERATED ALWAYS AS (metadata ->> '$.runtime_minutes') STORED,
    identified        INTEGER NOT NULL GENERATED ALWAYS AS (json_array_length(metadata, '$.ids') > 0) STORED,
    search_text       TEXT NOT NULL,
    note              TEXT,
    locked            TEXT NOT NULL,
    metadata          TEXT NOT NULL
) STRICT;
CREATE INDEX movies_library ON movies (library_id);
CREATE INDEX movies_root ON movies (root_id);
CREATE INDEX movies_set ON movies (set_id);

CREATE TABLE shows (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id     INTEGER NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    root_id        INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    needs_review   INTEGER NOT NULL DEFAULT 0,
    folder         TEXT NOT NULL,
    episode_order  TEXT NOT NULL,
    added          INTEGER NOT NULL,
    user_rating    REAL,
    title          TEXT NOT NULL GENERATED ALWAYS AS (metadata ->> '$.title') STORED,
    original_title TEXT GENERATED ALWAYS AS (metadata ->> '$.original_title') STORED,
    sort_title     TEXT GENERATED ALWAYS AS (metadata ->> '$.sort_title') STORED,
    year           INTEGER GENERATED ALWAYS AS (metadata ->> '$.year') STORED,
    genres         TEXT NOT NULL GENERATED ALWAYS AS (metadata -> '$.genres') STORED,
    tags           TEXT NOT NULL GENERATED ALWAYS AS (metadata -> '$.tags') STORED,
    certification  TEXT GENERATED ALWAYS AS (metadata ->> '$.certification.value') STORED,
    rating         REAL GENERATED ALWAYS AS
        ((metadata ->> '$.ratings[0].value') * 10.0 / (metadata ->> '$.ratings[0].max')) STORED,
    status         TEXT GENERATED ALWAYS AS (metadata -> '$.status') STORED,
    identified     INTEGER NOT NULL GENERATED ALWAYS AS (json_array_length(metadata, '$.ids') > 0) STORED,
    search_text    TEXT NOT NULL,
    note           TEXT,
    locked         TEXT NOT NULL,
    metadata       TEXT NOT NULL
) STRICT;
CREATE INDEX shows_library ON shows (library_id);
CREATE INDEX shows_root ON shows (root_id);

CREATE TABLE seasons (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    show_id  INTEGER NOT NULL REFERENCES shows (id) ON DELETE CASCADE,
    number   INTEGER NOT NULL,
    locked   TEXT NOT NULL,
    metadata TEXT NOT NULL,
    UNIQUE (show_id, number)
) STRICT;

CREATE TABLE episodes (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    show_id           INTEGER NOT NULL REFERENCES shows (id) ON DELETE CASCADE,
    numbers           TEXT NOT NULL,
    source            TEXT,
    added             INTEGER NOT NULL,
    original_filename TEXT,
    watched           INTEGER NOT NULL,
    play_count        INTEGER NOT NULL,
    last_played       INTEGER,
    user_rating       REAL,
    title             TEXT NOT NULL GENERATED ALWAYS AS (metadata ->> '$.title') STORED,
    first_aired       TEXT GENERATED ALWAYS AS (metadata ->> '$.first_aired') STORED,
    identified        INTEGER NOT NULL GENERATED ALWAYS AS (json_array_length(metadata, '$.ids') > 0) STORED,
    note              TEXT,
    locked            TEXT NOT NULL,
    metadata          TEXT NOT NULL
) STRICT;
-- Holds everything the show list counts, so it never reads the episodes themselves.
CREATE INDEX episodes_summary ON episodes (show_id, watched, first_aired, numbers);

-- A file belongs to one movie, set, show or season, or through `episode_files` to one or more episodes.
CREATE TABLE media_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    root_id     INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    movie_id    INTEGER REFERENCES movies (id) ON DELETE CASCADE,
    set_id      INTEGER REFERENCES movie_sets (id) ON DELETE CASCADE,
    show_id     INTEGER REFERENCES shows (id) ON DELETE CASCADE,
    season_id   INTEGER REFERENCES seasons (id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    role        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    modified    INTEGER NOT NULL,
    part        INTEGER,
    version     TEXT,
    missing     INTEGER NOT NULL,
    width       INTEGER GENERATED ALWAYS AS (info ->> '$.video.width') STORED,
    height      INTEGER GENERATED ALWAYS AS (info ->> '$.video.height') STORED,
    hdr         TEXT GENERATED ALWAYS AS (info -> '$.video.hdr') STORED,
    video_codec TEXT GENERATED ALWAYS AS (info ->> '$.video.codec') STORED,
    info        TEXT,
    UNIQUE (root_id, path)
) STRICT;
CREATE INDEX media_files_movie ON media_files (movie_id) WHERE movie_id IS NOT NULL;
CREATE INDEX media_files_set ON media_files (set_id) WHERE set_id IS NOT NULL;
CREATE INDEX media_files_show ON media_files (show_id) WHERE show_id IS NOT NULL;
CREATE INDEX media_files_season ON media_files (season_id) WHERE season_id IS NOT NULL;
CREATE INDEX media_files_role ON media_files (role, missing);

CREATE TABLE episode_files (
    episode_id INTEGER NOT NULL REFERENCES episodes (id) ON DELETE CASCADE,
    file_id    INTEGER NOT NULL REFERENCES media_files (id) ON DELETE CASCADE,
    PRIMARY KEY (episode_id, file_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX episode_files_file ON episode_files (file_id);

CREATE TRIGGER episode_files_last_owner_gone AFTER DELETE ON episode_files
BEGIN
    DELETE FROM media_files
    WHERE id = OLD.file_id
      AND COALESCE(movie_id, set_id, show_id, season_id) IS NULL
      AND NOT EXISTS (SELECT 1 FROM episode_files WHERE file_id = OLD.file_id);
END;

CREATE TABLE rename_runs (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    started INTEGER NOT NULL,
    state   TEXT NOT NULL
) STRICT;

CREATE TABLE rename_operations (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id    INTEGER NOT NULL REFERENCES rename_runs (id) ON DELETE CASCADE,
    root_id   INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    item      TEXT NOT NULL,
    operation TEXT NOT NULL,
    done      INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX rename_operations_run ON rename_operations (run_id);
CREATE INDEX rename_operations_root ON rename_operations (root_id);
