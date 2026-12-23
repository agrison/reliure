# Database

The database is SQLite, opened with `rusqlite` (SQLite bundled in the binary). All database
code lives in `crates/core`; the connection is `db::Db` (one connection behind a mutex,
`read` and `write`, a write being one transaction). The schema is defined by embedded,
versioned SQL migrations; the source of truth is `crates/core/migrations/`.

## Location

- **Database file:** `<config>/library.db`, where `<config>` is `RELIURE_CONFIG_DIR` if set,
  else the OS config folder + `reliure` (`~/Library/Application Support/reliure/` on macOS,
  `%AppData%\reliure\` on Windows, `~/.config/reliure/` on Linux). See `paths::db_path`.
- **Library directory** (where ebook files are copied and organised) is a **separate,
  user-configurable** folder (`<config>/Library` by default), not the config folder.
- Tests use a private in-memory database (`Db::open_in_memory`) or a throwaway
  `RELIURE_CONFIG_DIR`.

## Connection pragmas

Set when the connection opens (`db::PRAGMAS`):

| Pragma | Value | Why |
| --- | --- | --- |
| `foreign_keys` | `ON` | Enforce referential integrity — the `ON DELETE CASCADE`/`SET NULL` rules below depend on it. |
| `journal_mode` | `WAL` | Readers do not wait for the writer on the on-disk database. |
| `busy_timeout` | `5000` ms | Ride out transient locks instead of failing immediately. |

## Schema

One book has many files (formats), many authors (with a role and order), zero
or one series, and many tags.

```mermaid
erDiagram
    AUTHOR ||--o{ BOOK_AUTHOR : contributes
    BOOK ||--o{ BOOK_AUTHOR : has
    SERIES ||--o{ BOOK : groups
    BOOK ||--o{ BOOK_TAG : tagged
    TAG ||--o{ BOOK_TAG : labels
    BOOK ||--o{ FILE : contains
    FILE ||--o| FILE_DATA : stores
    BOOK ||--o| READING_STATE : tracks
    BOOK ||--o{ ANNOTATION : has
    BOOK ||--o| BOOK_FTS : indexes
    BOOK ||--o| CONTENT_INDEX : content
    BOOK ||--o| CONTENT_FTS : searches
    BOOK ||--o| VIEWER_POSITION : resumes
    BOOK ||--o{ VIEWER_BOOKMARK : marks

    AUTHOR {
        INTEGER id PK
        TEXT name UK
        TEXT sort_name
    }

    SERIES {
        INTEGER id PK
        TEXT name UK
        TEXT sort_name
    }

    BOOK {
        INTEGER id PK
        TEXT title
        TEXT title_sort
        TEXT description
        TEXT language
        TEXT isbn
        TEXT published_at
        INTEGER series_id FK
        REAL series_index
        TEXT added_at
        TEXT updated_at
        TEXT cover_path
        INTEGER remote_path_override_enabled
        TEXT remote_path_override
    }

    BOOK_AUTHOR {
        INTEGER book_id PK
        INTEGER author_id PK
        TEXT role PK
        INTEGER position
    }

    TAG {
        INTEGER id PK
        TEXT name UK
    }

    BOOK_TAG {
        INTEGER book_id PK
        INTEGER tag_id PK
    }

    FILE {
        INTEGER id PK
        INTEGER book_id FK
        TEXT path UK
        TEXT format
        INTEGER size
        TEXT sha256
        TEXT added_at
    }

    FILE_DATA {
        INTEGER file_id PK
        BLOB data
    }

    READING_STATE {
        INTEGER book_id PK
        REAL percent
        INTEGER pages
        TEXT status
        TEXT device
        TEXT last_read_at
        TEXT synced_at
    }

    ANNOTATION {
        INTEGER id PK
        INTEGER book_id FK
        TEXT text
        TEXT note
        TEXT chapter
        TEXT drawer
        TEXT created_at
        TEXT dedup_key UK
    }

    BOOK_FTS {
        TEXT title
        TEXT authors
        TEXT series
        TEXT tags
    }

    CONTENT_INDEX {
        INTEGER book_id PK
        INTEGER file_id FK
        TEXT status
        INTEGER chars
        TEXT error
        TEXT indexed_at
    }

    CONTENT_FTS {
        INTEGER book_id
        INTEGER ordinal
        INTEGER page
        TEXT body
    }

    SCHEMA_VERSION {
        INTEGER version
    }

    VIEWER_POSITION {
        INTEGER book_id PK
        INTEGER file_id
        INTEGER file_size
        INTEGER chapter
        INTEGER block
        INTEGER line
        REAL percent
        TEXT updated_at
    }

    VIEWER_BOOKMARK {
        INTEGER id PK
        INTEGER book_id FK
        INTEGER chapter
        INTEGER block
        INTEGER line
        TEXT label
        REAL percent
        TEXT created_at
    }

    SETTING {
        TEXT key PK
        TEXT value
    }

    READING_STATS {
        INTEGER id PK
        TEXT fetched_at
        TEXT data
    }

    SMART_SHELF {
        INTEGER id PK
        TEXT name
        TEXT match
        TEXT rules_json
        INTEGER position
        TEXT created_at
        TEXT updated_at
    }
```

Mermaid's GitHub renderer accepts one key marker per attribute, so composite
primary-key columns are marked `PK` only in the diagram. The relationships above
show the foreign-key links.

### Tables

- **`book`** — the central entity. Scalar metadata (`title`, `title_sort`,
  `description`, `language`, `isbn`, `published_at`, `cover_path`), a nullable
  `series_id` (+ `series_index REAL`), and `added_at` / `updated_at` timestamps
  stored as RFC3339 UTC strings. `published_at` is free-form text (ISO 8601 when
  known) because ebook metadata dates are notoriously irregular. `remote_path_override_enabled`
  and `remote_path_override` store the optional per-book KOReader destination
  path override added by migration `0002`.
- **`author`** — unique `name`, plus a `sort_name` ("Last, First") used for
  ordering. When not supplied, `sort_name` is derived from the name.
- **`series`** — unique `name` + `sort_name`.
- **`tag`** — unique `name`.
- **`book_author`** — the contribution link. Primary key `(book_id, author_id,
  role)` so the same person can be, say, both author and translator of a work.
  Carries the MARC `role` ("aut", "trl", "edt"…) and a `position` for display
  order.
- **`book_tag`** — plain many-to-many join.
- **`file`** — one row per physical file (a book can have several formats,
  currently EPUB and PDF). `path` is UNIQUE (a file lives in exactly one place),
  and `sha256` is indexed for import deduplication. `path` is absolute, or for a file
  stored in the database `reliure-db:<file id>/<file name>` (`BookFile::is_embedded`):
  unique, and still ending with the file name. A moved file is given its new place by
  `catalog::relocate` / `find_moved` (path, size and fingerprint updated).
- **`file_data`** — the bytes of the files stored in the database (import mode "in the
  database", or a file moved there), migration `0013`: `file_id` (primary key, so the
  rowid used for incremental blob I/O, `ON DELETE CASCADE`) and `data` (raw `BLOB`, not
  base64). In its own table so that reading the library never loads them. Written and
  read in 1 MB pieces (`blob_open`), never a whole book in memory; at most 1,000,000,000
  bytes a file (SQLite's limit). Code that needs the file on disk asks
  `embedded::local_path`, which extracts a copy into `<config>/cache/embedded/`
  (named after the file id and fingerprint, emptied at start). Putting every file back
  on disk ends with a `VACUUM` to give the space back.
- **`reading_state`** — one row per book read on a KOReader device (mirrored
  from its `.sdr` sidecars): `percent` (0..1), `pages` (total pages of the device
  rendering, 0 = unknown; migration `0004`), `status`
  (reading/complete/abandoned/new), `device`, `last_read_at` (KOReader's
  `summary.modified`, verbatim), `rating` (KOReader `summary.rating`, 1..5, 0 =
  unrated) with `rating_manual` (a rating set inside Reliure, protected from
  device sync; migration `0008`) and `synced_at` (RFC3339). Primary key
  `book_id`. Indexed by `status` (sidebar reading filters). Device sync merges
  per field: progress advances only, and a manual rating is never overwritten
  (KOReader only fills in an unrated book).
- **`annotation`** — highlights and notes imported from KOReader: `text`,
  `note`, `chapter`, `drawer` (highlight style), `created_at` (device datetime)
  and a `dedup_key` with `UNIQUE (book_id, dedup_key)` so a re-sync is
  idempotent. Indexed by `book_id`. Added in migration `0003`. No place in the
  book is stored: the viewer finds each highlight again by its text and chapter title.
- **`schema_version`** — bookkeeping for the migration runner (see below).
- **`smart_shelf`** — dynamic shelf definitions. `match` is `all` or `any`;
  `rules_json` stores the ordered rule list as JSON. Membership is evaluated at
  read time by the app layer, because some predicates depend on connected-reader
  state (`on_device`). Added in migration `0005`.
- **`content_index`** — per-book status for the extracted-text index:
  `indexed`, `empty` or `failed`, the source `file_id`, character count, last
  error and `indexed_at`. Added in migration `0006`.
- **`content_fts`** — FTS5 virtual table storing extracted EPUB/PDF body text
  as one row per searchable fragment. `book_id`, `ordinal` and `page` are
  unindexed columns used to group snippets by book and order occurrences inside
  a book. Added in migration `0006`, reshaped by `0007`.
- **`setting`** — user preferences, one row per key, the value as JSON (a string, a
  number, a boolean or an object), `WITHOUT ROWID` (migration `0009`). Read and written
  as a whole by `settings::Settings` (`load`, `save`); keys are camelCase, and a key
  this version does not know is kept as it is when saving. The reading settings of the
  viewer are one key, `viewer`, holding one object. On a new database, an old
  `settings.json` found in the config folder is imported once. There is no settings
  file beside the database.
- **`reading_stats`** — the last reading statistics fetched from KOReader's Statistics
  plugin (`statistics.sqlite3`), as one JSON document (`data`) with its `fetched_at`
  (RFC3339), so the dashboard shows them without the reader (migration `0010`). One row
  only (`CHECK (id = 1)`): each fetch replaces it. Not linked to `book`: the plugin
  names books by title.
- **`viewer_position`** — where the built-in EPUB viewer was in each book, to
  reopen it at the same page (migration `0011`): `file_id` and `file_size` of the
  EPUB read (another file reopens at the start of the same chapter), `chapter`
  (index in the spine), `block` and `line` at the top of the page, `percent`
  (0..1 through the book, shown as "Resume (37 %)") and `updated_at` (RFC3339).
  Primary key `book_id`. Written at most once a second while reading and when the
  window closes. Separate from `reading_state` on purpose: the viewer never
  changes KOReader's progress, status or rating.
- **`viewer_bookmark`** — bookmarks set in the viewer (migration `0012`): `chapter`,
  `block`, `line` of the top of the bookmarked page, `label` (its first words),
  `percent`, `created_at`. `UNIQUE (book_id, chapter, block, line)`: bookmarking the
  same place twice keeps one row. Separate from KOReader's `annotation`.

Deleting a book cascades to `book_author`, `book_tag`, `file`, `reading_state`,
`annotation`, `content_index`, `viewer_position` and `viewer_bookmark`, and from `file` to `file_data` (via `ON DELETE CASCADE`); its `book_fts` and
`content_fts` rows are removed explicitly in the same transaction. Deleting a series sets dependent
`book.series_id` to NULL.

### Sorting conventions

Listings order by the sort key, falling back to the display value when the sort
key is empty: `CASE WHEN title_sort='' THEN title ELSE title_sort END COLLATE
NOCASE`. Series listings order by `series_index` first.

## Full-text search (FTS5)

`book_fts` is an FTS5 virtual table with columns `title, authors, series, tags`
and `rowid = book.id`. `content_fts` is a separate FTS5 virtual table with
`body` plus unindexed `book_id`, `ordinal` and `page`, enabled by the
user-facing "Recherche plein texte" setting. Keeping the indexes separate lets
metadata search stay fast and ranked well, while extracted book text can be
rebuilt independently and returned as contextual snippets. Two decisions worth
noting:

- **Standard (content-storing) FTS5 table, not `content=''`.** A contentless
  table forbids ordinary `UPDATE`/`DELETE`, which would make re-indexing a book
  after an edit painful. The stored text is tiny for a personal library, so we
  keep a normal table and get plain DML.
- **`tokenize = "unicode61 remove_diacritics 2"`** → search is
  accent-insensitive (`etranger` matches "L'Étranger").

The index is **maintained by application code**, not triggers, because the
indexed text is denormalized across several joined tables. `search::sync_fts`
rebuilds a book's row (title + concatenated author names + series + tags) inside
the same write transaction as any create/update. Queries rank by `bm25` (`ORDER
BY rank`). User input is sanitised into a safe MATCH expression by
`search::fts_query`: each term is quoted and suffixed with `*` for prefix matching,
combined with implicit AND.

## Import deduplication & covers

The import relies on two queries of `books`:

- `find_by_sha` — an identical file (same `file.sha256`) is skipped as a duplicate.
- `find_by_title_author` — a case-insensitive title+primary-author match lets a new
  file be **attached** to an existing book as another format instead of creating a
  duplicate.

Cover thumbnails are generated at import and cached as `<config>/covers/<book id>.jpg`;
`book.cover_path` stores the `<book id>.jpg` name, resolved against that folder.

## Migrations

A deliberately small, home-grown runner (`db::migrate`):

- SQL files live in `crates/core/migrations/` and are embedded with `include_str!`,
  listed in `db::MIGRATIONS` (a test checks the list matches the folder).
- Filenames are `NNNN_description.sql`; the numeric prefix is the version
  (`0001_init.sql` → 1).
- A `schema_version` table records applied versions. On `Db::open`, every migration
  with a version greater than the current maximum is applied **in its own
  transaction**, in order. Reopening an up-to-date database is a no-op. A database
  newer than the program is refused with a message asking to update Reliure.

**To add a migration:** add the next `000N_description.sql` to the folder and to
`db::MIGRATIONS`. Never edit an already-released migration — append a new one.
Update this document when the schema changes.
