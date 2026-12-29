-- Without a folder of its own, an artist has neither root nor folder.
CREATE TABLE artists (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id INTEGER NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    root_id    INTEGER REFERENCES library_roots (id) ON DELETE SET NULL,
    folder     TEXT,
    added      INTEGER NOT NULL,
    locked     TEXT NOT NULL,
    metadata   TEXT NOT NULL
) STRICT;
CREATE INDEX artists_library ON artists (library_id);
CREATE INDEX artists_root ON artists (root_id) WHERE root_id IS NOT NULL;

CREATE TABLE albums (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id   INTEGER NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    artist_id    INTEGER NOT NULL REFERENCES artists (id) ON DELETE CASCADE,
    root_id      INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    folder       TEXT NOT NULL,
    tag_problems TEXT NOT NULL,
    added        INTEGER NOT NULL,
    locked       TEXT NOT NULL,
    metadata     TEXT NOT NULL
) STRICT;
CREATE INDEX albums_library ON albums (library_id);
CREATE INDEX albums_artist ON albums (artist_id);
CREATE INDEX albums_root ON albums (root_id);

-- A track without an album is a loose file in a folder of several albums.
CREATE TABLE tracks (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    root_id  INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    album_id INTEGER REFERENCES albums (id) ON DELETE CASCADE,
    disc     INTEGER,
    number   INTEGER,
    title    TEXT NOT NULL,
    tags     TEXT NOT NULL,
    audio    TEXT
) STRICT;
CREATE INDEX tracks_album ON tracks (album_id);
CREATE INDEX tracks_root ON tracks (root_id);

ALTER TABLE media_files ADD COLUMN artist_id INTEGER REFERENCES artists (id) ON DELETE CASCADE;
ALTER TABLE media_files ADD COLUMN album_id INTEGER REFERENCES albums (id) ON DELETE CASCADE;
ALTER TABLE media_files ADD COLUMN track_id INTEGER REFERENCES tracks (id) ON DELETE CASCADE;
CREATE INDEX media_files_artist ON media_files (artist_id) WHERE artist_id IS NOT NULL;
CREATE INDEX media_files_album ON media_files (album_id) WHERE album_id IS NOT NULL;
CREATE INDEX media_files_track ON media_files (track_id) WHERE track_id IS NOT NULL;
