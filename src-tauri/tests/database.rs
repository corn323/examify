use examify_lib::db::{
    self, assets, exams, legacy, migrations, questions, settings, sqlite_header_is_valid, taxonomy,
};
use examify_lib::error::AppError;
use examify_lib::model::{
    ExamInput, ExamTemplateInput, QuestionAnswer, QuestionInput, QuestionListFilter,
    QuestionOption, QuestionType, RichContent,
};
use examify_lib::ocr::manager::OcrManager;
use examify_lib::ocr::models::OcrModelStore;
use examify_lib::ocr::preprocess::RgbaImage;
use examify_lib::paths::AppPaths;
use examify_lib::state::AppState;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("quiz-db-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn content(latex: &str) -> RichContent {
    serde_json::from_value(serde_json::json!({
        "version": 1,
        "blocks": [{ "type": "display_math", "latex": latex }]
    }))
    .unwrap()
}

fn sample_question(stem: &str) -> QuestionInput {
    QuestionInput {
        question_type: QuestionType::MultipleChoice,
        stem: content(stem),
        options: vec![
            QuestionOption {
                id: "a".into(),
                content: content("x+1"),
            },
            QuestionOption {
                id: "b".into(),
                content: content("x-1"),
            },
        ],
        answer: QuestionAnswer::Choice {
            option_ids: vec!["a".into()],
        },
        explanation: None,
        tags: vec!["代數".into(), "基礎".into()],
        subject_id: None,
    }
}

#[test]
fn opens_and_migrates_a_fresh_database() {
    let temp = TempDir::new("migrate");
    let file = temp.0.join("quiz.db");
    let connection = db::open_database(&file).unwrap();
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, migrations::SCHEMA_VERSION);
    let tables: Vec<String> = {
        let mut statement = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap()
    };
    for expected in [
        "questions",
        "exams",
        "exam_items",
        "exam_templates",
        "assets",
        "ocr_records",
        "settings",
        "tags",
        "subjects",
    ] {
        assert!(
            tables.contains(&expected.to_string()),
            "missing table {expected}"
        );
    }
}

#[test]
fn backs_up_before_upgrading_an_old_database() {
    let temp = TempDir::new("backup");
    let file = temp.0.join("quiz.db");
    {
        let connection = Connection::open(&file).unwrap();
        connection
            .execute_batch(migrations::MIGRATIONS[0].sql)
            .unwrap();
        connection.execute_batch("PRAGMA user_version = 1").unwrap();
    }
    let connection = db::open_database(&file).unwrap();
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, migrations::SCHEMA_VERSION);
    drop(connection);
    let backups: Vec<_> = std::fs::read_dir(temp.0.join("backups")).unwrap().collect();
    assert_eq!(backups.len(), 1);
}

#[test]
fn migration_backup_keeps_committed_wal_transactions() {
    let temp = TempDir::new("wal-backup");
    let file = temp.0.join("quiz.db");
    let writer = Connection::open(&file).unwrap();
    writer.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
    writer.execute_batch(migrations::MIGRATIONS[0].sql).unwrap();
    writer.execute_batch("PRAGMA user_version = 1;").unwrap();
    writer
        .execute(
            "INSERT INTO settings (key, value) VALUES ('wal_marker', 'kept')",
            [],
        )
        .unwrap();
    // The writer stays open, so the committed row is only in the WAL when the
    // migration runs on a second connection.
    let connection = db::open_database(&file).unwrap();
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, migrations::SCHEMA_VERSION);
    drop(connection);

    let backups: Vec<PathBuf> = std::fs::read_dir(temp.0.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(backups.len(), 1);
    let backup = Connection::open(&backups[0]).unwrap();
    let value: String = backup
        .query_row(
            "SELECT value FROM settings WHERE key = 'wal_marker'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(value, "kept");
    drop(backup);
    drop(writer);
}

#[test]
fn backup_database_replaces_an_existing_target() {
    let temp = TempDir::new("manual-backup");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();
    settings::set(&connection, "marker", "kept").unwrap();
    let target = temp.0.join("manual-backup.db");
    std::fs::write(&target, b"stale").unwrap();
    db::backup_database(&connection, &target).unwrap();
    let backup = Connection::open(&target).unwrap();
    let value: String = backup
        .query_row(
            "SELECT value FROM settings WHERE key = 'marker'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(value, "kept");
}

#[test]
fn question_crud_roundtrip() {
    let temp = TempDir::new("questions");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();

    let created = questions::create(&connection, &sample_question("x ^ 2 + 1"), None).unwrap();
    assert_eq!(created.question_type, QuestionType::MultipleChoice);
    assert_eq!(created.tags, vec!["代數".to_string(), "基礎".to_string()]);

    let loaded = questions::get(&connection, created.id).unwrap().unwrap();
    assert_eq!(loaded.stem.blocks.len(), 1);

    let filter = QuestionListFilter {
        search: Some("x ^ 2".into()),
        ..Default::default()
    };
    let listed = questions::list(&connection, &filter).unwrap();
    assert_eq!(listed.total, 1);
    assert_eq!(listed.items[0].id, created.id);

    let mut updated_input = sample_question("\\frac{1}{2}");
    updated_input.tags = vec!["分數".into()];
    let updated = questions::update(&connection, created.id, &updated_input).unwrap();
    assert_eq!(updated.tags, vec!["分數".to_string()]);

    let stats = questions::stats(&connection).unwrap();
    assert_eq!(stats["total"], 1);

    assert_eq!(questions::delete(&connection, &[created.id]).unwrap(), 1);
    assert!(questions::get(&connection, created.id).unwrap().is_none());
}

#[test]
fn exam_and_template_roundtrip() {
    let temp = TempDir::new("exams");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();

    let template_input = ExamTemplateInput {
        name: "標準考卷".into(),
        settings: examify_lib::defaults::default_exam_settings(),
        is_default: true,
    };
    let template = exams::create_template(&connection, &template_input).unwrap();
    assert!(template.is_default);
    assert_eq!(exams::list_templates(&connection).unwrap().len(), 1);

    let input = ExamInput {
        title: "第一次段考".into(),
        template_id: Some(template.id),
        settings: template.settings.clone(),
        items: vec![examify_lib::model::ExamItemInput {
            question_id: None,
            points: Some(5.0),
            snapshot: serde_json::from_value(serde_json::json!({
                "stem": { "version": 1, "blocks": [{ "type": "text", "text": "1 + 1 = ?" }] },
                "type": "fill_blank",
                "options": [],
                "answer": { "kind": "text", "value": "2" }
            }))
            .unwrap(),
        }],
    };
    let exam = exams::create_exam(&connection, &input).unwrap();
    assert_eq!(exam.items.len(), 1);
    let summaries = exams::list_exams(&connection).unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].item_count, 1);

    let duplicate = exams::duplicate_exam(&connection, exam.id).unwrap();
    assert_eq!(duplicate.title, "第一次段考（複本）");
    exams::delete_exam(&connection, exam.id).unwrap();
    assert!(exams::get_exam(&connection, exam.id).unwrap().is_none());
}

