-- SQLite INTEGER PRIMARY KEY can reuse the greatest deleted rowid.
-- The playback queue and UI retain stable local track IDs between scanning
-- operations; never allocate a deleted ID to a different song in the
-- production scanner. A single additive, persistent high-water mark keeps
-- the allocator independent of current track count and leaves old rows,
-- playlists, settings and audio files completely untouched.
CREATE TABLE track_identity_floor (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last_id INTEGER NOT NULL CHECK (last_id >= 0)
);
INSERT INTO track_identity_floor(singleton, last_id)
    SELECT 1, MAX(0, COALESCE(MAX(id), 0)) FROM track;

-- Track creations and explicit legacy imports both advance the floor.
-- Updates of an existing location do not allocate a second identity.
CREATE TRIGGER track_identity_floor_after_insert
AFTER INSERT ON track
BEGIN
    UPDATE track_identity_floor SET last_id = MAX(last_id, NEW.id)
        WHERE singleton = 1;
END;
