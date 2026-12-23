-- Book files stored inside the database (the "in the database" import mode, or a file moved
-- there): the raw bytes, one row per file. In their own table so that reading the library
-- never loads them. The file's `path` is then `reliure-db:<file id>/<file name>`.
CREATE TABLE file_data (
    file_id INTEGER PRIMARY KEY REFERENCES file(id) ON DELETE CASCADE,
    data    BLOB NOT NULL
);
