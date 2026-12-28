-- The profile of the settings a library is renamed with; NULL uses the templates of its rules.
ALTER TABLE libraries ADD COLUMN rename_profile INTEGER;

-- Files that change names in a circle, as they were before the rename: afterwards the names alone look as if nothing had
-- happened, and a scan makes the library agree with them.
CREATE TABLE rename_files (
    run_id   INTEGER NOT NULL REFERENCES rename_runs (id) ON DELETE CASCADE,
    root_id  INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    path     TEXT NOT NULL,
    size     INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    PRIMARY KEY (run_id, root_id, path)
) STRICT, WITHOUT ROWID;
CREATE INDEX rename_files_root ON rename_files (root_id);
