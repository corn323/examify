use crate::error::{AppError, AppResult};
use crate::model::{now_iso, Asset, OcrRecord};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::Path;

fn mime_type_to_extension(mime_type: &str) -> &'static str {
    match mime_type {
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/webp" => ".webp",
        "image/svg+xml" => ".svg",
        _ => ".bin",
    }
}

pub fn save_asset(
    connection: &Connection,
    assets_dir: &Path,
    file_name: &str,
    mime_type: &str,
    data: &[u8],
) -> AppResult<Asset> {
    std::fs::create_dir_all(assets_dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    let extension = Path::new(file_name)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_else(|| mime_type_to_extension(mime_type).to_string());
    let stored_name = format!("{id}{extension}");
    std::fs::write(assets_dir.join(&stored_name), data)?;
    let sha256 = hex::encode(Sha256::digest(data));
    let created_at = now_iso();
    connection.execute(
        "INSERT INTO assets (id, file_name, mime_type, byte_size, sha256, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        params![id, stored_name, mime_type, data.len() as i64, sha256, created_at],
    )?;
    Ok(Asset {
        id,
        file_name: stored_name,
        mime_type: mime_type.to_string(),
        byte_size: data.len() as i64,
        created_at,
    })
}

pub fn read_asset(
    connection: &Connection,
    assets_dir: &Path,
    asset_id: &str,
) -> AppResult<Option<(Asset, Vec<u8>)>> {
    let row = connection
        .query_row(
            "SELECT id, file_name, mime_type, byte_size, created_at FROM assets WHERE id = ?",
            [asset_id],
            |row| {
                Ok(Asset {
                    id: row.get(0)?,
                    file_name: row.get(1)?,
                    mime_type: row.get(2)?,
                    byte_size: row.get(3)?,
                    created_at: row.get(4)?,
                })
            },
        )
        .optional()?;
    let Some(asset) = row else {
        return Ok(None);
    };
    // `file_name` normally is a generated `<uuid>.<ext>`, but a restored or
    // hand-edited database must not be able to point outside the asset folder.
    let stored = Path::new(&asset.file_name);
    if stored.is_absolute()
        || stored
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Ok(None);
    }
    let file_path = assets_dir.join(stored);
    if !file_path.is_file() {
        return Ok(None);
    }
    Ok(Some((asset, std::fs::read(file_path)?)))
}

pub fn save_ocr_record(
    connection: &Connection,
    latex: &str,
    engine: &str,
    model_version: &str,
    elapsed_ms: f64,
    asset_id: Option<&str>,
) -> AppResult<OcrRecord> {
    let created_at = now_iso();
    connection.execute(
        "INSERT INTO ocr_records (asset_id, latex, engine, model_version, elapsed_ms, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        params![asset_id, latex, engine, model_version, elapsed_ms, created_at],
    )?;
    Ok(OcrRecord {
        id: connection.last_insert_rowid(),
        asset_id: asset_id.map(str::to_string),
        latex: latex.to_string(),
        engine: engine.to_string(),
        model_version: model_version.to_string(),
        elapsed_ms,
        created_at,
    })
}

pub fn list_ocr_records(connection: &Connection, limit: u32) -> AppResult<Vec<OcrRecord>> {
    let mut statement =
        connection.prepare("SELECT id, asset_id, latex, engine, model_version, elapsed_ms, created_at FROM ocr_records ORDER BY created_at DESC, id DESC LIMIT ?")?;
    let rows = statement
        .query_map([limit], |row| {
            Ok(OcrRecord {
                id: row.get(0)?,
                asset_id: row.get(1)?,
                latex: row.get(2)?,
                engine: row.get(3)?,
                model_version: row.get(4)?,
                elapsed_ms: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn ensure_asset_dir(assets_dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(assets_dir)
        .map_err(|error| AppError::new("IO_ERROR", error.to_string()))
}
