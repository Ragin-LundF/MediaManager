-- As with movies, saving an album or artist leaves needs_review alone.
ALTER TABLE artists ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0;
ALTER TABLE albums ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0;

-- What a job still has to find out. The services answer so slowly that it can take hours, so it goes on after a restart.
CREATE TABLE waiting_matches (
    id        INTEGER PRIMARY KEY,
    album_id  INTEGER UNIQUE REFERENCES albums (id) ON DELETE CASCADE,
    artist_id INTEGER UNIQUE REFERENCES artists (id) ON DELETE CASCADE,
    options   TEXT NOT NULL,
    CHECK ((album_id IS NULL) <> (artist_id IS NULL))
) STRICT;
