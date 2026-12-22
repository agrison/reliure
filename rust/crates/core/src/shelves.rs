//! Smart shelves: saved rule sets evaluated against a library snapshot.

mod matching;

pub use matching::{DevicePresence, books_of, count, matches};

use anyhow::{Result, bail};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::models::parse_timestamp;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub field: String,
    pub operator: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SmartShelf {
    pub id: i64,
    pub name: String,
    /// `all` or `any`.
    pub match_all: bool,
    pub rules: Vec<Rule>,
    pub position: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

const COLUMNS: &str = "id, name, match, rules_json, position, created_at, updated_at";

fn shelf_from_row(row: &Row) -> rusqlite::Result<SmartShelf> {
    let id: i64 = row.get(0)?;
    let rules = serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_else(|error| {
        // One damaged shelf must not keep the whole library from opening.
        log::warn!("shelf {id} has unreadable rules, treated as empty: {error}");
        Vec::new()
    });
    Ok(SmartShelf {
        id,
        name: row.get(1)?,
        match_all: row.get::<_, String>(2)? != "any",
        rules,
        position: row.get(4)?,
        created_at: parse_timestamp(&row.get::<_, String>(5)?),
        updated_at: parse_timestamp(&row.get::<_, String>(6)?),
    })
}

/// All shelves in display order.
pub fn list(conn: &Connection) -> Result<Vec<SmartShelf>> {
    let sql =
        format!("SELECT {COLUMNS} FROM smart_shelf ORDER BY position, name COLLATE NOCASE, id");
    Ok(conn
        .prepare(&sql)?
        .query_map([], shelf_from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn by_id(conn: &Connection, id: i64) -> Result<Option<SmartShelf>> {
    let sql = format!("SELECT {COLUMNS} FROM smart_shelf WHERE id = ?1");
    Ok(conn.query_row(&sql, [id], shelf_from_row).optional()?)
}

/// Creates (`id` 0) or updates a shelf and returns it as stored. A new shelf with position 0
/// goes last.
pub fn save(conn: &Connection, shelf: &SmartShelf) -> Result<SmartShelf> {
    let name = shelf.name.trim();
    if name.is_empty() {
        bail!("empty shelf name");
    }
    let matching = if shelf.match_all { "all" } else { "any" };
    let rules = shelf
        .rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let field = rule.field.trim();
            if field.is_empty() {
                bail!("rule {} has no field", index + 1);
            }
            Ok(Rule {
                field: field.into(),
                operator: rule.operator.trim().into(),
                value: rule.value.trim().into(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let rules = serde_json::to_string(&rules)?;
    let now = Timestamp::now().to_string();
    let id = if shelf.id == 0 {
        let position = if shelf.position == 0 {
            conn.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM smart_shelf",
                [],
                |row| row.get(0),
            )?
        } else {
            shelf.position
        };
        conn.execute(
            "INSERT INTO smart_shelf (name, match, rules_json, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![name, matching, rules, position, now],
        )?;
        conn.last_insert_rowid()
    } else {
        let changed = conn.execute(
            "UPDATE smart_shelf SET name = ?1, match = ?2, rules_json = ?3, position = ?4, updated_at = ?5
             WHERE id = ?6",
            params![name, matching, rules, shelf.position, now, shelf.id],
        )?;
        if changed == 0 {
            bail!("shelf {} not found", shelf.id);
        }
        shelf.id
    };
    match by_id(conn, id)? {
        Some(saved) => Ok(saved),
        None => bail!("shelf {id} vanished after saving"),
    }
}

/// Deletes a shelf definition. Books are unaffected: membership is computed.
pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    if conn.execute("DELETE FROM smart_shelf WHERE id = ?1", [id])? == 0 {
        bail!("shelf {id} not found");
    }
    Ok(())
}
