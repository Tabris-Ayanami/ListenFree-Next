DELETE FROM playlist_item WHERE playlist_id = $1;
DELETE FROM online_playlist_item WHERE playlist_id = $1;