#[test]
fn taxonomy_and_settings_roundtrip() {
    let temp = TempDir::new("taxonomy");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();

    let subject = taxonomy::create_subject(&connection, " 數學 ").unwrap();
    assert_eq!(subject.name, "數學");
    let tag = taxonomy::create_tag(&connection, "代數").unwrap();
    assert_eq!(taxonomy::list(&connection).unwrap().tags[0].id, tag.id);
    taxonomy::rename_subject(&connection, subject.id, "理化").unwrap();
    taxonomy::delete_tag(&connection, tag.id).unwrap();

    settings::set(&connection, "app_theme", "light").unwrap();
    assert_eq!(
        settings::get(&connection, "app_theme").unwrap().as_deref(),
        Some("light")
    );
    settings::set_json(
        &connection,
        "legacy_last_result",
        &serde_json::json!({ "migrated": 1 }),
    )
    .unwrap();
    assert!(settings::get(&connection, "legacy_last_result")
        .unwrap()
        .unwrap()
        .contains("migrated"));
}

fn create_legacy_database(path: &PathBuf) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            r#"
            CREATE TABLE "Question" (
              "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
              "question" TEXT NOT NULL,
              "options" TEXT NOT NULL,
              "answer" TEXT NOT NULL,
              "tags" TEXT NOT NULL,
              "isMath" BOOLEAN NOT NULL
            );
            "#,
        )
        .unwrap();
    let mut statement = connection
        .prepare("INSERT INTO \"Question\" (question, options, answer, tags, isMath) VALUES (?, ?, ?, ?, ?)")
        .unwrap();
    statement
        .execute(rusqlite::params![
            "下列哪一個是質數？",
            r#"["4","7","9","15"]"#,
            "2",
            r#"["數學","基礎"]"#,
            0
        ])
        .unwrap();
    statement
        .execute(rusqlite::params![
            "\\frac{x}{2} = 3，求 x",
            "[]",
            "6",
            r#"["代數"]"#,
            1
        ])
        .unwrap();
    statement
        .execute(rusqlite::params!["地球是圓的", "[]", "O", r#"["自然"]"#, 0])
        .unwrap();
    statement
        .execute(rusqlite::params!["", "[]", "", "[]", 0])
        .unwrap();
}

#[test]
fn legacy_migration_preserves_data_and_is_idempotent() {
    let temp = TempDir::new("legacy");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();
    let legacy_path = temp.0.join("questions.db");
    create_legacy_database(&legacy_path);
    std::fs::copy(&legacy_path, temp.0.join("questions-copy.db")).unwrap();

    let backup_dir = temp.0.join("backups");
    let result = legacy::migrate_legacy_database(&connection, &legacy_path, &backup_dir).unwrap();
    assert_eq!(result.migrated, 3);
    assert_eq!(result.skipped, 1);
    assert!(PathBuf::from(&result.backup_path).is_file());

    let all = questions::all(&connection).unwrap();
    assert_eq!(all.len(), 3);

    let choice = all
        .iter()
        .find(|question| question.legacy_id == Some(1))
        .unwrap();
    assert_eq!(choice.question_type, QuestionType::MultipleChoice);
    assert_eq!(choice.options.len(), 4);
    match &choice.answer {
        QuestionAnswer::Choice { option_ids } => {
            assert_eq!(option_ids, &vec![choice.options[1].id.clone()])
        }
        other => panic!("unexpected answer: {other:?}"),
    }

    let math = all
        .iter()
        .find(|question| question.legacy_id == Some(2))
        .unwrap();
    assert!(matches!(
        math.stem.blocks[0],
        examify_lib::model::ContentBlock::DisplayMath { .. }
    ));
    assert!(matches!(&math.answer, QuestionAnswer::Text { value } if value == "6"));

    let second = legacy::migrate_legacy_database(&connection, &legacy_path, &backup_dir).unwrap();
    assert_eq!(second.migrated, 0);
    assert_eq!(second.skipped, 4);
    assert_eq!(questions::all(&connection).unwrap().len(), 3);
}

#[test]
fn legacy_migration_rejects_databases_without_question_table() {
    let temp = TempDir::new("legacy-bad");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();
    let other = temp.0.join("other.db");
    {
        let legacy_connection = Connection::open(&other).unwrap();
        legacy_connection
            .execute_batch("CREATE TABLE Foo (id INTEGER)")
            .unwrap();
    }
    let error =
        legacy::migrate_legacy_database(&connection, &other, &temp.0.join("backups")).unwrap_err();
    assert!(error.message.contains("找不到題目資料表"));
}

#[test]
fn assets_and_ocr_records_roundtrip() {
    let temp = TempDir::new("assets");
    let connection = db::open_database(&temp.0.join("quiz.db")).unwrap();
    let assets_dir = temp.0.join("assets");

    let asset = assets::save_asset(
        &connection,
        &assets_dir,
        "capture.png",
        "image/png",
        &[1, 2, 3, 4],
    )
    .unwrap();
    let (stored, data) = assets::read_asset(&connection, &assets_dir, &asset.id)
        .unwrap()
        .unwrap();
    assert_eq!(stored.id, asset.id);
    assert_eq!(data, vec![1, 2, 3, 4]);

    // A tampered or restored database must not read outside the asset folder.
    connection
        .execute(
            "UPDATE assets SET file_name = '../escape.png' WHERE id = ?",
            [&asset.id],
        )
        .unwrap();
    assert!(assets::read_asset(&connection, &assets_dir, &asset.id)
        .unwrap()
        .is_none());

    let record = assets::save_ocr_record(
        &connection,
        "x^2",
        "rapid-latex-ocr",
        "0.0.9-onnx",
        42.5,
        Some(&asset.id),
    )
    .unwrap();
    let records = assets::list_ocr_records(&connection, 10).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, record.id);
}

