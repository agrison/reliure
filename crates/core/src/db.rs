//! The SQLite database: one connection behind a mutex, and the embedded migrations.
//!
//! The applied versions are recorded in `schema_version`, one row per version.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, Transaction};

/// Migrations in order: (version, file name, SQL). Never edit an applied one: add a new file.
const MIGRATIONS: &[(i64, &str, &str)] = &[
    (
        1,
        "0001_init.sql",
        include_str!("../migrations/0001_init.sql"),
    ),
    (
        2,
        "0002_remote_path_override.sql",
        include_str!("../migrations/0002_remote_path_override.sql"),
    ),
    (
        3,
        "0003_reading.sql",
        include_str!("../migrations/0003_reading.sql"),
    ),
    (
        4,
        "0004_reading_pages.sql",
        include_str!("../migrations/0004_reading_pages.sql"),
    ),
    (
        5,
        "0005_smart_shelves.sql",
        include_str!("../migrations/0005_smart_shelves.sql"),
    ),
    (
        6,
        "0006_content_fts.sql",
        include_str!("../migrations/0006_content_fts.sql"),
    ),
    (
        7,
        "0007_content_fragments.sql",
        include_str!("../migrations/0007_content_fragments.sql"),
    ),
    (
        8,
        "0008_reading_rating.sql",
        include_str!("../migrations/0008_reading_rating.sql"),
    ),
    (
        9,
        "0009_settings.sql",
        include_str!("../migrations/0009_settings.sql"),
    ),
    (
        10,
        "0010_reading_stats.sql",
        include_str!("../migrations/0010_reading_stats.sql"),
    ),
    (
        11,
        "0011_viewer_position.sql",
        include_str!("../migrations/0011_viewer_position.sql"),
    ),
    (
        12,
        "0012_viewer_bookmark.sql",
        include_str!("../migrations/0012_viewer_bookmark.sql"),
    ),
    (
        13,
        "0013_file_data.sql",
        include_str!("../migrations/0013_file_data.sql"),
    ),
];

/// Referential integrity, a patient writer, WAL.
const PRAGMAS: &str =
    "PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL;";

pub struct Db {
    pub path: PathBuf,
    conn: Mutex<Connection>,
}

impl Db {
    /// Opens (or creates) the database at `path` and applies the pending migrations.
    pub fn open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)
            .with_context(|| format!("opening the database {}", path.display()))?;
        Db::init(conn, path.to_path_buf())
    }

    /// A private in-memory database, for tests.
    pub fn open_in_memory() -> Result<Db> {
        Db::init(Connection::open_in_memory()?, PathBuf::from(":memory:"))
    }

    fn init(mut conn: Connection, path: PathBuf) -> Result<Db> {
        conn.execute_batch(PRAGMAS)?;
        migrate(&mut conn).context("applying the migrations")?;
        Ok(Db {
            path,
            conn: Mutex::new(conn),
        })
    }

    /// Runs `job` on the connection. Keep it short: every other caller waits.
    pub fn read<T>(&self, job: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        job(&self.lock())
    }

    /// Runs `job` in one transaction: committed if it returns `Ok`, rolled back otherwise.
    pub fn write<T>(&self, job: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let out = job(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic in another job does not corrupt SQLite: keep serving.
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The schema version of the program: the last migration.
pub fn latest_version() -> i64 {
    MIGRATIONS.last().map_or(0, |m| m.0)
}

/// The applied schema version (0 for a new database).
pub fn current_version(conn: &Connection) -> Result<i64> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL)")?;
    let version: Option<i64> =
        conn.query_row("SELECT MAX(version) FROM schema_version", [], |row| {
            row.get(0)
        })?;
    Ok(version.unwrap_or(0))
}

/// Applies every migration newer than the database, each in its own transaction.
fn migrate(conn: &mut Connection) -> Result<()> {
    let current = current_version(conn)?;
    if current > latest_version() {
        bail!(
            "this database has schema version {current}, newer than this version of Reliure \
             ({}): update Reliure",
            latest_version()
        );
    }
    for (version, name, sql) in MIGRATIONS.iter().filter(|m| m.0 > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)
            .with_context(|| format!("migration {name}"))?;
        tx.execute(
            "INSERT INTO schema_version (version) VALUES (?1)",
            [version],
        )
        .with_context(|| format!("recording migration {name}"))?;
        tx.commit()
            .with_context(|| format!("committing migration {name}"))?;
        log::info!("applied migration {name}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(db: &Db) -> i64 {
        db.read(current_version).unwrap()
    }

    #[test]
    fn migrations_are_numbered_and_match_the_files() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".sql"))
            .collect();
        on_disk.sort();
        let listed: Vec<&str> = MIGRATIONS.iter().map(|m| m.1).collect();
        assert_eq!(on_disk, listed, "a migration file is not in MIGRATIONS");
        for (version, name, _) in MIGRATIONS {
            assert_eq!(name[..4].parse::<i64>().unwrap(), *version, "{name}");
        }
    }

    #[test]
    fn migrate_is_idempotent() {
        let db = Db::open_in_memory().unwrap();
        db.write(|tx| {
            let rows: i64 =
                tx.query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))?;
            assert_eq!(rows, MIGRATIONS.len() as i64, "one row per version");
            Ok(())
        })
        .unwrap();
        let mut conn = db.lock();
        migrate(&mut conn).unwrap();
        drop(conn);
        assert_eq!(version(&db), latest_version());
    }

    #[test]
    fn a_file_database_persists_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let db = Db::open(&path).unwrap();
        db.write(|tx| {
            tx.execute("INSERT INTO author (name) VALUES ('Persistent')", [])?;
            Ok(())
        })
        .unwrap();
        drop(db);

        let db = Db::open(&path).unwrap();
        let name: String = db
            .read(|conn| Ok(conn.query_row("SELECT name FROM author", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(name, "Persistent");
        assert_eq!(version(&db), latest_version());
    }

    #[test]
    fn pragmas_are_set() {
        let db = Db::open_in_memory().unwrap();
        db.read(|conn| {
            let foreign_keys: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
            let timeout: i64 = conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
            assert_eq!((foreign_keys, timeout), (1, 5000));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_database_stopped_at_version_5_is_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE schema_version (version INTEGER NOT NULL)")
            .unwrap();
        for (version, _, sql) in MIGRATIONS.iter().take(5) {
            conn.execute_batch(sql).unwrap();
            conn.execute("INSERT INTO schema_version VALUES (?1)", [version])
                .unwrap();
        }
        drop(conn);

        let db = Db::open(&path).unwrap();
        assert_eq!(version(&db), latest_version());
        db.read(|conn| {
            conn.execute(
                "INSERT INTO content_fts (book_id, ordinal, page, body) VALUES (1, 0, 1, 'x')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_database_newer_than_the_program_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE schema_version (version INTEGER NOT NULL); INSERT INTO schema_version VALUES (99);")
            .unwrap();
        drop(conn);
        let error = Db::open(&path).err().expect("must refuse");
        let message = format!("{error:#}");
        assert!(message.contains("newer"), "{message}");
    }

    #[test]
    fn a_failed_write_is_rolled_back() {
        let db = Db::open_in_memory().unwrap();
        let result: Result<()> = db.write(|tx| {
            tx.execute("INSERT INTO author (name) VALUES ('ghost')", [])?;
            bail!("boom")
        });
        assert!(result.is_err());
        let count: i64 = db
            .read(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM author", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 0);
    }
}
