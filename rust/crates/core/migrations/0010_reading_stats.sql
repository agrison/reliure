-- The last reading statistics read from KOReader (JSON), kept to show the dashboard without the
-- reader. One row only: each fetch replaces it.
CREATE TABLE reading_stats (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    fetched_at TEXT NOT NULL,
    data       TEXT NOT NULL
);
