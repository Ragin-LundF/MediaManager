-- When the user rated something here, or took the rating away: the newer rating wins against Trakt. Triggers note it, so
-- that nobody who saves an item has to think of it. Unknown for ratings from before, and for those of new items, which
-- come from NFO files.
ALTER TABLE movies ADD COLUMN user_rated INTEGER;
ALTER TABLE shows ADD COLUMN user_rated INTEGER;
ALTER TABLE episodes ADD COLUMN user_rated INTEGER;
CREATE TRIGGER movies_rated AFTER UPDATE OF user_rating ON movies WHEN NEW.user_rating IS NOT OLD.user_rating
BEGIN
    UPDATE movies SET user_rated = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER shows_rated AFTER UPDATE OF user_rating ON shows WHEN NEW.user_rating IS NOT OLD.user_rating
BEGIN
    UPDATE shows SET user_rated = unixepoch() WHERE id = NEW.id;
END;
CREATE TRIGGER episodes_rated AFTER UPDATE OF user_rating ON episodes WHEN NEW.user_rating IS NOT OLD.user_rating
BEGIN
    UPDATE episodes SET user_rated = unixepoch() WHERE id = NEW.id;
END;