fn sample_exam_input(template: Option<&examify_lib::model::ExamTemplate>) -> ExamInput {
    ExamInput {
        title: "備份還原考卷".into(),
        template_id: template.map(|entry| entry.id),
        settings: template
            .map(|entry| entry.settings.clone())
            .unwrap_or_else(examify_lib::defaults::default_exam_settings),
        items: vec![examify_lib::model::ExamItemInput {
            question_id: None,
            points: Some(10.0),
            snapshot: serde_json::from_value(serde_json::json!({
                "stem": { "version": 1, "blocks": [{ "type": "display_math", "latex": "\\frac{1}{2}" }] },
                "type": "fill_blank",
                "options": [],
                "answer": { "kind": "text", "value": "0.5" }
            }))
            .unwrap(),
        }],
    }
}

#[test]
fn backup_and_restore_roundtrip_keeps_wal_data_and_reopens_cleanly() {
    let temp = TempDir::new("restore-roundtrip");
    let database = temp.0.join("quiz_generator.db");
    let backups = temp.0.join("backups");
    std::fs::create_dir_all(&backups).unwrap();

    // 1. Real question, template, exam and tag data on the live database.
    let connection = db::open_database(&database).unwrap();
    let question = questions::create(&connection, &sample_question("x ^ 2"), None).unwrap();
    let template = exams::create_template(
        &connection,
        &ExamTemplateInput {
            name: "備份範本".into(),
            settings: examify_lib::defaults::default_exam_settings(),
            is_default: true,
        },
    )
    .unwrap();
    let exam = exams::create_exam(&connection, &sample_exam_input(Some(&template))).unwrap();
    let tag = taxonomy::create_tag(&connection, "備份標籤").unwrap();

    // 2. Back up while the connection is still open, so the newest rows may
    // only exist in the WAL.
    let backup = backups.join("roundtrip-backup.db");
    db::backup_database(&connection, &backup).unwrap();

    // 3. The snapshot is complete and internally consistent.
    {
        let snapshot = Connection::open(&backup).unwrap();
        assert_eq!(questions::all(&snapshot).unwrap().len(), 1);
        assert!(exams::get_exam(&snapshot, exam.id).unwrap().is_some());
        assert_eq!(exams::list_templates(&snapshot).unwrap().len(), 1);
        assert!(taxonomy::list(&snapshot)
            .unwrap()
            .tags
            .iter()
            .any(|entry| entry.name == "備份標籤"));
        let integrity: String = snapshot
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
    }

    // 4. Change and delete the original data.
    let mut edited = sample_question("after backup");
    edited.tags = vec!["changed".into()];
    questions::update(&connection, question.id, &edited).unwrap();
    exams::delete_exam(&connection, exam.id).unwrap();
    taxonomy::delete_tag(&connection, tag.id).unwrap();
    assert_eq!(exams::list_exams(&connection).unwrap().len(), 0);

    // 5. Restore the backup file (the app does this after closing the
    // connection; the checkpoint keeps the old WAL tidy).
    db::checkpoint(&connection).unwrap();
    drop(connection);
    db::replace_database_with_backup(&database, &backup).unwrap();

    // No stale WAL/SHM sidecars from the replaced database survive.
    assert!(!PathBuf::from(format!("{}-wal", database.display())).exists());
    assert!(!PathBuf::from(format!("{}-shm", database.display())).exists());

    // 6./7. Reopening the restored database returns the original data.
    let reopened = db::open_database(&database).unwrap();
    let restored_questions = questions::all(&reopened).unwrap();
    assert_eq!(restored_questions.len(), 1);
    assert_eq!(restored_questions[0].id, question.id);
    assert!(exams::get_exam(&reopened, exam.id).unwrap().is_some());
    assert_eq!(exams::list_templates(&reopened).unwrap().len(), 1);
    assert!(taxonomy::list(&reopened)
        .unwrap()
        .tags
        .iter()
        .any(|entry| entry.name == "備份標籤"));
    let integrity: String = reopened
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    drop(reopened);

    // The restored file still opens after the process is done with it.
    let final_check = db::open_database(&database).unwrap();
    assert_eq!(questions::all(&final_check).unwrap().len(), 1);
}

