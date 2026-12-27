-- Durable exact-instance redirection for queue/session crash recovery.
-- Old IDs are never reused (track_identity_floor). Retain the tombstone even
-- when an index-only alias becomes a changed, newly indexed file later.
CREATE TABLE duplicate_redirect (
    source_id INTEGER PRIMARY KEY CHECK(source_id > 0),
    source_path TEXT NOT NULL,
    source_canonical TEXT NOT NULL,
    keeper_id INTEGER NOT NULL CHECK(keeper_id > 0 AND keeper_id <> source_id),
    keeper_path TEXT NOT NULL,
    keeper_canonical TEXT NOT NULL,
    hash BLOB NOT NULL CHECK(length(hash)=32),
    source_signature TEXT NOT NULL,
    keeper_signature TEXT NOT NULL,
    alias_active INTEGER NOT NULL CHECK(alias_active IN (0,1)),
    merged_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX duplicate_redirect_keeper ON duplicate_redirect(keeper_id);
CREATE INDEX duplicate_redirect_alias ON duplicate_redirect(alias_active,source_path);
