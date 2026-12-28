-- What the user does not want to be asked about. As with needs_review, saving an item leaves these alone, so they
-- survive scans and matches.
ALTER TABLE movies ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shows ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
ALTER TABLE episodes ADD COLUMN not_collecting INTEGER NOT NULL DEFAULT 0;
-- Still holds everything the show list counts.
DROP INDEX episodes_summary;
CREATE INDEX episodes_summary ON episodes (show_id, watched, first_aired, not_collecting, numbers);
