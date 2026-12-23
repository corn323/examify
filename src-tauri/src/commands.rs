use crate::db::{
    assets, backup_database, exams, legacy, questions, settings as settings_db, taxonomy,
    transaction,
};
use crate::error::{AppError, AppResult};
use crate::model::{self, BackupInfo, LegacyStatus, OcrModelInfo};
use crate::ocr::preprocess::RgbaImage;
use crate::paths::find_old_question_databases;
use crate::state::AppState;
use crate::validation;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;

fn ok_value(data: Value) -> Value {
    json!({ "ok": true, "data": data })
}

fn fail_value(error: &AppError) -> Value {
    json!({ "ok": false, "error": error })
}

#[tauri::command(async)]
pub fn api_invoke(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: String,
    payload: Option<Value>,
) -> Value {
    let payload = payload.unwrap_or(Value::Null);
    match dispatch(&app, &state, &channel, &payload) {
        Ok(data) => ok_value(data),
        Err(error) => {
            eprintln!("[ipc] {channel} failed: {error}");
            fail_value(&error)
        }
    }
}

/// OCR pixels arrive as a raw binary IPC body instead of base64 inside JSON,
/// which avoids the extra copy and the ~33% encoding overhead for large images.
#[tauri::command(async)]
pub fn ocr_recognize_raw(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Value {
    let outcome = (|| -> AppResult<Value> {
        let headers = request.headers();
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let task_id = header("x-task-id").ok_or_else(|| AppError::invalid_input("taskId: 缺少"))?;
        validation::validate_ocr_task_id(&task_id)?;
        let width: usize = header("x-width")
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| AppError::invalid_input("width: 必須是整數"))?;
        let height: usize = header("x-height")
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| AppError::invalid_input("height: 必須是整數"))?;
        let tauri::ipc::InvokeBody::Raw(pixels) = request.body() else {
            return Err(AppError::invalid_input("pixels: 必須是二進位資料"));
        };
        validation::validate_ocr_pixels(width, height, pixels)?;
        let result = state.ocr.recognize(
            &task_id,
            RgbaImage {
                data: pixels.clone(),
                width,
                height,
            },
        )?;
        Ok(json!(result))
    })();
    match outcome {
        Ok(data) => ok_value(data),
        Err(error) => {
            eprintln!("[ipc] ocr_recognize_raw failed: {error}");
            fail_value(&error)
        }
    }
}

#[tauri::command]
pub fn smoke_report(app: AppHandle, message: String) {
    crate::smoke::report(&app, &message);
}

#[tauri::command]
pub fn open_external_url(app: AppHandle, url: String) -> Result<(), String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("只允許開啟 http/https 網址".into());
    }
    if trimmed
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err("網址包含不合法字元".into());
    }
    app.opener()
        .open_url(trimmed.to_string(), None::<String>)
        .map_err(|error| error.to_string())
}

fn main_window(app: &AppHandle) -> AppResult<tauri::WebviewWindow> {
    app.get_webview_window("main")
        .ok_or_else(|| AppError::handler("找不到主視窗"))
}

fn window_error(error: tauri::Error) -> AppError {
    AppError::handler(format!("視窗操作失敗：{error}"))
}

fn path_from_dialog(value: FilePath) -> Option<PathBuf> {
    match value {
        FilePath::Path(path) => Some(path),
        FilePath::Url(url) => url.to_file_path().ok(),
    }
}

fn pick_file(app: &AppHandle, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    let mut dialog = app.dialog().file();
    for (name, extensions) in filters {
        let concrete: Vec<&str> = extensions
            .iter()
            .copied()
            .filter(|extension| *extension != "*")
            .collect();
        if concrete.is_empty() {
            continue;
        }
        dialog = dialog.add_filter(*name, &concrete);
    }
    dialog.blocking_pick_file().and_then(path_from_dialog)
}

fn pick_folder(app: &AppHandle) -> Option<PathBuf> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .and_then(path_from_dialog)
}

fn save_dialog(
    app: &AppHandle,
    default_name: &str,
    directory: Option<&Path>,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    let mut dialog = app.dialog().file().set_file_name(default_name);
    if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
    }
    for (name, extensions) in filters {
        dialog = dialog.add_filter(*name, extensions);
    }
    dialog.blocking_save_file().and_then(path_from_dialog)
}

fn mime_from_extension(path: &Path) -> &'static str {
    match path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("pdf") => "application/pdf",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn read_file_payload(path: &Path) -> AppResult<Value> {
    let data = std::fs::read(path)?;
    Ok(json!({
        "name": path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        "mimeType": mime_from_extension(path),
        "data": validation::encode_bytes(&data),
    }))
}

