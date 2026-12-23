use crate::error::{AppError, AppResult};
use crate::model::{
    ExamInput, ExamItemInput, ExamItemSnapshot, ExamTemplateInput, QuestionAnswer, QuestionInput,
    QuestionType, RichContent,
};
use crate::state::AppState;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub const SMOKE_SCRIPT: &str = r#"
(async () => {
  const report = {};
  try {
    report.hasApi = Boolean(window.api);
    report.platform = window.api ? window.api.platform : null;
    report.windowControls = document.querySelectorAll('.window-controls .window-control').length;
    report.themeToggle = document.querySelectorAll('.theme-toggle').length;
    report.settingsLink = document.querySelectorAll('.nav-settings').length;
    const hasDrag = (selector) => { const el = document.querySelector(selector); return el ? el.hasAttribute('data-tauri-drag-region') : 'MISSING'; };
    report.dragTopbar = hasDrag('.topbar');
    report.dragSpacer = hasDrag('.topbar .spacer');
    report.dragBrand = hasDrag('.brand');
    report.dragNav = hasDrag('.primary-nav .nav-item');
    report.dragControls = hasDrag('.window-controls');
    report.titlebarOverflow = (() => { const bar = document.querySelector('.topbar'); return bar ? bar.scrollWidth - bar.clientWidth : -1; })();
    report.scrollbarWidth = getComputedStyle(document.documentElement).scrollbarWidth;
    report.bodyOverflowX = document.documentElement.scrollWidth > document.documentElement.clientWidth;
    if (window.api) {
      const windowEvents = [];
      window.api.on('window:maximized', (value) => windowEvents.push(value));
      const max = await window.api.invoke('window:toggle-maximize', undefined);
      report.maximizedAfterToggle = max.ok ? max.data : 'ERR';
      await new Promise((r) => setTimeout(r, 700));
      const back = await window.api.invoke('window:toggle-maximize', undefined);
      report.maximizedAfterRestore = back.ok ? back.data : 'ERR';
      await new Promise((r) => setTimeout(r, 700));
      report.maximizedEvents = windowEvents.join(',');
      const state = await window.api.invoke('window:is-maximized', undefined);
      report.isMaximized = state.ok ? state.data : 'ERR';
      const spacer = document.querySelector('.topbar .spacer');
      if (spacer) {
        spacer.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
        await new Promise((r) => setTimeout(r, 700));
        const afterDoubleClick = await window.api.invoke('window:is-maximized', undefined);
        report.doubleClickMaximized = afterDoubleClick.ok ? afterDoubleClick.data : 'ERR';
        await window.api.invoke('window:toggle-maximize', undefined);
        await new Promise((r) => setTimeout(r, 500));
      }
      const unknown = await window.api.invoke('nope:channel', undefined);
      report.unknownChannel = unknown.ok ? 'ALLOWED' : unknown.error.code;
      const invalid = await window.api.invoke('questions:get', { id: -1 });
      report.invalidInput = invalid.ok ? 'ALLOWED' : invalid.error.code;
      const unsafeUrl = await window.__TAURI__.core.invoke('open_external_url', { url: 'file:///C:/Windows' }).then(() => 'ALLOWED', (error) => 'rejected:' + String(error));
      report.unsafeUrl = unsafeUrl;
      const dbStart = performance.now();
      const questionInput = {
        type: 'fill_blank',
        stem: { version: 1, blocks: [{ type: 'text', text: 'examify smoke question' }] },
        options: [],
        answer: { kind: 'text', value: 'x' },
        explanation: null,
        tags: ['smoke'],
        subjectId: null,
      };
      const created = await window.api.invoke('questions:create', questionInput);
      report.created = created.ok ? created.data.id : 'ERR:' + JSON.stringify(created.error);
      if (created.ok) {
        const listed = await window.api.invoke('questions:list', { search: 'examify smoke' });
        report.listed = listed.ok ? listed.data.total : 'ERR';
        const updatedInput = { ...questionInput, stem: { version: 1, blocks: [{ type: 'text', text: 'examify smoke question edited' }] }, answer: { kind: 'text', value: 'y' } };
        const updated = await window.api.invoke('questions:update', { id: created.data.id, data: updatedInput });
        report.updated = updated.ok ? updated.data.id : 'ERR:' + JSON.stringify(updated.error);
        const templates = await window.api.invoke('templates:list', undefined);
        report.templates = templates.ok ? templates.data.length : 'ERR';
        const settings = templates.ok && templates.data.length > 0 ? templates.data[0].settings : null;
        if (settings) {
          const exam = await window.api.invoke('exams:create', {
            title: 'examify smoke exam',
            templateId: null,
            settings,
            items: [{
              questionId: created.data.id,
              points: 5,
              snapshot: { stem: updatedInput.stem, type: updatedInput.type, options: [], answer: updatedInput.answer },
            }],
          });
          report.examCreated = exam.ok ? exam.data.id : 'ERR:' + JSON.stringify(exam.error);
          if (exam.ok) {
            const fetched = await window.api.invoke('exams:get', { id: exam.data.id });
            report.examItems = fetched.ok && fetched.data ? fetched.data.items.length : 'ERR';
            const deletedExam = await window.api.invoke('exams:delete', { id: exam.data.id });
            report.examDeleted = deletedExam.ok;
          }
        }
        const deleted = await window.api.invoke('questions:delete', { ids: [created.data.id] });
        report.deleted = deleted.ok ? deleted.data.deleted : 'ERR';
      }
      report.dbMs = Math.round(performance.now() - dbStart);
      const width = 240, height = 90;
      const pixels = new Uint8Array(width * height * 4).fill(255);
      for (let y = 20; y < 60; y += 1) {
        for (let x = 30; x < 200; x += 1) {
          const o = (y * width + x) * 4;
          pixels[o] = 0; pixels[o + 1] = 0; pixels[o + 2] = 0; pixels[o + 3] = 255;
        }
      }
      const progressEvents = [];
      window.api.on('ocr:progress', (event) => progressEvents.push(event.stage));
      const ocr = await window.api.invoke('ocr:recognize', { taskId: 'smoke', width, height, pixels });
      report.ocr = ocr.ok ? String(ocr.data.latex).slice(0, 80) : 'ERR:' + JSON.stringify(ocr.error).slice(0, 160);
      report.ocrElapsedMs = ocr.ok ? ocr.data.elapsedMs : -1;
      report.ocrProgress = progressEvents.length > 0 && progressEvents[progressEvents.length - 1] === 'done';
      await window.api.invoke('ocr:cancel', { taskId: 'smoke-cancel' });
      const cancelled = await window.api.invoke('ocr:recognize', { taskId: 'smoke-cancel', width, height, pixels });
      report.cancel = cancelled.ok ? 'NOT_CANCELLED' : cancelled.error.message;
      const saved = await window.api.invoke('ocr:save-record', { latex: 'x^2', elapsedMs: 12.5, image: null });
      report.savedRecord = saved.ok ? saved.data.id : 'ERR';
      const history = await window.api.invoke('ocr:history', { limit: 5 });
      report.ocrHistory = history.ok ? history.data.length : 'ERR';
    }
  } catch (error) {
    report.exception = String(error);
  }
  try {
    await window.__TAURI__.core.invoke('smoke_report', { message: JSON.stringify(report) });
  } catch (error) {
    document.title = 'SMOKE-FAILED';
  }
})();
"#;

