-- When both references occupy the same local/mixed playlist, retain the
-- earliest playlist slot (position, then row ID) and leave other local and
-- online entries untouched. The surviving row is repointed next, in the same
-- scanner transaction, rather than silently losing the earlier membership.
DELETE FROM playlist_item AS later
WHERE later.track_id IN ($1, $2)
  AND EXISTS (
      SELECT 1 FROM playlist_item AS earlier
      WHERE earlier.playlist_id = later.playlist_id
        AND earlier.track_id IN ($1, $2)
        AND (earlier.position < later.position OR
             (earlier.position = later.position AND earlier.id < later.id))
  );
