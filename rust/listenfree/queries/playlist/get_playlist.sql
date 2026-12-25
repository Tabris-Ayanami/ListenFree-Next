SELECT playlist.id,playlist.name,playlist.created_at,playlist.type,playlist.position,
       COUNT(pi.id) + (SELECT COUNT(*) FROM online_playlist_item oi WHERE oi.playlist_id=playlist.id) AS track_count,
       COALESCE(SUM(track.duration),0) + COALESCE((SELECT SUM(oi.duration_ms / 1000) FROM online_playlist_item oi WHERE oi.playlist_id=playlist.id),0) AS total_duration
FROM playlist
LEFT JOIN playlist_item pi ON playlist.id=pi.playlist_id
LEFT JOIN track ON pi.track_id=track.id
WHERE playlist.id=$1
GROUP BY playlist.id;
