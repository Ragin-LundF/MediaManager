-- What the user said about folders of a mixed library: whether they hold a series. The paths are relative to the root.
CREATE TABLE folder_kinds (
    root_id INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    folder  TEXT NOT NULL,
    is_show INTEGER NOT NULL,
    PRIMARY KEY (root_id, folder)
) STRICT, WITHOUT ROWID;