#[test]
fn restore_rejects_invalid_backup_files() {
    let temp = TempDir::new("restore-invalid");
    let database = temp.0.join("quiz_generator.db");
    let connection = db::open_database(&database).unwrap();
    settings::set(&connection, "marker", "live").unwrap();
    drop(connection);

    let text = temp.0.join("notes.db");
    std::fs::write(&text, b"not a database").unwrap();
    let error = db::replace_database_with_backup(&database, &text).unwrap_err();
    assert!(error.message.contains("SQLite"));

    let missing = temp.0.join("missing.db");
    let error = db::replace_database_with_backup(&database, &missing).unwrap_err();
    assert!(error.message.contains("找不到備份"));

    let error = db::replace_database_with_backup(&database, &database).unwrap_err();
    assert!(error.message.contains("目前使用中的資料庫"));

    // Refusals never modify the live database.
    let check = db::open_database(&database).unwrap();
    assert_eq!(
        settings::get(&check, "marker").unwrap().as_deref(),
        Some("live")
    );
}

#[test]
fn validates_sqlite_headers_for_restore() {
    let temp = TempDir::new("header");
    let database = temp.0.join("quiz.db");
    let _connection = db::open_database(&database).unwrap();
    assert!(sqlite_header_is_valid(&database));
    let text = temp.0.join("notes.db");
    std::fs::write(&text, b"not a database").unwrap();
    assert!(!sqlite_header_is_valid(&text));
}
fn test_paths(root: &Path) -> AppPaths {
    AppPaths {
        user_data: root.to_path_buf(),
        app_data_dir: root.to_path_buf(),
        search_roots: Vec::new(),
        database_file: root.join("quiz_generator.db"),
        assets_dir: root.join("assets"),
        backups_dir: root.join("backups"),
        ocr_models_user_dir: root.join("ocr-models"),
        ocr_models_bundled_dir: root.join("bundled-models"),
    }
}

fn test_state(paths: AppPaths) -> AppState {
    let connection = db::open_database(&paths.database_file).unwrap();
    let ocr = OcrManager::new(Arc::new(|| None), Arc::new(|_| {}));
    let model_store = OcrModelStore::new(
        paths.ocr_models_bundled_dir.clone(),
        paths.ocr_models_user_dir.clone(),
    );
    AppState {
        paths,
        db: Mutex::new(Some(connection)),
        ocr,
        model_store,
    }
}

fn seed_marker(state: &AppState, marker: &str) {
    state
        .with_connection(|connection| {
            settings::set(connection, "restore_marker", marker)?;
            questions::create(connection, &sample_question(marker), None)?;
            Ok(())
        })
        .unwrap();
}

fn marker(state: &AppState) -> Option<String> {
    state
        .with_connection(|connection| settings::get(connection, "restore_marker"))
        .unwrap()
}

fn question_count(state: &AppState) -> usize {
    state
        .with_connection(|connection| Ok(questions::all(connection)?.len()))
        .unwrap()
}