fn legacy_candidates(state: &AppState) -> Vec<PathBuf> {
    let mut candidates = vec![state.paths.user_data.join("questions.db")];
    candidates.extend(find_old_question_databases(&state.paths.search_roots));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(directory) = exe.parent() {
            candidates.push(directory.join("questions.db"));
            candidates.push(directory.join("server").join("questions.db"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("questions.db"));
    }
    candidates
}

fn legacy_status(state: &AppState) -> AppResult<LegacyStatus> {
    let candidates = legacy_candidates(state);
    let found = legacy::find_legacy_database(&candidates);
    let migrated_at =
        state.with_connection(|connection| settings_db::get(connection, "legacy_migrated_at"))?;
    Ok(LegacyStatus {
        found_path: found.map(|path| path.to_string_lossy().into_owned()),
        migrated_at,
        candidates: candidates
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
    })
}

fn platform_string() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

fn app_info(app: &AppHandle, state: &AppState) -> Value {
    json!({
        "name": "Examify Studio",
        "version": app.package_info().version.to_string(),
        "platform": platform_string(),
        "databasePath": state.paths.database_file.to_string_lossy(),
        "userDataPath": state.paths.user_data.to_string_lossy(),
        "tauri": tauri::VERSION,
        "rust": option_str(option_env!("BUILD_RUSTC_VERSION")),
        "webview": tauri::webview_version().unwrap_or_default(),
    })
}

fn option_str(value: Option<&str>) -> &str {
    value.unwrap_or("")
}

fn dispatch(app: &AppHandle, state: &AppState, channel: &str, payload: &Value) -> AppResult<Value> {
    match channel {
        "app:info" => Ok(app_info(app, state)),
        "app:open-data-folder" => {
            app.opener()
                .open_path(
                    state.paths.user_data.to_string_lossy().into_owned(),
                    None::<String>,
                )
                .map_err(|error| AppError::handler(error.to_string()))?;
            Ok(Value::Null)
        }
        "app:relaunch" => {
            crate::restart_app(app)?;
            Ok(Value::Null)
        }

        "window:minimize" => {
            main_window(app)?.minimize().map_err(window_error)?;
            Ok(Value::Null)
        }
        "window:toggle-maximize" => {
            let window = main_window(app)?;
            let maximized = window.is_maximized().map_err(window_error)?;
            if maximized {
                window.unmaximize().map_err(window_error)?;
            } else {
                window.maximize().map_err(window_error)?;
            }
            // Window managers apply the request asynchronously, so report the
            // requested state instead of an immediately queried (stale) one.
            Ok(json!(!maximized))
        }
        "window:is-maximized" => Ok(json!(main_window(app)?
            .is_maximized()
            .map_err(window_error)?)),
        "window:close" => {
            main_window(app)?.close().map_err(window_error)?;
            Ok(Value::Null)
        }

        "questions:list" => {
            let filter = validation::validate_question_list_filter(payload)?;
            state.with_connection(|connection| Ok(json!(questions::list(connection, &filter)?)))
        }
        "questions:get" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| Ok(json!(questions::get(connection, id)?)))
        }
        "questions:create" => {
            let input = validation::validate_question_input(payload)?;
            state.with_connection(|connection| {
                Ok(json!(questions::create(connection, &input, None)?))
            })
        }
        "questions:update" => {
            let map = payload
                .as_object()
                .ok_or_else(|| AppError::invalid_input("input: 必須是物件"))?;
            let id = validation::require_id(&json!({ "id": map.get("id") }))?;
            let data = map
                .get("data")
                .ok_or_else(|| AppError::invalid_input("data: 缺少題目資料"))?;
            let input = validation::validate_question_input(data)?;
            state
                .with_connection(|connection| Ok(json!(questions::update(connection, id, &input)?)))
        }
        "questions:delete" => {
            let ids = validation::require_ids(payload)?;
            state.with_connection(|connection| {
                Ok(json!({ "deleted": questions::delete(connection, &ids)? }))
            })
        }
        "questions:stats" => state.with_connection(questions::stats),
        "questions:export-all" => {
            state.with_connection(|connection| Ok(json!(questions::all(connection)?)))
        }
        "questions:import" => {
            let items = validation::require_question_import(payload)?;
            state.with_connection(|connection| {
                transaction(connection, || {
                    let mut imported = 0;
                    for question in &items {
                        questions::create(connection, question, None)?;
                        imported += 1;
                    }
                    Ok(json!({ "imported": imported }))
                })
            })
        }

        "taxonomy:list" => {
            state.with_connection(|connection| Ok(json!(taxonomy::list(connection)?)))
        }
        "taxonomy:create-subject" => {
            let name = validation::require_name(payload, 200)?;
            state.with_connection(|connection| {
                Ok(json!(taxonomy::create_subject(connection, &name)?))
            })
        }
        "taxonomy:rename-subject" => {
            let (id, name) = validation::require_id_and_name(payload, 200)?;
            state.with_connection(|connection| {
                Ok(json!(taxonomy::rename_subject(connection, id, &name)?))
            })
        }
        "taxonomy:delete-subject" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| taxonomy::delete_subject(connection, id))?;
            Ok(Value::Null)
        }
        "taxonomy:create-tag" => {
            let name = validation::require_name(payload, 100)?;
            state.with_connection(|connection| Ok(json!(taxonomy::create_tag(connection, &name)?)))
        }
        "taxonomy:rename-tag" => {
            let (id, name) = validation::require_id_and_name(payload, 100)?;
            state.with_connection(|connection| {
                Ok(json!(taxonomy::rename_tag(connection, id, &name)?))
            })
        }
        "taxonomy:delete-tag" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| taxonomy::delete_tag(connection, id))?;
            Ok(Value::Null)
        }

        "exams:list" => {
            state.with_connection(|connection| Ok(json!(exams::list_exams(connection)?)))
        }
        "exams:get" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| Ok(json!(exams::get_exam(connection, id)?)))
        }
        "exams:create" => {
            let input = validation::validate_exam_input(payload)?;
            state.with_connection(|connection| Ok(json!(exams::create_exam(connection, &input)?)))
        }
        "exams:update" => {
            let map = payload
                .as_object()
                .ok_or_else(|| AppError::invalid_input("input: 必須是物件"))?;
            let id = validation::require_id(&json!({ "id": map.get("id") }))?;
            let data = map
                .get("data")
                .ok_or_else(|| AppError::invalid_input("data: 缺少考卷資料"))?;
            let input = validation::validate_exam_input(data)?;
            state.with_connection(|connection| {
                Ok(json!(exams::update_exam(connection, id, &input)?))
            })
        }
        "exams:delete" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| exams::delete_exam(connection, id))?;
            Ok(Value::Null)
        }
        "exams:duplicate" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| Ok(json!(exams::duplicate_exam(connection, id)?)))
        }

        "templates:list" => {
            state.with_connection(|connection| Ok(json!(exams::list_templates(connection)?)))
        }
        "templates:create" => {
            let input = validation::validate_template_input(payload)?;
            state.with_connection(|connection| {
                Ok(json!(exams::create_template(connection, &input)?))
            })
        }
        "templates:update" => {
            let map = payload
                .as_object()
                .ok_or_else(|| AppError::invalid_input("input: 必須是物件"))?;
            let id = validation::require_id(&json!({ "id": map.get("id") }))?;
            let data = map
                .get("data")
                .ok_or_else(|| AppError::invalid_input("data: 缺少範本資料"))?;
            let input = validation::validate_template_input(data)?;
            state.with_connection(|connection| {
                Ok(json!(exams::update_template(connection, id, &input)?))
            })
        }
        "templates:duplicate" => {
            let id = validation::require_id(payload)?;
            state
                .with_connection(|connection| Ok(json!(exams::duplicate_template(connection, id)?)))
        }
        "templates:delete" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| exams::delete_template(connection, id))?;
            Ok(Value::Null)
        }
        "templates:set-default" => {
            let id = validation::require_id(payload)?;
            state.with_connection(|connection| exams::set_default_template(connection, id))?;
            Ok(Value::Null)
        }

        "settings:get" => {
            let key = validation::require_key(payload, 200)?;
            state.with_connection(|connection| Ok(json!(settings_db::get(connection, &key)?)))
        }
        "settings:set" => {
            let (key, value) = validation::require_settings_pair(payload)?;
            state.with_connection(|connection| settings_db::set(connection, &key, &value))?;
            Ok(Value::Null)
        }

        "files:open-image" => open_file_channel(
            app,
            &[("圖片", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])],
        ),
        "files:open-pdf" => open_file_channel(app, &[("PDF", &["pdf"])]),
        "files:open-json" => open_file_channel(app, &[("JSON", &["json"])]),
        "files:save" => {
            let request = validation::require_file_save(payload)?;
            let mut dialog = app.dialog().file().set_file_name(request.default_name);
            for (name, extensions) in &request.filters {
                let extension_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(name.clone(), &extension_refs);
            }
            let Some(target) = dialog.blocking_save_file().and_then(path_from_dialog) else {
                return Ok(Value::Null);
            };
            let bytes = validation::decode_bytes(&request.data)?;
            std::fs::write(&target, bytes)?;
            Ok(json!({ "path": target.to_string_lossy() }))
        }
        "files:read-asset" => {
            let asset_id = validation::require_asset_id(payload)?;
            let stored = state.with_connection(|connection| {
                assets::read_asset(connection, &state.paths.assets_dir, &asset_id)
            })?;
            match stored {
                Some((asset, data)) => Ok(json!({
                    "name": asset.file_name,
                    "mimeType": asset.mime_type,
                    "data": validation::encode_bytes(&data),
                })),
                None => Ok(Value::Null),
            }
        }
        "files:save-asset" => {
            let (file_name, mime_type, data) = validation::require_asset_save(payload)?;
            let bytes = validation::decode_bytes(&data)?;
            let asset = state.with_connection(|connection| {
                assets::save_asset(
                    connection,
                    &state.paths.assets_dir,
                    &file_name,
                    &mime_type,
                    &bytes,
                )
            })?;
            Ok(json!(asset))
        }

        "backup:create" => {
            std::fs::create_dir_all(&state.paths.backups_dir)?;
            let default_name = format!("quiz-backup-{}.db", model::timestamp_for_file_name());
            let Some(target) = save_dialog(
                app,
                &default_name,
                Some(&state.paths.backups_dir),
                &[("Examify Studio 備份", &["db"])],
            ) else {
                return Ok(Value::Null);
            };
            state.with_connection(|connection| backup_database(connection, &target))?;
            let metadata = std::fs::metadata(&target)?;
            let created_at = metadata
                .modified()
                .ok()
                .map(model::iso_from_system_time)
                .unwrap_or_else(model::now_iso);
            Ok(json!(BackupInfo {
                file_name: target
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: target.to_string_lossy().into_owned(),
                size_bytes: metadata.len(),
                created_at,
            }))
        }
        "backup:restore" => {
            let path = validation::require_path(payload, "path", false)?
                .ok_or_else(|| AppError::invalid_input("path: 缺少備份路徑"))?;
            let backup_path = PathBuf::from(path);
            state.restore_database(&backup_path)?;
            crate::restart_app(app)?;
            Ok(Value::Null)
        }
        "backup:list" => {
            let mut entries: Vec<BackupInfo> = Vec::new();
            if state.paths.backups_dir.is_dir() {
                for entry in std::fs::read_dir(&state.paths.backups_dir)? {
                    let entry = entry?;
                    let path = entry.path();
                    if path
                        .extension()
                        .map(|extension| extension == "db")
                        .unwrap_or(false)
                    {
                        let metadata = entry.metadata()?;
                        entries.push(BackupInfo {
                            file_name: entry.file_name().to_string_lossy().into_owned(),
                            path: path.to_string_lossy().into_owned(),
                            size_bytes: metadata.len(),
                            created_at: metadata
                                .modified()
                                .ok()
                                .map(model::iso_from_system_time)
                                .unwrap_or_default(),
                        });
                    }
                }
            }
            entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            Ok(json!(entries))
        }
        "backup:legacy-status" => Ok(json!(legacy_status(state)?)),
        "backup:import-legacy" => {
            let requested = validation::require_path(payload, "path", true)?;
            let source = match requested {
                Some(path) => PathBuf::from(path),
                None => {
                    let found = legacy_status(state)?.found_path;
                    match found {
                        Some(path) => PathBuf::from(path),
                        None => pick_file(
                            app,
                            &[
                                ("舊版資料庫", &["db", "sqlite", "sqlite3"]),
                                ("所有檔案", &["*"]),
                            ],
                        )
                        .ok_or_else(|| AppError::handler("已取消匯入"))?,
                    }
                }
            };
            if source.canonicalize().ok() == state.paths.database_file.canonicalize().ok() {
                return Err(AppError::handler("不可選擇目前使用中的資料庫"));
            }
            if !source.is_file() {
                return Err(AppError::handler("找不到舊版資料庫"));
            }
            let result = state.with_connection(|connection| {
                legacy::migrate_legacy_database(connection, &source, &state.paths.backups_dir)
            })?;
            Ok(json!({ "migrated": result.migrated, "skipped": result.skipped }))
        }

        "ocr:models" => Ok(json!(state.model_store.list())),
        "ocr:verify-model" => {
            let map = payload
                .as_object()
                .ok_or_else(|| AppError::invalid_input("input: 必須是物件"))?;
            let id = map
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty() && id.chars().count() <= 200)
                .ok_or_else(|| AppError::invalid_input("id: 不正確的模型 id"))?;
            let (ok, problems) = state.model_store.verify(id)?;
            Ok(json!({ "ok": ok, "problems": problems }))
        }
        "ocr:import-model-pack" => {
            let Some(folder) = pick_folder(app) else {
                return Ok(Value::Null);
            };
            // Unload the old model before replacing its files.
            state.ocr.reset()?;
            let info: OcrModelInfo = state.model_store.import_from_folder(&folder)?;
            Ok(json!(info))
        }
        "ocr:recognize" => {
            let (task_id, width, height, pixels) = validation::require_ocr_request(payload)?;
            let result = state.ocr.recognize(
                &task_id,
                RgbaImage {
                    data: pixels,
                    width,
                    height,
                },
            )?;
            Ok(json!(result))
        }
        "ocr:cancel" => {
            let task_id = validation::require_task_id(payload)?;
            state.ocr.cancel(&task_id);
            Ok(Value::Null)
        }
        "ocr:history" => {
            let limit = validation::require_limit(payload, 500)?;
            state.with_connection(|connection| {
                Ok(json!(assets::list_ocr_records(connection, limit)?))
            })
        }
        "ocr:save-record" => {
            let input = validation::require_ocr_save_record(payload)?;
            let mut asset_id: Option<String> = None;
            if let Some((mime_type, data)) = &input.image {
                let bytes = validation::decode_bytes(data)?;
                let asset = state.with_connection(|connection| {
                    assets::save_asset(
                        connection,
                        &state.paths.assets_dir,
                        "ocr-capture.png",
                        mime_type,
                        &bytes,
                    )
                })?;
                asset_id = Some(asset.id);
            }
            let model_version = state
                .model_store
                .resolve("rapid-latex-ocr")
                .map(|model| model.manifest.version)
                .unwrap_or_else(|| "none".into());
            let record = state.with_connection(|connection| {
                assets::save_ocr_record(
                    connection,
                    &input.latex,
                    "rapid-latex-ocr",
                    &model_version,
                    input.elapsed_ms,
                    asset_id.as_deref(),
                )
            })?;
            Ok(json!(record))
        }

        _ => Err(AppError::unknown_channel(channel)),
    }
}

