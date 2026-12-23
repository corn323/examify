pub mod assets;
pub mod exams;
pub mod legacy;
pub mod migrations;
pub mod questions;
pub mod settings;
pub mod taxonomy;

use crate::error::{AppError, AppResult};
use crate::model::timestamp_for_file_name;
use rusqlite::{Connection, OpenFlags};
use std::cell::Cell;
use std::path::{Path, PathBuf};

thread_local! {
    static TRANSACTION_DEPTH: Cell<u32> = const { Cell::new(0) };
}

fn configure_connection(connection: &Connection, file_path: &Path) -> AppResult<()> {
    connection.execute_batch("PRAGMA journal_mode = WAL")?;
    connection.execute_batch("PRAGMA foreign_keys = ON")?;
    run_migrations(connection, file_path)?;
    Ok(())
}

/// Opens or creates a database. Only for a brand-new install or tests: it
/// creates an empty file when none exists, so it must never be used to reopen
/// a database that is expected to already hold the user's data.
pub fn open_database(file_path: &Path) -> AppResult<Connection> {
    if let Some(parent) = file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let connection = Connection::open(file_path)?;
    configure_connection(&connection, file_path)?;
    Ok(connection)
}

/// Opens a database that must already exist. Unlike [`open_database`] this
/// never creates an empty file, so a lost or half-restored database is
/// reported instead of silently replaced.
pub fn open_existing_database(file_path: &Path) -> AppResult<Connection> {
    if !file_path.is_file() {
        return Err(AppError::handler(format!(
            "資料庫檔案不存在，未建立新資料庫：{}",
            file_path.display()
        )));
    }
    let connection = Connection::open_with_flags(
        file_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure_connection(&connection, file_path)?;
    Ok(connection)
}

/// Startup entry point: first recovers an interrupted restore (or a leftover
/// pre-restore copy), and only creates a fresh database when there is nothing
/// left to recover.
pub fn open_application_database(file_path: &Path) -> AppResult<Connection> {
    recover_interrupted_restore(file_path)?;
    if file_path.is_file() {
        return open_existing_database(file_path);
    }
    if let Some(backup) = newest_restore_safety_backup(file_path) {
        eprintln!(
            "[db] no live database; restoring the newest pre-restore backup {}",
            backup.display()
        );
        let staged = stage_database_for_restore(file_path, &backup)?;
        if let Err(error) = std::fs::rename(&staged, file_path) {
            let _ = std::fs::remove_file(&staged);
            return Err(error.into());
        }
        return open_existing_database(file_path);
    }
    open_database(file_path)
}

pub fn checkpoint(connection: &Connection) -> AppResult<()> {
    connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    Ok(())
}

/// Consistent snapshot of the live database using SQLite's own `VACUUM INTO`.
/// Unlike copying the main `.db` file, this includes transactions that are
/// committed but still only present in the WAL, and it never tears a write.
pub fn backup_database(connection: &Connection, target: &Path) -> AppResult<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup.db".into());
    let temporary = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    connection.execute("VACUUM INTO ?1", [temporary.to_string_lossy().into_owned()])?;
    if target.exists() {
        std::fs::remove_file(target)?;
    }
    std::fs::rename(&temporary, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

fn current_version(connection: &Connection) -> AppResult<u32> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    Ok(version)
}

fn run_migrations(connection: &Connection, file_path: &Path) -> AppResult<()> {
    let from = current_version(connection)?;
    if from >= migrations::SCHEMA_VERSION {
        return Ok(());
    }

    if from > 0 && file_path.exists() {
        let backup_dir = file_path
            .parent()
            .map(|parent| parent.join("backups"))
            .unwrap_or_default();
        std::fs::create_dir_all(&backup_dir)?;
        let backup = backup_dir.join(format!(
            "quiz-pre-migration-v{from}-{}.db",
            timestamp_for_file_name()
        ));
        backup_database(connection, &backup)?;
    }

    for migration in migrations::MIGRATIONS {
        if migration.version <= from {
            continue;
        }
        transaction(connection, || {
            connection.execute_batch(migration.sql)?;
            connection.execute_batch(&format!("PRAGMA user_version = {}", migration.version))?;
            Ok(())
        })?;
    }
    Ok(())
}

/// Runs `f` inside a transaction. Nested calls use SAVEPOINTs, mirroring the
/// depth tracking of the former TypeScript helper.
pub fn transaction<T>(connection: &Connection, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
    let depth = TRANSACTION_DEPTH.with(Cell::get);
    if depth > 0 {
        let name = format!("quiz_sp_{depth}");
        connection.execute_batch(&format!("SAVEPOINT {name}"))?;
        TRANSACTION_DEPTH.with(|cell| cell.set(depth + 1));
        let result = f();
        match &result {
            Ok(_) => connection.execute_batch(&format!("RELEASE {name}"))?,
            Err(_) => connection.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"))?,
        }
        TRANSACTION_DEPTH.with(|cell| cell.set(depth));
        result
    } else {
        connection.execute_batch("BEGIN IMMEDIATE")?;
        TRANSACTION_DEPTH.with(|cell| cell.set(1));
        let result = f();
        match &result {
            Ok(_) => connection.execute_batch("COMMIT")?,
            Err(_) => connection.execute_batch("ROLLBACK")?,
        }
        TRANSACTION_DEPTH.with(|cell| cell.set(0));
        result
    }
}

/// Tables (and the columns the app relies on) that every restorable Examify Studio
/// database must contain. The list spans the oldest supported schema (v1) up
/// to the current one so an older backup is accepted and migrated on reopen.
pub const REQUIRED_SCHEMA: &[(&str, &[&str])] = &[
    (
        "questions",
        &[
            "id",
            "legacy_id",
            "type",
            "stem",
            "options",
            "answer",
            "explanation",
            "subject_id",
            "search_text",
            "created_at",
            "updated_at",
        ],
    ),
    ("question_tags", &["question_id", "tag_id"]),
    ("subjects", &["id", "name"]),
    ("tags", &["id", "name"]),
    (
        "exams",
        &["id", "title", "template_id", "settings", "created_at"],
    ),
    ("exam_items", &["id", "exam_id", "order_index", "snapshot"]),
    ("exam_templates", &["id", "name", "settings", "is_default"]),
    ("assets", &["id", "file_name", "mime_type", "byte_size"]),
    ("ocr_records", &["id", "latex", "engine", "elapsed_ms"]),
    ("settings", &["key", "value"]),
];

fn sidecar_path(database_file: &Path, suffix: &str) -> PathBuf {
    let mut name = database_file.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// File operations used while a restore swaps databases. Tests inject a
/// failing implementation to exercise the rollback paths that are hard to hit
/// with a real filesystem.
pub trait FileOps {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
    fn remove_file(&self, path: &Path) -> std::io::Result<()>;
    fn exists(&self, path: &Path) -> bool;
}

pub struct RealFileOps;

impl FileOps for RealFileOps {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

fn remove_sidecars(database_file: &Path, ops: &dyn FileOps) -> AppResult<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = sidecar_path(database_file, suffix);
        if ops.exists(&sidecar) {
            ops.remove_file(&sidecar)?;
        }
    }
    Ok(())
}

/// Integrity, schema version and required table/column checks for a database
/// that is about to replace the live one. Runs against the actual file
/// contents, never the file name or size.
pub fn verify_database(connection: &Connection) -> AppResult<()> {
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(AppError::handler(format!(
            "資料庫已損壞（integrity_check：{integrity}）"
        )));
    }
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 0 || version > migrations::SCHEMA_VERSION {
        return Err(AppError::handler(format!(
            "資料庫 schema 版本不受支援（v{version}，目前支援 v1 至 v{}）",
            migrations::SCHEMA_VERSION
        )));
    }
    for (table, required_columns) in REQUIRED_SCHEMA {
        let exists: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )?;
        if exists == 0 {
            return Err(AppError::handler(format!("資料庫缺少必要資料表：{table}")));
        }
        let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
        let columns: Vec<String> = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        for column in *required_columns {
            if !columns.iter().any(|name| name == column) {
                return Err(AppError::handler(format!(
                    "資料庫的 {table} 缺少必要欄位：{column}"
                )));
            }
        }
    }
    Ok(())
}

