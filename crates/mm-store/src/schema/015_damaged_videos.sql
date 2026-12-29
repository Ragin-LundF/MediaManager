-- What was found out by reading a video: "unreadable" or "ends_early", as JSON. The other problems follow from size, info
-- and runtime when they are asked for, so they are there at once for the files of an old library.
ALTER TABLE media_files ADD COLUMN problem TEXT;
