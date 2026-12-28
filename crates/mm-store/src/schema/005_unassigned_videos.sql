-- Videos of the last scan that belong to no movie or show, so that somebody can look after them.
CREATE TABLE unassigned_videos (
    root_id INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    path    TEXT NOT NULL,
    PRIMARY KEY (root_id, path)
) STRICT, WITHOUT ROWID;
