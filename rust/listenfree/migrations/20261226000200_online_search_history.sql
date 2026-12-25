-- Original PortableSession's local search.history, not a product setting.
-- No URL, account, script, media path, or provider credential is stored.
CREATE TABLE online_search_history (
    position INTEGER PRIMARY KEY CHECK(position BETWEEN 0 AND 19),
    term TEXT NOT NULL UNIQUE CHECK(length(term) BETWEEN 1 AND 200)
);
