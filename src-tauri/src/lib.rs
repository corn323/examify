pub mod commands;
pub mod db;
pub mod defaults;
pub mod error;
pub mod model;
pub mod ocr;
pub mod paths;
pub mod smoke;
pub mod state;
pub mod validation;

use crate::ocr::manager::{ActiveModel, OcrManager};
use crate::ocr::models::OcrModelStore;
use crate::paths::{find_existing_user_data_directory, resolve_app_paths};
use crate::state::AppState;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, RunEvent};

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();

    let app_data_dir = app.path().app_data_dir()?;
    let config_dir = app.path().config_dir()?;
    let mut search_roots: Vec<PathBuf> = vec![config_dir];
    if let Some(parent) = app_data_dir.parent() {
        let parent = parent.to_path_buf();
        if !search_roots.contains(&parent) {
            search_roots.push(parent);
        }
    }

    let smoke = smoke::is_smoke();
    let restore_test_dir = if smoke {
        smoke::restore_test_dir()
    } else {
        None
    };
    let user_data = if smoke {
        let dir = match &restore_test_dir {
            Some(directory) => directory.join("data"),
            None => std::env::temp_dir().join("examify-smoke"),
        };
        // A restore/restart run keeps its data between the two launches; every
        // other smoke run starts clean.
        let resuming = restore_test_dir
            .as_ref()
            .map(|directory| directory.join("phase.txt").is_file())
            .unwrap_or(false);
        if !resuming {
            let _ = std::fs::remove_dir_all(&dir);
        }
        std::fs::create_dir_all(&dir)?;
        dir
    } else {
        find_existing_user_data_directory(&app_data_dir, &search_roots)
            .unwrap_or_else(|| app_data_dir.clone())
    };

    let search_roots = if smoke { Vec::new() } else { search_roots };
    let paths = resolve_app_paths(
        user_data,
        app_data_dir,
        search_roots,
        bundled_models_dir(app),
    );

    // OCR is optional at startup: a missing or unloadable ONNX Runtime must not
    // prevent the rest of the app from opening. The OCR commands report the
    // error when the user actually asks for recognition.
    match bundled_ort_library(app) {
        Some(library) => {
            if let Err(error) = crate::ocr::engine::configure_runtime(&library) {
                eprintln!(
                    "ONNX Runtime unavailable ({}): {}",
                    library.display(),
                    error.message
                );
            }
        }
        None => eprintln!(
            "ONNX Runtime library not found for {}; OCR will be unavailable",
            crate::ocr::engine::runtime_target()
        ),
    }

    let connection = db::open_application_database(&paths.database_file)?;
    let model_store = OcrModelStore::new(
        paths.ocr_models_bundled_dir.clone(),
        paths.ocr_models_user_dir.clone(),
    );
    let resolve_store = model_store.clone();
    let resolve_model = Arc::new(move || {
        resolve_store
            .resolve("rapid-latex-ocr")
            .map(|resolved| ActiveModel {
                model_dir: resolved.directory,
                model_version: resolved.manifest.version,
                config: resolved.manifest.config.clone().unwrap_or_default(),
            })
    });
    let progress_handle = handle.clone();
    let on_progress = Arc::new(move |event: model::OcrProgressEvent| {
        let _ = progress_handle.emit(
            "api:event",
            serde_json::json!({ "event": "ocr:progress", "payload": event }),
        );
    });
    let ocr = OcrManager::new(resolve_model, on_progress);
    let state = AppState {
        paths,
        db: Mutex::new(Some(connection)),
        ocr,
        model_store,
    };

    commands::seed_templates(&state)?;
    if !smoke {
        commands::auto_import_legacy(&state)?;
    }
    app.manage(state);
    smoke::install(&handle);

    if let Some(window) = app.get_webview_window("main") {
        let saved_theme = app
            .state::<AppState>()
            .with_connection(|connection| db::settings::get(connection, "app_theme"))
            .ok()
            .flatten();
        let background = if saved_theme.as_deref() == Some("light") {
            tauri::window::Color(233, 232, 225, 255)
        } else {
            tauri::window::Color(37, 44, 40, 255)
        };
        let _ = window.set_background_color(Some(background));

        let event_handle = handle.clone();
        window.on_window_event(move |event| match event {
            tauri::WindowEvent::Resized(_) => {
                if let Some(window) = event_handle.get_webview_window("main") {
                    if let Ok(maximized) = window.is_maximized() {
                        let _ = event_handle.emit(
                            "api:event",
                            serde_json::json!({ "event": "window:maximized", "payload": maximized }),
                        );
                    }
                }
            }
            #[cfg(target_os = "macos")]
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Some(window) = event_handle.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            _ => {}
        });
    }

    Ok(())
}

