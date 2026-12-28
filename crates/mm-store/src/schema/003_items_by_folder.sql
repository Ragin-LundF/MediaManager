-- A rename gives items new folders by their old ones, once per moved folder.
CREATE INDEX movies_folder ON movies (root_id, folder);
DROP INDEX movies_root;
CREATE INDEX shows_folder ON shows (root_id, folder);
DROP INDEX shows_root;