fn assert_ocr_not_disposed(state: &AppState) {
    let error = state
        .ocr
        .recognize(
            "restore-test",
            RgbaImage {
                data: vec![255; 4],
                width: 1,
                height: 1,
            },
        )
        .unwrap_err();
    assert!(
        error.message.contains("模型尚未安裝"),
        "expected the OCR manager to stay usable, got: {}",
        error.message
    );
}

#[test]
fn restore_validation_rejects_unusable_backups() {
    let temp = TempDir::new("restore-validation");
    let database = temp.0.join("quiz_generator.db");
    let connection = db::open_database(&database).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE filler (data BLOB); INSERT INTO filler VALUES (randomblob(200000));",
        )
        .unwrap();
    let backup = temp.0.join("backup.db");
    db::backup_database(&connection, &backup).unwrap();
    drop(connection);
    db::validate_backup_database(&backup).unwrap();

    let text = temp.0.join("notes.db");
    std::fs::write(&text, b"not a database").unwrap();
    assert!(db::validate_backup_database(&text)
        .unwrap_err()
        .message
        .contains("SQLite"));

    let corrupt = temp.0.join("corrupt.db");
    std::fs::copy(&backup, &corrupt).unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&corrupt)
            .unwrap();
        file.seek(SeekFrom::Start(4096)).unwrap();
        file.write_all(&[0xAB; 4096]).unwrap();
    }
    let error = db::validate_backup_database(&corrupt).unwrap_err();
    assert!(
        error.message.contains("損壞") || error.message.contains("無法開啟"),
        "unexpected corrupt backup error: {}",
        error.message
    );

    let partial = temp.0.join("partial.db");
    {
        let other = Connection::open(&partial).unwrap();
        other
            .execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT); PRAGMA user_version = 1;",
            )
            .unwrap();
    }
    assert!(db::validate_backup_database(&partial)
        .unwrap_err()
        .message
        .contains("必要資料表"));

    let future = temp.0.join("future.db");
    std::fs::copy(&backup, &future).unwrap();
    {
        let other = Connection::open(&future).unwrap();
        other.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    assert!(db::validate_backup_database(&future)
        .unwrap_err()
        .message
        .contains("版本不受支援"));

    let old = temp.0.join("v1.db");
    {
        let other = Connection::open(&old).unwrap();
        other.execute_batch(migrations::MIGRATIONS[0].sql).unwrap();
        other.execute_batch("PRAGMA user_version = 1").unwrap();
    }
    db::validate_backup_database(&old).unwrap();

    assert!(db::stage_database_for_restore(&database, &database)
        .unwrap_err()
        .message
        .contains("目前使用中的資料庫"));

    // An older-but-supported backup is restored and migrated on reopen.
    db::replace_database_with_backup(&database, &old).unwrap();
    let migrated = db::open_database(&database).unwrap();
    let version: u32 = migrated
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, migrations::SCHEMA_VERSION);
}

#[test]
fn restore_failure_before_swap_keeps_connection_and_ocr_usable() {
    let temp = TempDir::new("restore-before-swap");
    let state = test_state(test_paths(&temp.0));
    seed_marker(&state, "live");
    let invalid = temp.0.join("invalid.db");
    std::fs::write(&invalid, b"not a database").unwrap();

    let error = state.restore_database(&invalid).unwrap_err();
    assert!(error.message.contains("SQLite"));
    assert_eq!(marker(&state).as_deref(), Some("live"));
    assert_eq!(question_count(&state), 1);
    assert_ocr_not_disposed(&state);
}

#[test]
fn restore_reopen_failure_rolls_back_and_reopens_the_original() {
    let temp = TempDir::new("restore-reopen-failure");
    let paths = test_paths(&temp.0);
    let state = test_state(paths.clone());
    seed_marker(&state, "live");
    let backup = temp.0.join("backup.db");
    state
        .with_connection(|connection| db::backup_database(connection, &backup))
        .unwrap();
    state
        .with_connection(|connection| settings::set(connection, "restore_marker", "changed"))
        .unwrap();

    let calls = AtomicUsize::new(0);
    let error = state
        .restore_database_with(
            &backup,
            |path| {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(AppError::handler("simulated reopen failure"))
                } else {
                    db::open_existing_database(path)
                }
            },
            || Ok(()),
        )
        .unwrap_err();
    assert!(error.message.contains("simulated"));
    assert_eq!(marker(&state).as_deref(), Some("changed"));
    assert_eq!(question_count(&state), 1);
    assert_ocr_not_disposed(&state);

    let direct = db::open_database(&paths.database_file).unwrap();
    assert_eq!(
        settings::get(&direct, "restore_marker").unwrap().as_deref(),
        Some("changed")
    );

    let safety_backups: Vec<PathBuf> = std::fs::read_dir(&paths.backups_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().starts_with("pre-restore-"))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(safety_backups.len(), 1);
    let safety = Connection::open(&safety_backups[0]).unwrap();
    assert_eq!(
        settings::get(&safety, "restore_marker").unwrap().as_deref(),
        Some("changed")
    );
}

