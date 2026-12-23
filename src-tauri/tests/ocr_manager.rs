use examify_lib::model::OcrModelConfig;
use examify_lib::ocr::engine::{configure_runtime, development_runtime_library};
use examify_lib::ocr::manager::{ActiveModel, OcrManager, ProgressSink, ResolveModel};
use examify_lib::ocr::preprocess::RgbaImage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The OCR engine keeps ~180 MiB of weights loaded, so the tests that build
/// one run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn model_dir() -> PathBuf {
    repo_root().join("resources/ocr/models/rapid-latex-ocr")
}

fn ensure_runtime() {
    let runtime =
        development_runtime_library().expect("ONNX Runtime library missing; run `pnpm ort:fetch`");
    configure_runtime(&runtime).unwrap();
    assert!(
        model_dir().join("encoder.onnx").is_file(),
        "OCR model missing; run `pnpm models:fetch`"
    );
}

fn active_model() -> ActiveModel {
    ActiveModel {
        model_dir: model_dir(),
        model_version: "test".into(),
        config: OcrModelConfig::default(),
    }
}

fn resolve_active_model() -> Option<ActiveModel> {
    Some(active_model())
}

fn sample_image() -> RgbaImage {
    let path = repo_root().join("ocr-samples/quadratic.png");
    let file = std::io::BufReader::new(std::fs::File::open(&path).expect("open sample png"));
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info().expect("png info");
    let mut buffer = vec![0; reader.output_buffer_size().expect("png buffer size")];
    let info = reader.next_frame(&mut buffer).expect("png frame");
    let bytes = &buffer[..info.buffer_size()];
    let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(bytes),
        png::ColorType::Rgb => {
            for index in (0..bytes.len()).step_by(3) {
                rgba.extend_from_slice(&[bytes[index], bytes[index + 1], bytes[index + 2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for value in bytes {
                rgba.extend_from_slice(&[*value, *value, *value, 255]);
            }
        }
        other => panic!("unsupported PNG color type: {other:?}"),
    }
    RgbaImage {
        data: rgba,
        width: info.width as usize,
        height: info.height as usize,
    }
}

fn quiet_progress() -> ProgressSink {
    Arc::new(|_| {})
}

fn reset_without_a_worker_is_a_noop() {
    let manager = OcrManager::new(Arc::new(|| None), quiet_progress());
    for _ in 0..3 {
        manager.reset().unwrap();
    }
    manager.dispose();
    manager.dispose();
}

fn reset_unloads_the_engine_and_the_manager_stays_usable() {
    let _serial = serial();
    ensure_runtime();
    let manager = OcrManager::new(Arc::new(resolve_active_model), quiet_progress());
    let image = sample_image();

    let first = manager.recognize("first", image.clone()).unwrap();
    assert!(!first.latex.is_empty());

    let started = Instant::now();
    manager.reset().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "reset took {:?}",
        started.elapsed()
    );

    let second = manager.recognize("second", image.clone()).unwrap();
    assert!(!second.latex.is_empty());

    for _ in 0..3 {
        manager.reset().unwrap();
    }
    let third = manager.recognize("third", image).unwrap();
    assert!(!third.latex.is_empty());

    manager.dispose();
}

fn reset_while_a_task_is_running_times_out_then_completes() {
    let _serial = serial();
    ensure_runtime();

    // The worker blocks inside resolve_model for the second task, which lets
    // the test send Reset while the worker is demonstrably busy.
    let block_worker = Arc::new(AtomicBool::new(false));
    let entered = Arc::new((Mutex::new(false), Condvar::new()));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let resolve: ResolveModel = {
        let block_worker = Arc::clone(&block_worker);
        let entered = Arc::clone(&entered);
        let release = Arc::clone(&release);
        Arc::new(move || {
            let on_worker = thread::current().name() == Some("ocr-worker");
            if on_worker && block_worker.load(Ordering::SeqCst) {
                let (lock, cvar) = &*entered;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
                let (lock, cvar) = &*release;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = cvar.wait(released).unwrap();
                }
            }
            Some(active_model())
        })
    };
    let manager = OcrManager::new(resolve, quiet_progress());
    let image = sample_image();
    manager.recognize("warmup", image.clone()).unwrap();

    block_worker.store(true, Ordering::SeqCst);
    thread::scope(|scope| {
        let blocked = scope.spawn(|| manager.recognize("blocked", image));
        {
            let (lock, cvar) = &*entered;
            let mut entered_flag = lock.lock().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !*entered_flag {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(
                    !remaining.is_zero(),
                    "the worker never reached resolve_model"
                );
                let (next, timeout) = cvar.wait_timeout(entered_flag, remaining).unwrap();
                entered_flag = next;
                assert!(!timeout.timed_out() || *entered_flag);
            }
        }

        // The worker cannot answer while it is busy, so the reset must report
        // that the engine release could not be confirmed.
        let error = manager
            .reset_with_timeout(Duration::from_millis(200))
            .unwrap_err();
        assert!(error.message.contains("無法確認"), "{}", error.message);

        {
            let (lock, cvar) = &*release;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }
        block_worker.store(false, Ordering::SeqCst);

        // The queued Reset is processed once the task ends; a retry completes.
        let started = Instant::now();
        manager.reset().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "retry took {:?}",
            started.elapsed()
        );

        // The retry reset cancels the task that was still running.
        match blocked.join().unwrap() {
            Ok(_) => {}
            Err(error) => assert_eq!(error.code, "OCR_CANCELLED", "{}", error.message),
        }
    });

    // The engine is rebuilt on demand after the reset.
    let after = manager.recognize("after", sample_image()).unwrap();
    assert!(!after.latex.is_empty());
    manager.dispose();
}

