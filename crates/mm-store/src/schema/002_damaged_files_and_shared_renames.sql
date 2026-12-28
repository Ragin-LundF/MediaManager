-- An NFO whose content could not be read as a whole. Nothing rewrites it unasked.
ALTER TABLE media_files ADD COLUMN damaged INTEGER NOT NULL DEFAULT 0;

-- The other items of the same rename, e.g. the second episode of a file with two.
ALTER TABLE rename_operations ADD COLUMN also TEXT NOT NULL DEFAULT '[]';
