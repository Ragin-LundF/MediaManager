-- The user decided which videos these movies consist of; scans keep them together. As with hidden, saving a movie leaves
-- this alone.
ALTER TABLE movies ADD COLUMN by_hand INTEGER NOT NULL DEFAULT 0;
