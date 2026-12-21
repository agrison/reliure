-- User preferences, one row per key. The value is JSON (a string, a number, a boolean…), so a
-- key this version does not know is kept as it is. Replaces the old settings.json file.
CREATE TABLE setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;
