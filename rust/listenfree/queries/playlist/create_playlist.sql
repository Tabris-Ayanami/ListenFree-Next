INSERT INTO playlist (name, position)
    VALUES($1, MAX(COALESCE((SELECT MAX(position) FROM playlist), 0),
                   COALESCE((SELECT MAX(position) FROM saved_catalog_collection), 0)) + 1);
