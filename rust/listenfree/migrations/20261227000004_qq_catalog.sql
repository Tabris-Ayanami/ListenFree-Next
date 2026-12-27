-- Expand the original immutable provider checks while preserving every
-- existing local/online ordering position, row ID and AUTOINCREMENT high water
-- mark. No media URL or source authorization is stored in these tables.
CREATE TABLE online_playlist_item_next (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN ('kw','wy','bili','kg','mg','tx')),
    catalog_id TEXT NOT NULL CHECK (length(catalog_id) BETWEEN 1 AND 80),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 512),
    artist TEXT NOT NULL DEFAULT '',
    album TEXT NOT NULL DEFAULT '',
    album_id TEXT,
    duration_ms INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
    artwork TEXT,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    position INTEGER NOT NULL,
    source_fields TEXT CHECK(source_fields IS NULL OR (provider IN ('kg','mg','tx') AND length(source_fields)<=1024)),
    UNIQUE (playlist_id, provider, catalog_id)
);
INSERT INTO online_playlist_item_next(id,playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,created_at,position,source_fields)
SELECT id,playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,created_at,position,source_fields FROM online_playlist_item;
INSERT INTO sqlite_sequence(name,seq)
SELECT 'online_playlist_item_next',seq FROM sqlite_sequence WHERE name='online_playlist_item'
AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='online_playlist_item_next');
UPDATE sqlite_sequence SET seq=MAX(seq,COALESCE((SELECT seq FROM sqlite_sequence WHERE name='online_playlist_item'),0)) WHERE name='online_playlist_item_next';
DROP TABLE online_playlist_item;
ALTER TABLE online_playlist_item_next RENAME TO online_playlist_item;
CREATE INDEX idx_online_playlist_item_position ON online_playlist_item(playlist_id,position);

CREATE TABLE saved_catalog_collection_next (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL CHECK(provider IN ('kw','wy','bili','kg','mg','tx')),
    category TEXT NOT NULL CHECK(category IN ('playlist','album')),
    catalog_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    artwork TEXT,
    track_count INTEGER CHECK(track_count IS NULL OR track_count >= 0),
    position INTEGER NOT NULL,
    UNIQUE(provider,category,catalog_id)
);
INSERT INTO saved_catalog_collection_next(id,provider,category,catalog_id,title,artist,artwork,track_count,position)
SELECT id,provider,category,catalog_id,title,artist,artwork,track_count,position FROM saved_catalog_collection;
INSERT INTO sqlite_sequence(name,seq)
SELECT 'saved_catalog_collection_next',seq FROM sqlite_sequence WHERE name='saved_catalog_collection'
AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='saved_catalog_collection_next');
UPDATE sqlite_sequence SET seq=MAX(seq,COALESCE((SELECT seq FROM sqlite_sequence WHERE name='saved_catalog_collection'),0)) WHERE name='saved_catalog_collection_next';
DROP TABLE saved_catalog_collection;
ALTER TABLE saved_catalog_collection_next RENAME TO saved_catalog_collection;
CREATE INDEX idx_saved_catalog_collection_position ON saved_catalog_collection(position);
