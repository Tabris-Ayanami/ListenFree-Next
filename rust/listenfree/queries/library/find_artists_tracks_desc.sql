-- Count unique track IDs per artist while retaining both credit paths.
WITH credits(artist_id, track_id) AS (
    SELECT aa.artist_id, t.id
    FROM album_artist aa JOIN track t ON t.album_id = aa.album_id
    UNION
    SELECT ta.artist_id, ta.track_id FROM track_artist ta
),
counts AS (
    SELECT artist_id, COUNT(*) AS n FROM credits GROUP BY artist_id
)
SELECT a.id FROM artist a
LEFT JOIN counts c ON c.artist_id = a.id
ORDER BY COALESCE(c.n, 0) DESC,
         a.name_sortable COLLATE NOCASE ASC, a.id ASC;
