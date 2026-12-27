-- Keep a destination's existing lyrics; otherwise preserve the old row's
-- actual lyric data before cascading deletion of the stale track.
INSERT INTO lyrics (track_id, content)
    SELECT $1, content FROM lyrics WHERE track_id = $2 AND length(trim(content)) > 0
    ON CONFLICT (track_id) DO NOTHING;