fn a_panicking_worker_is_replaced_on_the_next_task() {
    let _serial = serial();
    ensure_runtime();

    let poison = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let resolve: ResolveModel = {
        let poison = Arc::clone(&poison);
        let calls = Arc::clone(&calls);
        Arc::new(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            if poison.load(Ordering::SeqCst) && thread::current().name() == Some("ocr-worker") {
                panic!("simulated worker crash");
            }
            Some(active_model())
        })
    };
    let manager = OcrManager::new(resolve, quiet_progress());
    manager.recognize("warmup", sample_image()).unwrap();

    poison.store(true, Ordering::SeqCst);
    let failed = manager.recognize("poisoned", sample_image());
    assert!(failed.is_err());

    poison.store(false, Ordering::SeqCst);
    let recovered = manager.recognize("recovered", sample_image()).unwrap();
    assert!(!recovered.latex.is_empty());
    manager.dispose();
}

/// The tests share one ONNX Runtime and are serialized by `SERIAL`, so this
/// harness runs them in order. On macOS it then leaves without the C++
/// static teardown that aborts in ONNX Runtime 1.22
/// (microsoft/onnxruntime#24579, fixed upstream in 1.24.1); `_exit` also skips
/// the `__cxa_atexit` handlers that `std::process::exit` would run.
fn main() {
    let tests: [(&str, fn()); 4] = [
        (
            "reset_without_a_worker_is_a_noop",
            reset_without_a_worker_is_a_noop,
        ),
        (
            "reset_unloads_the_engine_and_the_manager_stays_usable",
            reset_unloads_the_engine_and_the_manager_stays_usable,
        ),
        (
            "reset_while_a_task_is_running_times_out_then_completes",
            reset_while_a_task_is_running_times_out_then_completes,
        ),
        (
            "a_panicking_worker_is_replaced_on_the_next_task",
            a_panicking_worker_is_replaced_on_the_next_task,
        ),
    ];
    for (name, test) in tests {
        println!("test {name} ...");
        test();
        println!("test {name} ... ok");
    }

    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn _exit(code: i32) -> !;
        }
        unsafe { _exit(0) }
    }
}
