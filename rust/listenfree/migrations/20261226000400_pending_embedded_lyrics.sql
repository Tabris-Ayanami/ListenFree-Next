-- Original match/apply: durable pending embedded lyric writes. Only explicit
-- user acceptance may create a job, and exact file identity is rechecked.
CREATE TABLE pending_embedded_lyrics (
    path TEXT PRIMARY KEY NOT NULL,
    track_id INTEGER NOT NULL,
    token TEXT NOT NULL,
    protection TEXT NOT NULL,
    raw TEXT NOT NULL CHECK(length(CAST(raw AS BLOB)) BETWEEN 1 AND 8388608),
    failed INTEGER NOT NULL DEFAULT 0 CHECK(failed IN (0,1))
);