/// Validates a user-selected backup before the live database is touched.
pub fn validate_backup_database(backup: &Path) -> AppResult<()> {
    if !backup.is_file() {
        return Err(AppError::handler("找不到備份檔案"));
    }
    if !sqlite_header_is_valid(backup) {
        return Err(AppError::handler("選擇的檔案不是有效的 SQLite 資料庫"));
    }
    let connection = Connection::open_with_flags(
        backup,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| AppError::handler(format!("無法開啟備份資料庫：{error}")))?;
    verify_database(&connection)
}

/// Copies a validated backup next to the live database and verifies the copy
/// opens and passes the same checks. Nothing is replaced yet.
pub fn stage_database_for_restore(database_file: &Path, backup: &Path) -> AppResult<PathBuf> {
    validate_backup_database(backup)?;
    if let (Ok(source), Ok(target)) = (backup.canonicalize(), database_file.canonicalize()) {
        if source == target {
            return Err(AppError::handler("不可選擇目前使用中的資料庫"));
        }
    }
    let parent = database_file.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = database_file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "quiz_generator.db".into());
    let staged = parent.join(format!(".{file_name}.{}.restore", uuid::Uuid::new_v4()));
    if let Err(error) = std::fs::copy(backup, &staged) {
        let _ = std::fs::remove_file(&staged);
        return Err(error.into());
    }
    let verification = (|| -> AppResult<()> {
        let connection = Connection::open_with_flags(
            &staged,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        verify_database(&connection)
    })();
    if let Err(error) = verification {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(staged)
}

/// Records an in-flight swap so a crash between the file operations can be
/// recovered on the next start instead of initializing an empty database.
#[derive(serde::Serialize, serde::Deserialize)]
struct RestoreJournal {
    database: PathBuf,
    previous: PathBuf,
    staged: PathBuf,
}

fn journal_path(database_file: &Path) -> PathBuf {
    sidecar_path(database_file, ".restore-journal")
}

fn write_journal(database_file: &Path, journal: &RestoreJournal) -> AppResult<()> {
    let path = journal_path(database_file);
    let temporary = sidecar_path(database_file, ".restore-journal.tmp");
    let contents = serde_json::to_vec(journal)?;
    std::fs::write(&temporary, contents)?;
    std::fs::rename(&temporary, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

fn read_journal(database_file: &Path) -> Option<RestoreJournal> {
    let path = journal_path(database_file);
    let text = std::fs::read(&path).ok()?;
    match serde_json::from_slice::<RestoreJournal>(&text) {
        Ok(journal) => Some(journal),
        Err(error) => {
            // A torn journal is only possible before the live file was moved,
            // so it is safe to discard.
            eprintln!("[db] discarding unreadable restore journal: {error}");
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

fn remove_journal(database_file: &Path) -> AppResult<()> {
    let path = journal_path(database_file);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

fn newest_file_with(
    directory: &Path,
    predicate: impl Fn(&std::ffi::OsStr) -> bool,
) -> Option<PathBuf> {
    let entries = std::fs::read_dir(directory).ok()?;
    entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| predicate(&entry.file_name()) && entry.path().is_file())
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

fn newest_previous_database(database_file: &Path) -> Option<PathBuf> {
    let parent = database_file.parent()?;
    let file_name = database_file.file_name()?;
    let prefix = format!(".{}.", file_name.to_string_lossy());
    newest_file_with(parent, |name| {
        let name = name.to_string_lossy();
        name.starts_with(&prefix) && name.ends_with(".previous")
    })
}

fn newest_restore_safety_backup(database_file: &Path) -> Option<PathBuf> {
    let backups = database_file.parent()?.join("backups");
    newest_file_with(&backups, |name| {
        let name = name.to_string_lossy();
        name.starts_with("pre-restore-") && name.ends_with(".db")
    })
}

/// Recovers from a restore that was interrupted (crash, kill, failed rollback):
/// the journal and any leftover pre-restore copy are checked before a database
/// is opened. Never creates an empty database.
pub fn recover_interrupted_restore(database_file: &Path) -> AppResult<()> {
    if let Some(journal) = read_journal(database_file) {
        if database_file.is_file() {
            // The live file exists. If it does not verify but the original
            // copy does, the original wins.
            if journal.previous.is_file() && verify_file(database_file).is_err() {
                let broken = sidecar_path(
                    database_file,
                    &format!(".failed-restore-{}", uuid::Uuid::new_v4()),
                );
                if let Err(error) = std::fs::rename(database_file, &broken) {
                    return Err(AppError::handler(format!(
                        "無法保留損壞的資料庫（{error}），原始資料庫仍保留於 {}",
                        journal.previous.display()
                    )));
                }
                std::fs::rename(&journal.previous, database_file)?;
            }
        } else if journal.previous.is_file() {
            std::fs::rename(&journal.previous, database_file)?;
        } else if journal.staged.is_file() {
            std::fs::rename(&journal.staged, database_file)?;
        } else {
            return Err(AppError::handler(format!(
                "上次的資料庫還原未完成，且找不到可恢復的副本（{}）。請從備份資料夾還原。",
                database_file.display()
            )));
        }
        if journal.previous.is_file() {
            // Keep the pre-restore copy as a backup instead of deleting it.
            let backups = database_file
                .parent()
                .map(|parent| parent.join("backups"))
                .unwrap_or_default();
            std::fs::create_dir_all(&backups)?;
            let target = backups.join(format!(
                "pre-restore-recovered-{}.db",
                timestamp_for_file_name()
            ));
            if let Err(error) = std::fs::rename(&journal.previous, &target) {
                eprintln!(
                    "[db] keeping pre-restore copy {} ({error})",
                    journal.previous.display()
                );
            }
        }
        remove_journal(database_file)?;
        return Ok(());
    }

    if !database_file.is_file() {
        if let Some(previous) = newest_previous_database(database_file) {
            eprintln!(
                "[db] recovering {} from {}",
                database_file.display(),
                previous.display()
            );
            std::fs::rename(&previous, database_file)?;
        }
    }
    Ok(())
}

fn verify_file(database_file: &Path) -> AppResult<()> {
    // Read-write on purpose: a WAL database cannot always be opened
    // read-only without its `-shm` file, and this runs at startup when no
    // other connection exists.
    let connection = Connection::open_with_flags(
        database_file,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    verify_database(&connection)
}

/// Moves the live database aside and installs the staged one in its place.
///
/// The caller must have closed every connection to `database_file` first:
/// SQLite keeps the file (and its `-wal`/`-shm` sidecars) open, and on Windows
/// an open handle makes the rename fail. The live file is renamed instead of
/// deleted, and a journal records the swap, so a failed or interrupted swap
/// can always put it back.
pub fn swap_database(database_file: &Path, staged: &Path) -> AppResult<PathBuf> {
    swap_database_with(database_file, staged, &RealFileOps)
}

pub fn swap_database_with(
    database_file: &Path,
    staged: &Path,
    ops: &dyn FileOps,
) -> AppResult<PathBuf> {
    if !staged.is_file() {
        return Err(AppError::handler("找不到暫存還原資料庫"));
    }
    let parent = database_file.parent().unwrap_or_else(|| Path::new("."));
    let file_name = database_file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "quiz_generator.db".into());
    let previous = parent.join(format!(".{file_name}.{}.previous", uuid::Uuid::new_v4()));
    remove_sidecars(database_file, ops)?;
    let had_database = ops.exists(database_file);
    write_journal(
        database_file,
        &RestoreJournal {
            database: database_file.to_path_buf(),
            previous: previous.clone(),
            staged: staged.to_path_buf(),
        },
    )?;
    if had_database {
        if let Err(error) = ops.rename(database_file, &previous) {
            let _ = remove_journal(database_file);
            return Err(error.into());
        }
    }
    match ops.rename(staged, database_file) {
        Ok(()) => Ok(previous),
        Err(error) => {
            if !had_database {
                let _ = remove_journal(database_file);
                return Err(error.into());
            }
            match ops.rename(&previous, database_file) {
                Ok(()) => {
                    let _ = remove_journal(database_file);
                    Err(error.into())
                }
                Err(rollback_error) => Err(AppError::handler(format!(
                    "無法安裝還原資料庫（{error}），且無法復原原始資料庫（{rollback_error}）。\
                     原始資料庫保留於 {}，下次啟動會自動恢復。",
                    previous.display()
                ))),
            }
        }
    }
}

/// Puts the pre-restore database back after a failed reopen or verification.
pub fn rollback_database(database_file: &Path, previous: &Path) -> AppResult<()> {
    rollback_database_with(database_file, previous, &RealFileOps)
}

pub fn rollback_database_with(
    database_file: &Path,
    previous: &Path,
    ops: &dyn FileOps,
) -> AppResult<()> {
    if !ops.exists(previous) {
        return Err(AppError::handler("找不到原始資料庫備份"));
    }
    remove_sidecars(database_file, ops)?;
    let discarded = if ops.exists(database_file) {
        let path = sidecar_path(
            database_file,
            &format!(".failed-restore-{}", uuid::Uuid::new_v4()),
        );
        ops.rename(database_file, &path)?;
        Some(path)
    } else {
        None
    };
    match ops.rename(previous, database_file) {
        Ok(()) => {
            if let Some(path) = discarded {
                let _ = ops.remove_file(&path);
            }
            let _ = remove_journal(database_file);
            Ok(())
        }
        Err(error) => {
            if let Some(path) = &discarded {
                let _ = ops.rename(path, database_file);
            }
            Err(AppError::handler(format!(
                "無法復原原始資料庫（{error}）。原始資料庫仍保留於 {}。",
                previous.display()
            )))
        }
    }
}

/// Completes a successful restore: the live database has been reopened and
/// verified, so the pre-restore copy and the journal can go.
pub fn finish_restore(database_file: &Path, previous: &Path) {
    let _ = std::fs::remove_file(previous);
    let _ = remove_journal(database_file);
}

/// Replaces the live database file with a previously created backup.
///
/// The caller must close every connection to `database_file` first. The backup
/// is validated, copied to a temporary file next to the database and renamed
/// into place, so an interrupted copy never leaves a half-written database
/// behind and a rejected backup never touches the live file.
pub fn replace_database_with_backup(database_file: &Path, backup: &Path) -> AppResult<()> {
    let staged = stage_database_for_restore(database_file, backup)?;
    let previous = match swap_database(database_file, &staged) {
        Ok(previous) => previous,
        Err(error) => {
            let _ = recover_interrupted_restore(database_file);
            return Err(error);
        }
    };
    let verified = (|| -> AppResult<()> {
        let connection = open_existing_database(database_file)?;
        verify_database(&connection)
    })();
    match verified {
        Ok(()) => {
            finish_restore(database_file, &previous);
            Ok(())
        }
        Err(error) => match rollback_database(database_file, &previous) {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(AppError::handler(format!(
                "{}；且無法復原原始資料庫：{}",
                error.message, rollback_error.message
            ))),
        },
    }
}

pub fn sqlite_header_is_valid(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    header.starts_with(b"SQLite format 3")
}

pub fn ensure_positive_id(id: i64) -> AppResult<i64> {
    if id <= 0 {
        return Err(AppError::invalid_input("id: 必須是正整數"));
    }
    Ok(id)
}
