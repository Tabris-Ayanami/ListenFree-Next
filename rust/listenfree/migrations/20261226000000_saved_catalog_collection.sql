-- Original ListenFree saved online collections are read-only catalog references.
-- Preserve only stable identity and display metadata, never media URLs, credentials
-- or cached track lists. Position shares the local My Lists ordering space.
CREATE TABLE IF NOT EXISTS saved_catalog_collection (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL CHECK(provider IN ('kw','wy','bili')),
    category TEXT NOT NULL CHECK(category IN ('playlist','album')),
    catalog_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    artwork TEXT,
    track_count INTEGER CHECK(track_count IS NULL OR track_count >= 0),
    position INTEGER NOT NULL,
    UNIQUE(provider, category, catalog_id)
);
CREATE INDEX IF NOT EXISTS idx_saved_catalog_collection_position
    ON saved_catalog_collection(position);
