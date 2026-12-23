-- Bookmarks set in the built-in EPUB viewer. Separate from KOReader's annotations.
CREATE TABLE viewer_bookmark (
    id         INTEGER PRIMARY KEY,
    book_id    INTEGER NOT NULL REFERENCES book(id) ON DELETE CASCADE,
    chapter    INTEGER NOT NULL,          -- index in the reading order (spine)
    block      INTEGER NOT NULL,          -- block at the top of the bookmarked page
    line       INTEGER NOT NULL DEFAULT 0,
    label      TEXT NOT NULL DEFAULT '',  -- the first words of the page
    percent    REAL NOT NULL DEFAULT 0,   -- 0..1 through the book
    created_at TEXT NOT NULL,             -- RFC3339 UTC
    UNIQUE (book_id, chapter, block, line)
);