#[test]
fn restore_success_reopens_with_backup_data_after_restart() {
    let temp = TempDir::new("restore-success");
    let paths = test_paths(&temp.0);
    let state = test_state(paths.clone());
    seed_marker(&state, "backup-version");
    let backup = temp.0.join("backup.db");
    state
        .with_connection(|connection| db::backup_database(connection, &backup))
        .unwrap();
    seed_marker(&state, "after-backup");
    assert_eq!(question_count(&state), 2);

    state.restore_database(&backup).unwrap();
    assert_eq!(marker(&state).as_deref(), Some("backup-version"));
    assert_eq!(question_count(&state), 1);
    assert_ocr_not_disposed(&state);

    state.shutdown();
    let restarted = test_state(paths.clone());
    assert_eq!(marker(&restarted).as_deref(), Some("backup-version"));
    assert_eq!(question_count(&restarted), 1);
    assert_ocr_not_disposed(&restarted);
}

#[test]
fn swap_failure_leaves_the_live_database_in_place() {
    let temp = TempDir::new("swap-failure");
    let database = temp.0.join("quiz_generator.db");
    let connection = db::open_database(&database).unwrap();
    settings::set(&connection, "marker", "live").unwrap();
    drop(connection);
    let missing = temp.0.join("missing.restore");
    assert!(db::swap_database(&database, &missing)
        .unwrap_err()
        .message
        .contains("暫存"));
    let check = db::open_database(&database).unwrap();
    assert_eq!(
        settings::get(&check, "marker").unwrap().as_deref(),
        Some("live")
    );
}

#[test]
fn staging_failure_is_reported_without_touching_the_live_database() {
    let temp = TempDir::new("stage-failure");
    let live_dir = temp.0.join("live");
    std::fs::create_dir_all(&live_dir).unwrap();
    let database = live_dir.join("quiz_generator.db");
    let connection = db::open_database(&database).unwrap();
    settings::set(&connection, "marker", "live").unwrap();
    let backup = temp.0.join("backup.db");
    db::backup_database(&connection, &backup).unwrap();
    drop(connection);

    let blocker = temp.0.join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let unreachable = blocker.join("quiz_generator.db");
    assert!(db::stage_database_for_restore(&unreachable, &backup).is_err());

    let check = db::open_database(&database).unwrap();
    assert_eq!(
        settings::get(&check, "marker").unwrap().as_deref(),
        Some("live")
    );
}

#[test]
fn shutdown_closes_and_checkpoints_exactly_once() {
    let temp = TempDir::new("shutdown");
    let paths = test_paths(&temp.0);
    let state = test_state(paths.clone());
    seed_marker(&state, "persisted");
    state.shutdown();
    state.shutdown();
    assert!(state.with_connection(|_| Ok(())).is_err());

    let wal = PathBuf::from(format!("{}-wal", paths.database_file.display()));
    if wal.exists() {
        assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
    }
    let reopened = db::open_database(&paths.database_file).unwrap();
    assert_eq!(
        settings::get(&reopened, "restore_marker")
            .unwrap()
            .as_deref(),
        Some("persisted")
    );
}

/// File operations that fail on demand, to exercise the restore rollback
/// paths that a real filesystem rarely produces.
#[derive(Clone, Default)]
struct PlannedOps {
    failures: Arc<Mutex<Vec<RenameFailure>>>,
}

struct RenameFailure {
    from: PathMatcher,
    to: PathMatcher,
}

enum PathMatcher {
    Exact(PathBuf),
    Suffix(String),
}

impl PathMatcher {
    fn matches(&self, path: &Path) -> bool {
        match self {
            PathMatcher::Exact(expected) => path == expected,
            PathMatcher::Suffix(suffix) => path.to_string_lossy().ends_with(suffix.as_str()),
        }
    }
}

impl PlannedOps {
    fn new() -> Self {
        Self::default()
    }

    fn fail_rename(&self, from: PathMatcher, to: PathMatcher) {
        self.failures
            .lock()
            .unwrap()
            .push(RenameFailure { from, to });
    }
}

impl db::FileOps for PlannedOps {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        let injected = {
            let mut failures = self.failures.lock().unwrap();
            failures
                .iter()
                .position(|failure| failure.from.matches(from) && failure.to.matches(to))
                .map(|index| failures.remove(index))
                .is_some()
        };
        if injected {
            return Err(std::io::Error::other("injected rename failure"));
        }
        std::fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

struct RestoreFixture {
    temp: TempDir,
    database: PathBuf,
    staged: PathBuf,
}

impl RestoreFixture {
    fn new(label: &str) -> Self {
        let temp = TempDir::new(label);
        let database = temp.0.join("quiz_generator.db");
        let connection = db::open_database(&database).unwrap();
        settings::set(&connection, "restore_marker", "original").unwrap();
        let backup = temp.0.join("backup.db");
        db::backup_database(&connection, &backup).unwrap();
        // The live database differs from the backup so a rollback is visible.
        settings::set(&connection, "restore_marker", "live-changed").unwrap();
        drop(connection);
        let staged = db::stage_database_for_restore(&database, &backup).unwrap();
        Self {
            temp,
            database,
            staged,
        }
    }

