use crate::error::AppResult;
use rusqlite::{params, Connection, OptionalExtension};

pub fn get(connection: &Connection, key: &str) -> AppResult<Option<String>> {
    let value = connection
        .query_row("SELECT value FROM settings WHERE key = ?", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value)
}

pub fn set(connection: &Connection, key: &str, value: &str) -> AppResult<()> {
    connection.execute(
        "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn set_json(
    connection: &Connection,
    key: &str,
    value: &impl serde::Serialize,
) -> AppResult<()> {
    set(connection, key, &serde_json::to_string(value)?)
}
