-- Local and catalog references occupy the same ordered playlist, without
-- inventing file paths or inserting virtual tracks into the local library.
CREATE TABLE online_playlist_item (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN ('kw','wy','bili')),
    catalog_id TEXT NOT NULL CHECK (length(catalog_id) BETWEEN 1 AND 80),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 512),
    artist TEXT NOT NULL DEFAULT '',
    album TEXT NOT NULL DEFAULT '',
    album_id TEXT,
    duration_ms INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
    artwork TEXT,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    position INTEGER NOT NULL,
    UNIQUE (playlist_id, provider, catalog_id)
);
CREATE INDEX idx_online_playlist_item_position ON online_playlist_item(playlist_id, position);