    fn marker_of(&self, file: &Path) -> Option<String> {
        let connection = Connection::open(file).unwrap();
        settings::get(&connection, "restore_marker").unwrap()
    }

    fn live_marker(&self) -> Option<String> {
        self.marker_of(&self.database)
    }

    fn leftovers(&self, suffix: &str) -> Vec<PathBuf> {
        std::fs::read_dir(&self.temp.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().ends_with(suffix))
                    .unwrap_or(false)
            })
            .collect()
    }
}

#[test]
fn swap_fails_before_touching_the_original_database() {
    let fixture = RestoreFixture::new("swap-original-rename");
    let ops = PlannedOps::new();
    ops.fail_rename(
        PathMatcher::Exact(fixture.database.clone()),
        PathMatcher::Suffix(".previous".into()),
    );

    db::swap_database_with(&fixture.database, &fixture.staged, &ops).unwrap_err();

    assert_eq!(fixture.live_marker().as_deref(), Some("live-changed"));
    assert!(fixture.leftovers(".previous").is_empty());
    assert!(fixture.leftovers(".restore-journal").is_empty());
    assert_eq!(
        fixture.marker_of(&fixture.staged).as_deref(),
        Some("original")
    );
}

#[test]
fn swap_install_failure_puts_the_original_back() {
    let fixture = RestoreFixture::new("swap-install-failure");
    let ops = PlannedOps::new();
    ops.fail_rename(
        PathMatcher::Exact(fixture.staged.clone()),
        PathMatcher::Exact(fixture.database.clone()),
    );

    db::swap_database_with(&fixture.database, &fixture.staged, &ops).unwrap_err();

    assert_eq!(fixture.live_marker().as_deref(), Some("live-changed"));
    assert!(fixture.leftovers(".previous").is_empty());
    assert!(fixture.leftovers(".restore-journal").is_empty());
}

#[test]
fn failed_rollback_keeps_the_original_and_startup_recovers_it() {
    let fixture = RestoreFixture::new("swap-rollback-failure");
    let ops = PlannedOps::new();
    ops.fail_rename(
        PathMatcher::Exact(fixture.staged.clone()),
        PathMatcher::Exact(fixture.database.clone()),
    );
    ops.fail_rename(
        PathMatcher::Suffix(".previous".into()),
        PathMatcher::Exact(fixture.database.clone()),
    );

    let error = db::swap_database_with(&fixture.database, &fixture.staged, &ops).unwrap_err();
    assert!(error.message.contains(".previous"), "{}", error.message);

    // The only copy of the original is still on disk, not deleted.
    assert!(!fixture.database.exists());
    let previous = fixture.leftovers(".previous").pop().unwrap();
    assert_eq!(
        fixture.marker_of(&previous).as_deref(),
        Some("live-changed")
    );
    assert_eq!(fixture.leftovers(".restore-journal").len(), 1);

    // The next start recovers it instead of initializing an empty database.
    let connection = db::open_application_database(&fixture.database).unwrap();
    assert_eq!(
        settings::get(&connection, "restore_marker")
            .unwrap()
            .as_deref(),
        Some("live-changed")
    );
    assert!(fixture.leftovers(".restore-journal").is_empty());
}

#[test]
fn startup_restores_a_leftover_previous_database() {
    let temp = TempDir::new("startup-previous");
    let database = temp.0.join("quiz_generator.db");
    let connection = db::open_database(&database).unwrap();
    settings::set(&connection, "restore_marker", "rescued").unwrap();
    drop(connection);
    let previous = temp.0.join(format!(
        ".quiz_generator.db.{}.previous",
        uuid::Uuid::new_v4()
    ));
    std::fs::rename(&database, &previous).unwrap();

    let reopened = db::open_application_database(&database).unwrap();
    assert_eq!(
        settings::get(&reopened, "restore_marker")
            .unwrap()
            .as_deref(),
        Some("rescued")
    );
}

#[test]
fn startup_recovers_a_safety_backup_instead_of_an_empty_database() {
    let temp = TempDir::new("startup-safety");
    let database = temp.0.join("quiz_generator.db");
    let backups = temp.0.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    let connection = db::open_database(&database).unwrap();
    settings::set(&connection, "restore_marker", "safety").unwrap();
    db::backup_database(&connection, &backups.join("pre-restore-test.db")).unwrap();
    drop(connection);
    std::fs::remove_file(&database).unwrap();

    let reopened = db::open_application_database(&database).unwrap();
    assert_eq!(
        settings::get(&reopened, "restore_marker")
            .unwrap()
            .as_deref(),
        Some("safety")
    );
}