fn bundled_models_dir(app: &tauri::App) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidate = resource_dir.join("ocr").join("models");
        if candidate.is_dir() {
            return candidate;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("resources")
        .join("ocr")
        .join("models")
}

fn bundled_ort_library(app: &tauri::App) -> Option<PathBuf> {
    use crate::ocr::engine::{runtime_library_name, runtime_target};
    let relative = PathBuf::from("onnxruntime")
        .join(runtime_target())
        .join(runtime_library_name());
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidate = resource_dir.join(&relative);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let development = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("resources")
        .join(&relative);
    development.is_file().then_some(development)
}

/// Leaves the process immediately, without running C++ static destructors.
/// Only used on macOS after OCR and the database have been shut down.
#[cfg(target_os = "macos")]
fn exit_without_cpp_teardown(code: i32) -> ! {
    extern "C" {
        fn _exit(code: i32) -> !;
    }
    unsafe { _exit(code) }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq, Eq)]
enum ExitPlan {
    /// Shut down and leave immediately without C++ teardown, with this code.
    LeaveNow(i32),
    /// Shut down and let Tauri's own restart handler spawn the replacement.
    DeferToTauriRestart,
}

/// `ExitRequestApi::prevent_exit` is a no-op for restart requests in Tauri
/// 2.13.1, so a restart whose replacement could not be spawned must be left
/// to Tauri's own handler instead of leaving the process first.
///
/// Once the replacement is running the restart is a successful exit: Tauri's
/// own `process::restart` also ends the old process with `exit(0)`, and
/// passing the internal `RESTART_EXIT_CODE` (`i32::MAX`) to the OS would
/// surface as exit status 255. Ordinary exits keep their requested code.
#[cfg(any(target_os = "macos", test))]
fn plan_after_exit_request(code: Option<i32>, relaunched: bool) -> ExitPlan {
    match code {
        Some(tauri::RESTART_EXIT_CODE) if relaunched => ExitPlan::LeaveNow(0),
        Some(tauri::RESTART_EXIT_CODE) => ExitPlan::DeferToTauriRestart,
        other => ExitPlan::LeaveNow(other.unwrap_or(0)),
    }
}

