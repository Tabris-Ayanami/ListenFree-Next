-- Original local artist/album favorite is a separate editable playlist
-- snapshot, not a bulk modification of the liked-songs playlist. Stable source
-- identity is independent of the playlist's display name and later edits.
CREATE TABLE saved_local_collection (
    playlist_id INTEGER PRIMARY KEY REFERENCES playlist(id) ON DELETE CASCADE,
    artist_id INTEGER UNIQUE REFERENCES artist(id) ON DELETE CASCADE,
    album_id INTEGER UNIQUE REFERENCES album(id) ON DELETE CASCADE,
    CHECK ((artist_id IS NOT NULL) <> (album_id IS NOT NULL))
);
