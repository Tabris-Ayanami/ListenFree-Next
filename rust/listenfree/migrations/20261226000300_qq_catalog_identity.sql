-- Extend the original catalog stores to QQ without changing old stable item IDs,
-- position, titles, dates, or provider authority. Typed QQ metadata stores only
-- public identifiers and byte sizes, never a URL/cookie/source grant.
ALTER TABLE online_playlist_item RENAME TO online_playlist_item_previous;
CREATE TABLE online_playlist_item (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK(provider IN ('kw','wy','bili','tx')),
    catalog_id TEXT NOT NULL CHECK(length(catalog_id) BETWEEN 1 AND 80),
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 512),
    artist TEXT NOT NULL DEFAULT '',
    album TEXT NOT NULL DEFAULT '',
    album_id TEXT,
    duration_ms INTEGER CHECK(duration_ms IS NULL OR duration_ms>=0),
    artwork TEXT,
    qq_context TEXT CHECK(qq_context IS NULL OR (provider='tx' AND length(qq_context)<=512)),
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    position INTEGER NOT NULL,
    UNIQUE(playlist_id,provider,catalog_id)
);
INSERT INTO online_playlist_item(id,playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,created_at,position)
SELECT id,playlist_id,provider,catalog_id,title,artist,album,album_id,duration_ms,artwork,created_at,position
FROM online_playlist_item_previous;
INSERT INTO sqlite_sequence(name,seq)
SELECT 'online_playlist_item',seq FROM sqlite_sequence WHERE name='online_playlist_item_previous'
AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='online_playlist_item');
UPDATE sqlite_sequence SET seq=MAX(seq,COALESCE((SELECT seq FROM sqlite_sequence WHERE name='online_playlist_item_previous'),0))
WHERE name='online_playlist_item';
DROP TABLE online_playlist_item_previous;
CREATE INDEX idx_online_playlist_item_position ON online_playlist_item(playlist_id,position);

ALTER TABLE saved_catalog_collection RENAME TO saved_catalog_collection_previous;
CREATE TABLE saved_catalog_collection (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL CHECK(provider IN ('kw','wy','bili','tx')),
    category TEXT NOT NULL CHECK(category IN ('playlist','album')),
    catalog_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    artwork TEXT,
    track_count INTEGER CHECK(track_count IS NULL OR track_count>=0),
    position INTEGER NOT NULL,
    UNIQUE(provider,category,catalog_id)
);
INSERT INTO saved_catalog_collection(id,provider,category,catalog_id,title,artist,artwork,track_count,position)
SELECT id,provider,category,catalog_id,title,artist,artwork,track_count,position FROM saved_catalog_collection_previous;
INSERT INTO sqlite_sequence(name,seq)
SELECT 'saved_catalog_collection',seq FROM sqlite_sequence WHERE name='saved_catalog_collection_previous'
AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='saved_catalog_collection');
UPDATE sqlite_sequence SET seq=MAX(seq,COALESCE((SELECT seq FROM sqlite_sequence WHERE name='saved_catalog_collection_previous'),0))
WHERE name='saved_catalog_collection';
DROP TABLE saved_catalog_collection_previous;
CREATE INDEX idx_saved_catalog_collection_position ON saved_catalog_collection(position);