/// Spawns the replacement process for a restart without the `exit(0)` that
/// `tauri::process::restart` performs afterwards. Mirrors Tauri's macOS
/// LaunchServices handling so the new instance does not inherit our stdio.
/// Returns whether a replacement process was started.
#[cfg(target_os = "macos")]
fn relaunch_after_restart() -> bool {
    use std::ffi::OsStr;
    use std::process::{Command, Stdio};

    let Ok(executable) = std::env::current_exe() else {
        eprintln!("[lifecycle] restart: could not locate the executable");
        return false;
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();

    if let Some(contents) = executable
        .parent()
        .filter(|macos| macos.file_name() == Some(OsStr::new("MacOS")))
        .and_then(|macos| macos.parent())
        .filter(|contents| contents.file_name() == Some(OsStr::new("Contents")))
    {
        if let Some(bundle_root) = contents.parent() {
            match Command::new("/usr/bin/open")
                .arg("-n")
                .arg("-g")
                .arg(bundle_root)
                .arg("--args")
                .args(&args)
                .stdin(Stdio::null())
                .output()
            {
                Ok(output) if output.status.success() => return true,
                Ok(output) => eprintln!(
                    "[lifecycle] restart via LaunchServices failed ({}): {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
                Err(error) => eprintln!("[lifecycle] restart via LaunchServices failed: {error}"),
            }
        }
    }

    match Command::new(&executable)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => true,
        Err(error) => {
            eprintln!("[lifecycle] restart failed: {error}");
            false
        }
    }
}

/// Restarts from an IPC command. On macOS the replacement is spawned first,
/// so a failed relaunch can be reported to the user while the app keeps
/// running with its database still open.
pub fn restart_app(app: &tauri::AppHandle) -> crate::error::AppResult<()> {
    #[cfg(target_os = "macos")]
    {
        // Release the single-instance lock before the replacement starts,
        // otherwise the new instance would see this one and exit.
        tauri_plugin_single_instance::destroy(app);
        if !relaunch_after_restart() {
            return Err(crate::error::AppError::handler(
                "無法重新啟動應用程式，目前視窗將繼續運作。請手動重新開啟 Examify Studio。",
            ));
        }
        app.exit(0);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        app.restart();
    }
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    if !smoke::is_smoke() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::api_invoke,
            commands::ocr_recognize_raw,
            commands::open_external_url,
            commands::smoke_report
        ])
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                let _ = webview.window().show();
            }
        })
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("error while building Examify Studio");

    // Set when a restart could not be relaunched by us and Tauri's own Exit
    // handler is about to spawn the replacement: the Exit event must not
    // leave the process before that happens.
    #[cfg(target_os = "macos")]
    let mut restart_pending = false;
    app.run(move |app_handle, event| match event {
        RunEvent::ExitRequested { code, .. } => {
            #[cfg(target_os = "macos")]
            {
                if code == Some(tauri::RESTART_EXIT_CODE) {
                    // Release the single-instance lock before the replacement
                    // starts, otherwise it would see this instance and exit.
                    tauri_plugin_single_instance::destroy(app_handle);
                }
                let shutdown = || {
                    if let Some(state) = app_handle.try_state::<AppState>() {
                        state.shutdown();
                    }
                };
                shutdown();
                let relaunched =
                    code == Some(tauri::RESTART_EXIT_CODE) && (relaunch_after_restart());
                match plan_after_exit_request(code, relaunched) {
                    ExitPlan::LeaveNow(exit_code) => {
                        // ONNX Runtime 1.22 aborts in its C++ static
                        // destructors on macOS (microsoft/onnxruntime#24579,
                        // fixed upstream in 1.24.1). OCR and the database are
                        // closed, so skip the remaining C++ teardown.
                        exit_without_cpp_teardown(exit_code);
                    }
                    ExitPlan::DeferToTauriRestart => {
                        eprintln!("[lifecycle] relaunch failed; leaving the restart to Tauri");
                        restart_pending = true;
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = code;
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.shutdown();
                }
            }
        }
        RunEvent::Exit => {
            #[cfg(target_os = "macos")]
            if !restart_pending {
                // Fallback for paths that reach Exit without ExitRequested.
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.shutdown();
                }
                exit_without_cpp_teardown(0);
            }
            // Shutdown is idempotent; on the deferred-restart path Tauri
            // spawns the replacement right after this callback returns.
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.shutdown();
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            if !has_visible_windows {
                if let Some(window) = app_handle.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relaunched_restart_leaves_successfully_without_cpp_teardown() {
        assert_eq!(
            plan_after_exit_request(Some(tauri::RESTART_EXIT_CODE), true),
            ExitPlan::LeaveNow(0)
        );
    }

    #[test]
    fn a_restart_without_relaunch_is_left_to_tauri() {
        assert_eq!(
            plan_after_exit_request(Some(tauri::RESTART_EXIT_CODE), false),
            ExitPlan::DeferToTauriRestart
        );
    }

    #[test]
    fn normal_exits_keep_their_requested_code() {
        assert_eq!(plan_after_exit_request(None, false), ExitPlan::LeaveNow(0));
        assert_eq!(
            plan_after_exit_request(Some(0), false),
            ExitPlan::LeaveNow(0)
        );
        assert_eq!(
            plan_after_exit_request(Some(1), false),
            ExitPlan::LeaveNow(1)
        );
    }
}