pub fn is_smoke() -> bool {
    std::env::var("QUIZ_SMOKE")
        .map(|value| value == "1")
        .unwrap_or(false)
}

pub fn install(app: &AppHandle) {
    if !is_smoke() {
        return;
    }
    if let Some(directory) = restore_test_dir() {
        let phase = restore_phase(&directory);
        // The native test uses this to follow the process that the app
        // restarts into instead of only the first launch.
        record_process(&directory, phase.as_deref().unwrap_or("seed"));
        if phase.as_deref() == Some("verify") {
            install_renderer_smoke(app.clone());
        }
        spawn_restore_test(app.clone(), directory, phase);
        return;
    }
    install_renderer_smoke(app.clone());
}

fn record_process(directory: &Path, phase: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(directory);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("pids.log"))
    {
        let _ = writeln!(file, "{} {phase}", std::process::id());
    }
}

fn install_renderer_smoke(handle: AppHandle) {
    std::thread::spawn(move || {
        let delay = std::env::var("QUIZ_SMOKE_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(6000);
        std::thread::sleep(Duration::from_millis(delay));
        if let Some(window) = handle.get_webview_window("main") {
            append(
                &handle,
                &format!(
                    "SMOKE url is {}",
                    window.url().map(|url| url.to_string()).unwrap_or_default()
                ),
            );
            if let Err(error) = window.eval(SMOKE_SCRIPT) {
                append(&handle, &format!("SMOKE eval failed: {error}"));
            }
        } else {
            append(&handle, "SMOKE no main window");
        }
        let log_path = smoke_log_path(&handle);
        let started = Instant::now();
        let mut reported = false;
        while started.elapsed() < Duration::from_secs(180) {
            std::thread::sleep(Duration::from_millis(500));
            if std::fs::read_to_string(&log_path)
                .map(|text| text.contains("REPORT {"))
                .unwrap_or(false)
            {
                reported = true;
                break;
            }
        }
        if !reported {
            append(&handle, "TIMEOUT waiting for renderer report");
        }
        let hold = std::env::var("QUIZ_SMOKE_HOLD_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        if hold > 0 {
            std::thread::sleep(Duration::from_millis(hold));
        }
        // A missing report is a failed smoke test, never a successful exit.
        handle.exit(if reported { 0 } else { 1 });
    });
}

pub const RESTORE_MARKER_TAG: &str = "restore-marker-tag";
pub const RESTORE_MARKER_EXAM: &str = "restore-marker-exam";
pub const RESTORE_MARKER_TEMPLATE: &str = "restore-marker-template";
const RESTORE_MUTATED_SETTING: &str = "restore_mutated";

/// Directory used by the native restore/restart test, if enabled.
pub fn restore_test_dir() -> Option<PathBuf> {
    if std::env::var("QUIZ_SMOKE_RESTORE_TEST").ok().as_deref() != Some("1") {
        return None;
    }
    Some(
        std::env::var_os("QUIZ_SMOKE_RESTORE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("examify-smoke-restore")),
    )
}

pub fn restore_phase(directory: &Path) -> Option<String> {
    std::fs::read_to_string(directory.join("phase.txt"))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

enum RestoreAction {
    Restart,
    Finish(i32),
}

fn spawn_restore_test(app: AppHandle, directory: PathBuf, phase: Option<String>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let outcome = match phase.as_deref() {
            Some("verify") => run_restore_verify(&app, &directory),
            _ => run_restore_seed(&app, &directory),
        };
        match outcome {
            Ok(RestoreAction::Restart) => {
                if let Err(error) = std::fs::write(directory.join("phase.txt"), "verify") {
                    restore_result(&directory, &format!("FAIL could not write phase: {error}"));
                    app.exit(1);
                    return;
                }
                app.restart();
            }
            Ok(RestoreAction::Finish(code)) => app.exit(code),
            Err(error) => {
                restore_result(&directory, &format!("FAIL {error}"));
                app.exit(1);
            }
        }
    });
}

fn text_content(text: &str) -> AppResult<RichContent> {
    serde_json::from_value(json!({
        "version": 1,
        "blocks": [{ "type": "text", "text": text }],
    }))
    .map_err(AppError::from)
}

fn seed_restore_data(state: &AppState) -> AppResult<()> {
    let template = state.with_connection(|connection| {
        crate::db::exams::create_template(
            connection,
            &ExamTemplateInput {
                name: RESTORE_MARKER_TEMPLATE.into(),
                settings: crate::defaults::default_exam_settings(),
                is_default: true,
            },
        )
    })?;
    state.with_connection(|connection| {
        crate::db::taxonomy::create_tag(connection, RESTORE_MARKER_TAG)?;
        crate::db::questions::create(
            connection,
            &QuestionInput {
                question_type: QuestionType::FillBlank,
                stem: text_content("restore-marker-question")?,
                options: Vec::new(),
                answer: QuestionAnswer::Text {
                    value: "marker".into(),
                },
                explanation: None,
                tags: vec![RESTORE_MARKER_TAG.into()],
                subject_id: None,
            },
            None,
        )?;
        let snapshot: ExamItemSnapshot = serde_json::from_value(json!({
            "stem": { "version": 1, "blocks": [{ "type": "text", "text": "restore-marker-exam-item" }] },
            "type": "fill_blank",
            "options": [],
            "answer": { "kind": "text", "value": "marker" },
        }))
        .map_err(AppError::from)?;
        crate::db::exams::create_exam(
            connection,
            &ExamInput {
                title: RESTORE_MARKER_EXAM.into(),
                template_id: Some(template.id),
                settings: template.settings.clone(),
                items: vec![ExamItemInput {
                    question_id: None,
                    points: Some(1.0),
                    snapshot,
                }],
            },
        )?;
        Ok(())
    })
}

fn run_restore_seed(app: &AppHandle, directory: &Path) -> AppResult<RestoreAction> {
    let state = app.state::<AppState>();
    seed_restore_data(&state)?;
    let backup = directory.join("restore-backup.db");
    state.with_connection(|connection| crate::db::backup_database(connection, &backup))?;

    // Change or delete everything the backup contains.
    state.with_connection(|connection| {
        for question in crate::db::questions::all(connection)? {
            crate::db::questions::delete(connection, &[question.id])?;
        }
        for exam in crate::db::exams::list_exams(connection)? {
            crate::db::exams::delete_exam(connection, exam.id)?;
        }
        for template in crate::db::exams::list_templates(connection)? {
            crate::db::exams::delete_template(connection, template.id)?;
        }
        for tag in crate::db::taxonomy::list(connection)?.tags {
            crate::db::taxonomy::delete_tag(connection, tag.id)?;
        }
        crate::db::settings::set(connection, RESTORE_MUTATED_SETTING, "1")?;
        Ok(())
    })?;

    state.restore_database(&backup)?;
    Ok(RestoreAction::Restart)
}

fn wait_for_report(path: &Path, timeout: Duration) -> Option<Value> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Some(line) = text.lines().find(|line| line.starts_with("REPORT ")) {
                if let Ok(value) = serde_json::from_str::<Value>(&line[7..]) {
                    return Some(value);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    None
}

fn check_renderer_report(report: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let mut expect = |condition: bool, message: &str| {
        if !condition {
            problems.push(message.to_string());
        }
    };
    expect(report["hasApi"] == true, "window.api is missing");
    expect(report["created"].is_number(), "question IPC failed");
    expect(
        report["listed"]
            .as_i64()
            .map(|value| value >= 1)
            .unwrap_or(false),
        "question list IPC failed",
    );
    expect(report["deleted"] == 1, "question delete IPC failed");
    expect(report["examCreated"].is_number(), "exam IPC failed");
    expect(report["examDeleted"] == true, "exam delete IPC failed");
    expect(report["savedRecord"].is_number(), "OCR record IPC failed");
    expect(
        report["cancel"] == "OCR 工作已取消",
        "OCR cancellation failed",
    );
    expect(
        report["ocr"]
            .as_str()
            .map(|value| !value.starts_with("ERR"))
            .unwrap_or(false),
        "OCR failed",
    );
    expect(report["ocrProgress"] == true, "OCR progress events missing");
    expect(
        report["unknownChannel"] == "UNKNOWN_CHANNEL",
        "unknown IPC channels are not rejected",
    );
    expect(
        report["invalidInput"] == "INVALID_INPUT",
        "invalid IPC input is not rejected",
    );
    expect(
        report["unsafeUrl"]
            .as_str()
            .map(|value| value.starts_with("rejected"))
            .unwrap_or(false),
        "unsafe URLs are not rejected",
    );
    problems
}

fn run_restore_verify(app: &AppHandle, directory: &Path) -> AppResult<RestoreAction> {
    let state = app.state::<AppState>();
    let mut problems: Vec<String> = Vec::new();

    match state.with_connection(crate::db::questions::all) {
        Ok(questions) => {
            if !questions
                .iter()
                .any(|question| question.tags.iter().any(|tag| tag == RESTORE_MARKER_TAG))
            {
                problems.push("the restored question or its tag is missing".into());
            }
        }
        Err(error) => problems.push(format!(
            "database unavailable after restart: {}",
            error.message
        )),
    }
    match state.with_connection(crate::db::exams::list_exams) {
        Ok(exams) => {
            if !exams.iter().any(|exam| exam.title == RESTORE_MARKER_EXAM) {
                problems.push("the restored exam is missing".into());
            }
        }
        Err(error) => problems.push(format!("exam query failed: {}", error.message)),
    }
    match state.with_connection(crate::db::exams::list_templates) {
        Ok(templates) => {
            if !templates
                .iter()
                .any(|template| template.name == RESTORE_MARKER_TEMPLATE)
            {
                problems.push("the restored template is missing".into());
            }
        }
        Err(error) => problems.push(format!("template query failed: {}", error.message)),
    }
    match state.with_connection(crate::db::taxonomy::list) {
        Ok(taxonomy) => {
            if !taxonomy
                .tags
                .iter()
                .any(|tag| tag.name == RESTORE_MARKER_TAG)
            {
                problems.push("the restored tag is missing".into());
            }
        }
        Err(error) => problems.push(format!("tag query failed: {}", error.message)),
    }
    match state
        .with_connection(|connection| crate::db::settings::get(connection, RESTORE_MUTATED_SETTING))
    {
        Ok(Some(_)) => problems.push("the post-backup change survived the restore".into()),
        Ok(None) => {}
        Err(error) => problems.push(format!("settings query failed: {}", error.message)),
    }
    match state.with_connection(|connection| {
        crate::db::settings::set(connection, "restore_verify_write", "1")?;
        crate::db::settings::get(connection, "restore_verify_write")
    }) {
        Ok(Some(value)) if value == "1" => {}
        Ok(_) => problems.push("the restored database did not keep a write".into()),
        Err(error) => problems.push(format!(
            "the restored database is not writable: {}",
            error.message
        )),
    }

    let log_path = state.paths.user_data.join("smoke.log");
    match wait_for_report(&log_path, Duration::from_secs(120)) {
        Some(report) => problems.extend(check_renderer_report(&report)),
        None => problems.push("the renderer smoke report was not written".into()),
    }

    if problems.is_empty() {
        restore_result(directory, "PASS restore and restart verified");
        Ok(RestoreAction::Finish(0))
    } else {
        let message = problems.join("; ");
        restore_result(directory, &format!("FAIL {message}"));
        Ok(RestoreAction::Finish(1))
    }
}

fn restore_result(directory: &Path, message: &str) {
    let _ = std::fs::write(directory.join("result.txt"), format!("{message}\n"));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("restore.log"))
    {
        use std::io::Write;
        let _ = writeln!(file, "{message}");
    }
}

pub fn smoke_log_path(app: &AppHandle) -> std::path::PathBuf {
    app.state::<AppState>().paths.user_data.join("smoke.log")
}

fn write_line(app: &AppHandle, line: &str) {
    let path = smoke_log_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

pub fn append(app: &AppHandle, message: &str) {
    write_line(app, &format!("LOG {message}"));
}

pub fn report(app: &AppHandle, message: &str) {
    write_line(app, &format!("REPORT {message}"));
}
