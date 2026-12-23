use crate::db;
use crate::error::{AppError, AppResult};
use crate::model::timestamp_for_file_name;
use crate::ocr::manager::OcrManager;
use crate::ocr::models::OcrModelStore;
use crate::paths::AppPaths;
use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

pub struct AppState {
    pub paths: AppPaths,
    pub db: Mutex<Option<Connection>>,
    pub ocr: OcrManager,
    pub model_store: OcrModelStore,
}

impl AppState {
    pub fn with_connection<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let guard = self
            .db
            .lock()
            .map_err(|_| AppError::handler("資料庫連線鎖定失敗"))?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| AppError::handler("資料庫已關閉"))?;
        f(connection)
    }

    pub fn take_connection(&self) -> AppResult<Connection> {
        let mut guard = self
            .db
            .lock()
            .map_err(|_| AppError::handler("資料庫連線鎖定失敗"))?;
        guard
            .take()
            .ok_or_else(|| AppError::handler("資料庫已關閉"))
    }

    pub fn put_connection(&self, connection: Connection) -> AppResult<()> {
        let mut guard = self
            .db
            .lock()
            .map_err(|_| AppError::handler("資料庫連線鎖定失敗"))?;
        if guard.is_some() {
            return Err(AppError::handler("資料庫連線仍在作用中"));
        }
        *guard = Some(connection);
        Ok(())
    }

    /// Closes the OCR worker and the database exactly once, flushing the WAL.
    /// Safe to call from several exit paths: the OCR manager and the
    /// connection slot are both empty after the first call.
    pub fn shutdown(&self) {
        self.ocr.dispose();
        if let Ok(connection) = self.take_connection() {
            if let Err(error) = db::checkpoint(&connection) {
                eprintln!("[db] WAL checkpoint before exit failed: {}", error.message);
            }
            drop(connection);
        }
    }

    /// Opens the live database without ever creating an empty replacement:
    /// a missing file is an error, not a fresh database.
    fn reopen_existing(
        &self,
        opener: &impl Fn(&Path) -> AppResult<Connection>,
    ) -> AppResult<Connection> {
        if !self.paths.database_file.is_file() {
            return Err(AppError::handler(format!(
                "資料庫檔案不存在，未建立新資料庫：{}。可救援副本保留在同一資料夾與備份資料夾中。",
                self.paths.database_file.display()
            )));
        }
        let connection = opener(&self.paths.database_file)?;
        db::verify_database(&connection)?;
        Ok(connection)
    }

    /// Restores a backup file over the live database. On any failure the
    /// original database is put back and reopened, so the app never stays in
    /// a half-restored state.
    pub fn restore_database(&self, backup_path: &Path) -> AppResult<()> {
        self.restore_database_with(backup_path, db::open_existing_database, || self.ocr.reset())
    }

    pub fn restore_database_with(
        &self,
        backup_path: &Path,
        opener: impl Fn(&Path) -> AppResult<Connection>,
        reset_ocr: impl FnOnce() -> AppResult<()>,
    ) -> AppResult<()> {
        // Reject unusable backups before any live state is closed.
        db::validate_backup_database(backup_path)?;

        std::fs::create_dir_all(&self.paths.backups_dir)?;
        let safety_backup = self
            .paths
            .backups_dir
            .join(format!("pre-restore-{}.db", timestamp_for_file_name()));
        self.with_connection(db::checkpoint)?;
        self.with_connection(|connection| db::backup_database(connection, &safety_backup))?;

        let staged = db::stage_database_for_restore(&self.paths.database_file, backup_path)?;

        // Release the OCR inference session before the swap. `reset` keeps the
        // manager usable, unlike `dispose`, so a failed restore can still use
        // OCR afterwards. If the release cannot be confirmed, stop before the
        // live database or its files are touched.
        if let Err(error) = reset_ocr() {
            let _ = std::fs::remove_file(&staged);
            return Err(error);
        }
        let connection = match self.take_connection() {
            Ok(connection) => connection,
            Err(error) => {
                let _ = std::fs::remove_file(&staged);
                return Err(error);
            }
        };
        drop(connection);

        let open_verified = |path: &Path| -> AppResult<Connection> {
            let connection = opener(path)?;
            db::verify_database(&connection)?;
            Ok(connection)
        };

        let previous = match db::swap_database(&self.paths.database_file, &staged) {
            Ok(previous) => previous,
            Err(error) => {
                // The swap either put the original back itself or left it
                // next to the journal; recover before reopening anything.
                let recovery = db::recover_interrupted_restore(&self.paths.database_file).err();
                return match self.reopen_existing(&opener) {
                    Ok(connection) => {
                        let _ = self.put_connection(connection);
                        Err(error)
                    }
                    Err(reopen_error) => Err(AppError::handler(format!(
                        "還原失敗且無法重新開啟資料庫（{}；{}；{}）。安全備份：{}",
                        error.message,
                        recovery
                            .map(|error| error.message)
                            .unwrap_or_else(|| "已嘗試恢復".into()),
                        reopen_error.message,
                        safety_backup.display()
                    ))),
                };
            }
        };

        match open_verified(&self.paths.database_file) {
            Ok(connection) => {
                self.put_connection(connection)?;
                db::finish_restore(&self.paths.database_file, &previous);
                Ok(())
            }
            Err(error) => match db::rollback_database(&self.paths.database_file, &previous) {
                Ok(()) => match self.reopen_existing(&opener) {
                    Ok(connection) => {
                        let _ = self.put_connection(connection);
                        Err(error)
                    }
                    Err(reopen_error) => Err(AppError::handler(format!(
                        "還原失敗且無法重新開啟原始資料庫（{}；{}）。安全備份：{}",
                        error.message,
                        reopen_error.message,
                        safety_backup.display()
                    ))),
                },
                Err(rollback_error) => Err(AppError::handler(format!(
                    "還原失敗且無法復原原始資料庫（{}；{}）。原始資料庫與安全備份均已保留：{}；{}",
                    error.message,
                    rollback_error.message,
                    previous.display(),
                    safety_backup.display()
                ))),
            },
        }
    }
}
