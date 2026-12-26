-- Only a result explicitly accepted from the match dialog. The marker embeds
-- the exact source activation and track identity; it is not a media URL.
CREATE TABLE matched_online_lyrics (
    marker TEXT PRIMARY KEY NOT NULL,
    raw TEXT NOT NULL CHECK (length(CAST(raw AS BLOB)) BETWEEN 1 AND 8388608)
);