#[test]
fn startup_only_creates_a_database_when_nothing_can_be_recovered() {
    let temp = TempDir::new("startup-fresh");
    let database = temp.0.join("quiz_generator.db");
    let connection = db::open_application_database(&database).unwrap();
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, migrations::SCHEMA_VERSION);
}

#[test]
fn opening_a_missing_database_does_not_create_an_empty_one() {
    let temp = TempDir::new("open-missing");
    let database = temp.0.join("quiz_generator.db");
    let error = db::open_existing_database(&database).unwrap_err();
    assert!(error.message.contains("不存在"), "{}", error.message);
    assert!(!database.exists());
}

#[test]
fn a_completed_swap_keeps_the_original_as_a_backup_until_finished() {
    let fixture = RestoreFixture::new("swap-unfinished");
    let previous = db::swap_database(&fixture.database, &fixture.staged).unwrap();

    // Simulate a crash before the caller finished the restore.
    assert_eq!(fixture.live_marker().as_deref(), Some("original"));
    assert_eq!(
        fixture.marker_of(&previous).as_deref(),
        Some("live-changed")
    );

    let connection = db::open_application_database(&fixture.database).unwrap();
    assert_eq!(
        settings::get(&connection, "restore_marker")
            .unwrap()
            .as_deref(),
        Some("original")
    );
    assert!(!previous.exists());
    let recovered: Vec<PathBuf> = std::fs::read_dir(fixture.temp.0.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(recovered.len(), 1);
    let safety = Connection::open(&recovered[0]).unwrap();
    assert_eq!(
        settings::get(&safety, "restore_marker").unwrap().as_deref(),
        Some("live-changed")
    );
}

#[test]
fn restore_aborts_when_the_ocr_reset_fails() {
    let temp = TempDir::new("restore-reset-failure");
    let state = test_state(test_paths(&temp.0));
    seed_marker(&state, "live");
    let backup = temp.0.join("backup.db");
    state
        .with_connection(|connection| db::backup_database(connection, &backup))
        .unwrap();

    let error = state
        .restore_database_with(&backup, db::open_existing_database, || {
            Err(AppError::handler("simulated reset failure"))
        })
        .unwrap_err();
    assert!(error.message.contains("simulated"));
    assert_eq!(marker(&state).as_deref(), Some("live"));
    assert_eq!(question_count(&state), 1);
    assert_ocr_not_disposed(&state);
    let staged: Vec<_> = std::fs::read_dir(&temp.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".restore"))
        .collect();
    assert!(staged.is_empty(), "{staged:?}");
}

#[test]
fn restore_verification_failure_rolls_back_to_the_original_database() {
    let temp = TempDir::new("restore-verify-failure");
    let paths = test_paths(&temp.0);
    let state = test_state(paths.clone());
    seed_marker(&state, "original");
    let backup = temp.0.join("backup.db");
    state
        .with_connection(|connection| db::backup_database(connection, &backup))
        .unwrap();
    state
        .with_connection(|connection| settings::set(connection, "restore_marker", "changed"))
        .unwrap();

    // The first open returns a connection to a database without the schema.
    let bogus = temp.0.join("bogus.db");
    {
        let other = Connection::open(&bogus).unwrap();
        other
            .execute_batch("CREATE TABLE filler (id INTEGER); PRAGMA user_version = 1;")
            .unwrap();
    }
    let calls = AtomicUsize::new(0);
    let error = state
        .restore_database_with(
            &backup,
            |path| {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    Connection::open(&bogus).map_err(AppError::from)
                } else {
                    db::open_existing_database(path)
                }
            },
            || Ok(()),
        )
        .unwrap_err();
    assert!(error.message.contains("必要資料表"), "{}", error.message);
    assert_eq!(marker(&state).as_deref(), Some("changed"));
    assert_eq!(question_count(&state), 1);
}

#[test]
fn restore_never_leaves_the_state_on_an_empty_database() {
    let temp = TempDir::new("restore-no-empty");
    let paths = test_paths(&temp.0);
    let state = test_state(paths.clone());
    seed_marker(&state, "original");
    let backup = temp.0.join("backup.db");
    state
        .with_connection(|connection| db::backup_database(connection, &backup))
        .unwrap();
    state
        .with_connection(|connection| settings::set(connection, "restore_marker", "changed"))
        .unwrap();

    // Both the new database and the rolled-back original fail to open.
    let calls = AtomicUsize::new(0);
    let error = state
        .restore_database_with(
            &backup,
            |path| {
                if calls.fetch_add(1, Ordering::SeqCst) < 2 {
                    Err(AppError::handler("simulated open failure"))
                } else {
                    db::open_existing_database(path)
                }
            },
            || Ok(()),
        )
        .unwrap_err();
    assert!(error.message.contains("simulated"), "{}", error.message);
    assert!(state.with_connection(|_| Ok(())).is_err());

    // The original file was not replaced by an empty database.
    let direct = db::open_existing_database(&paths.database_file).unwrap();
    assert_eq!(
        settings::get(&direct, "restore_marker").unwrap().as_deref(),
        Some("changed")
    );
}
