-- Where the movies of a rename were, for the undo: the files alone do not tell it when a movie moves into the folder of
-- its own other version.
CREATE TABLE rename_folders (
    run_id   INTEGER NOT NULL REFERENCES rename_runs (id) ON DELETE CASCADE,
    movie_id INTEGER NOT NULL REFERENCES movies (id) ON DELETE CASCADE,
    folder   TEXT NOT NULL,
    PRIMARY KEY (run_id, movie_id)
) WITHOUT ROWID;
CREATE INDEX rename_folders_movie ON rename_folders (movie_id);
