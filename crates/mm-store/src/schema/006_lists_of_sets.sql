-- The movies a provider lists for a collection, whether they are in the library or not. A set that is made another
-- collection loses its list.
CREATE TABLE movie_set_lists (
    set_id     INTEGER PRIMARY KEY REFERENCES movie_sets (id) ON DELETE CASCADE,
    -- One of the ids of the set.
    collection TEXT NOT NULL,
    movies     TEXT NOT NULL
) STRICT;
-- Tells which of them are there without reading all metadata.
CREATE INDEX movies_ids ON movies (metadata -> '$.ids');
