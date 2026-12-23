-- Where the built-in EPUB viewer was in each book, to reopen it at the same page. Kept apart
-- from reading_state, which mirrors KOReader and is never touched by the viewer.
CREATE TABLE viewer_position (
    book_id    INTEGER PRIMARY KEY REFERENCES book(id) ON DELETE CASCADE,
    file_id    INTEGER NOT NULL,          -- the EPUB file read; another file = start again
    file_size  INTEGER NOT NULL DEFAULT 0,
    chapter    INTEGER NOT NULL,          -- index in the reading order (spine)
    block      INTEGER NOT NULL,          -- block of the chapter at the top of the page
    line       INTEGER NOT NULL DEFAULT 0,-- line of that block at the top of the page
    percent    REAL NOT NULL DEFAULT 0,   -- 0..1, estimated through the whole book
    updated_at TEXT NOT NULL              -- RFC3339 UTC
);
