use crate::error::AppResult;
use crate::model::{now_iso, Subject, Tag, TaxonomyList};
use rusqlite::{params, Connection};

pub fn list(connection: &Connection) -> AppResult<TaxonomyList> {
    let mut statement = connection.prepare("SELECT id, name FROM subjects ORDER BY name")?;
    let subjects = statement
        .query_map([], |row| {
            Ok(Subject {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut statement = connection.prepare("SELECT id, name FROM tags ORDER BY name")?;
    let tags = statement
        .query_map([], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(TaxonomyList { subjects, tags })
}

pub fn create_subject(connection: &Connection, name: &str) -> AppResult<Subject> {
    let name = name.trim();
    connection.execute(
        "INSERT INTO subjects (name, created_at) VALUES (?, ?)",
        params![name, now_iso()],
    )?;
    Ok(Subject {
        id: connection.last_insert_rowid(),
        name: name.to_string(),
    })
}

pub fn rename_subject(connection: &Connection, id: i64, name: &str) -> AppResult<Subject> {
    let name = name.trim();
    connection.execute(
        "UPDATE subjects SET name = ? WHERE id = ?",
        params![name, id],
    )?;
    Ok(Subject {
        id,
        name: name.to_string(),
    })
}

pub fn delete_subject(connection: &Connection, id: i64) -> AppResult<()> {
    connection.execute("DELETE FROM subjects WHERE id = ?", [id])?;
    Ok(())
}

pub fn create_tag(connection: &Connection, name: &str) -> AppResult<Tag> {
    let name = name.trim();
    connection.execute(
        "INSERT INTO tags (name, created_at) VALUES (?, ?)",
        params![name, now_iso()],
    )?;
    Ok(Tag {
        id: connection.last_insert_rowid(),
        name: name.to_string(),
    })
}

pub fn rename_tag(connection: &Connection, id: i64, name: &str) -> AppResult<Tag> {
    let name = name.trim();
    connection.execute("UPDATE tags SET name = ? WHERE id = ?", params![name, id])?;
    Ok(Tag {
        id,
        name: name.to_string(),
    })
}

pub fn delete_tag(connection: &Connection, id: i64) -> AppResult<()> {
    connection.execute("DELETE FROM tags WHERE id = ?", [id])?;
    Ok(())
}
