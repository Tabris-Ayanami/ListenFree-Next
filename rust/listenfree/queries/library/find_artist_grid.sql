-- Batch metadata and representative artwork identities without reading image BLOBs.
-- A track can belong to the same artist through both album_artist and track_artist;
-- count unique media IDs, as the original QML catalog counts each song once.
SELECT a.id, a.name,
       (SELECT COUNT(*) FROM album_artist aa WHERE aa.artist_id = a.id) AS album_count,
       (SELECT COUNT(*) FROM (
           SELECT t.id FROM track t JOIN album_artist aa ON t.album_id = aa.album_id
             WHERE aa.artist_id = a.id
           UNION
           SELECT ta.track_id FROM track_artist ta WHERE ta.artist_id = a.id
       )) AS track_count,
       (SELECT al.id FROM album al JOIN album_artist aa ON aa.album_id = al.id
        WHERE aa.artist_id = a.id AND al.artwork_id IS NOT NULL
        ORDER BY al.release_date ASC, al.id ASC LIMIT 1) AS cover_album_id,
       (SELECT t.id FROM track t WHERE t.artwork_id IS NOT NULL AND
        t.id IN (
           SELECT at.id FROM track at JOIN album_artist aa ON at.album_id = aa.album_id
             WHERE aa.artist_id = a.id
           UNION
           SELECT ta.track_id FROM track_artist ta WHERE ta.artist_id = a.id
        ) ORDER BY t.id DESC LIMIT 1) AS cover_track_id
FROM artist a ORDER BY a.name_sortable COLLATE NOCASE ASC, a.id ASC;