fn open_file_channel(app: &AppHandle, filters: &[(&str, &[&str])]) -> AppResult<Value> {
    let Some(path) = pick_file(app, filters) else {
        return Ok(Value::Null);
    };
    read_file_payload(&path)
}

pub fn seed_templates(state: &AppState) -> AppResult<()> {
    state.with_connection(|connection| {
        if settings_db::get(connection, "templates_seeded")?.as_deref() == Some("1") {
            return Ok(());
        }
        let template_count: i64 =
            connection.query_row("SELECT COUNT(*) FROM exam_templates", [], |row| row.get(0))?;
        if template_count == 0 {
            for template in crate::defaults::builtin_templates() {
                exams::create_template(
                    connection,
                    &crate::model::ExamTemplateInput {
                        name: template.name.to_string(),
                        settings: template.settings,
                        is_default: false,
                    },
                )?;
            }
            if let Some(first) = exams::list_templates(connection)?.first() {
                exams::set_default_template(connection, first.id)?;
            }
        }
        settings_db::set(connection, "templates_seeded", "1")?;
        Ok(())
    })
}

pub fn auto_import_legacy(state: &AppState) -> AppResult<()> {
    let already =
        state.with_connection(|connection| settings_db::get(connection, "legacy_migrated_at"))?;
    if already.is_some() {
        return Ok(());
    }
    let candidates = legacy_candidates(state);
    let Some(found) = legacy::find_legacy_database(&candidates) else {
        return Ok(());
    };
    match state.with_connection(|connection| {
        legacy::migrate_legacy_database(connection, &found, &state.paths.backups_dir)
    }) {
        Ok(result) => {
            state.with_connection(|connection| {
                settings_db::set_json(connection, "legacy_last_result", &result)
            })?;
            eprintln!(
                "[legacy] migrated {} questions from {}",
                result.migrated,
                found.display()
            );
        }
        Err(error) => {
            eprintln!("[legacy] migration failed: {error}");
            state.with_connection(|connection| {
                settings_db::set_json(
                    connection,
                    "legacy_last_error",
                    &json!({ "path": found.to_string_lossy(), "message": error.message }),
                )
            })?;
        }
    }
    Ok(())
}
