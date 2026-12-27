-- A user explicitly removing a local item from the catalog does not delete
-- the file. Automatic scans must respect that exact path across restarts.
CREATE TABLE library_exclusion (
    path TEXT PRIMARY KEY NOT NULL
);
