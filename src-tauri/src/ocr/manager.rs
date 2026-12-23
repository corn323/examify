use super::engine::{LatexOcrEngine, OcrEnginePaths, CANCELLED_CODE};
use super::preprocess::RgbaImage;
use crate::error::{AppError, AppResult};
use crate::model::{OcrModelConfig, OcrProgressEvent, OcrResult};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const TASK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const RESET_TIMEOUT: Duration = Duration::from_secs(60);

fn trace(message: &str) {
    if std::env::var("QUIZ_OCR_TRACE")
        .map(|value| value == "1")
        .unwrap_or(false)
    {
        eprintln!("[ocr] {message}");
    }
}

#[derive(Clone)]
pub struct ActiveModel {
    pub model_dir: PathBuf,
    pub model_version: String,
    pub config: OcrModelConfig,
}

pub type ResolveModel = Arc<dyn Fn() -> Option<ActiveModel> + Send + Sync>;
pub type ProgressSink = Arc<dyn Fn(OcrProgressEvent) + Send + Sync>;

enum OcrCommand {
    Recognize {
        task_id: String,
        image: Arc<RgbaImage>,
        reply: Sender<AppResult<OcrResult>>,
    },
    Reset {
        reply: Sender<()>,
    },
    Shutdown,
}

struct ManagerInner {
    sender: Option<Sender<OcrCommand>>,
    handle: Option<JoinHandle<()>>,
}

pub struct OcrManager {
    inner: Mutex<ManagerInner>,
    cancelled: Arc<Mutex<HashSet<String>>>,
    shutdown: Arc<AtomicBool>,
    reset_requested: Arc<AtomicBool>,
    resolve_model: ResolveModel,
    on_progress: ProgressSink,
    disposed: AtomicBool,
}

/// Drops the tracked worker if it has already ended, so a crashed worker is
/// replaced by the next task instead of making every send fail forever.
fn reap_finished_worker(inner: &mut ManagerInner) {
    let finished = inner
        .handle
        .as_ref()
        .map(|handle| handle.is_finished())
        .unwrap_or(false);
    if finished {
        inner.sender = None;
        if let Some(handle) = inner.handle.take() {
            let _ = handle.join();
        }
    }
}

impl OcrManager {
    pub fn new(resolve_model: ResolveModel, on_progress: ProgressSink) -> Self {
        Self {
            inner: Mutex::new(ManagerInner {
                sender: None,
                handle: None,
            }),
            cancelled: Arc::new(Mutex::new(HashSet::new())),
            shutdown: Arc::new(AtomicBool::new(false)),
            reset_requested: Arc::new(AtomicBool::new(false)),
            resolve_model,
            on_progress,
            disposed: AtomicBool::new(false),
        }
    }

    fn ensure_worker(&self) -> AppResult<()> {
        let mut inner = self.inner.lock().expect("ocr manager lock");
        reap_finished_worker(&mut inner);
        if inner.sender.is_some() {
            return Ok(());
        }
        if self.disposed.load(Ordering::SeqCst) {
            return Err(AppError::handler("OCR 服務已關閉"));
        }
        let (sender, receiver) = channel::<OcrCommand>();
        let cancelled = Arc::clone(&self.cancelled);
        let shutdown = Arc::clone(&self.shutdown);
        let reset_requested = Arc::clone(&self.reset_requested);
        let resolve_model = Arc::clone(&self.resolve_model);
        let on_progress = Arc::clone(&self.on_progress);
        let handle = std::thread::Builder::new()
            .name("ocr-worker".into())
            .spawn(move || {
                worker_loop(
                    receiver,
                    cancelled,
                    shutdown,
                    reset_requested,
                    resolve_model,
                    on_progress,
                )
            })
            .map_err(|error| AppError::handler(format!("OCR 服務無法啟動：{error}")))?;
        inner.sender = Some(sender);
        inner.handle = Some(handle);
        Ok(())
    }

    pub fn recognize(&self, task_id: &str, image: RgbaImage) -> AppResult<OcrResult> {
        if self.disposed.load(Ordering::SeqCst) {
            return Err(AppError::handler("OCR 服務已關閉"));
        }
        if (self.resolve_model)().is_none() {
            return Err(AppError::handler(
                "OCR 模型尚未安裝，請至設定頁面安裝或匯入模型。",
            ));
        }
        let image = Arc::new(image);
        let mut attempts = 0;
        loop {
            attempts += 1;
            let (reply, receiver) = channel::<AppResult<OcrResult>>();
            let mut command = OcrCommand::Recognize {
                task_id: task_id.to_string(),
                image: Arc::clone(&image),
                reply,
            };
            // A worker that died between the liveness check and the send is
            // replaced, and the same command (with its reply channel) retried.
            let mut send_attempts = 0;
            loop {
                send_attempts += 1;
                self.ensure_worker()?;
                let mut inner = self.inner.lock().expect("ocr manager lock");
                let sender = inner
                    .sender
                    .as_ref()
                    .ok_or_else(|| AppError::handler("OCR 服務無法啟動"))?;
                match sender.send(command) {
                    Ok(()) => break,
                    Err(std::sync::mpsc::SendError(returned)) => {
                        command = returned;
                        let _ = self.release_dead_worker(&mut inner);
                        drop(inner);
                        if send_attempts >= 3 {
                            return Err(AppError::handler("OCR 服務無法啟動"));
                        }
                    }
                }
            }

            match receiver.recv_timeout(TASK_TIMEOUT) {
                Ok(result) => return result,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    self.cancel(task_id);
                    return Err(AppError::handler("OCR 處理逾時"));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    // The worker died without answering; replace it and run
                    // the task once more instead of failing the user's OCR.
                    let mut inner = self.inner.lock().expect("ocr manager lock");
                    let _ = self.release_dead_worker(&mut inner);
                    drop(inner);
                    if attempts >= 2 {
                        return Err(AppError::handler("OCR 服務意外結束"));
                    }
                }
            }
        }
    }

    pub fn cancel(&self, task_id: &str) {
        if let Ok(mut set) = self.cancelled.lock() {
            set.insert(task_id.to_string());
        }
    }

    /// Unloads the OCR engine while keeping the worker alive for the next
    /// task. Returns only once the worker confirmed that the engine (and its
    /// ONNX Runtime sessions) were dropped, so callers that replace files the
    /// engine may still be reading can abort on error.
    pub fn reset(&self) -> AppResult<()> {
        self.reset_with_timeout(RESET_TIMEOUT)
    }

    pub fn reset_with_timeout(&self, timeout: Duration) -> AppResult<()> {
        let mut inner = self.inner.lock().expect("ocr manager lock");
        reap_finished_worker(&mut inner);
        let Some(sender) = inner.sender.as_ref() else {
            // No worker has been started: nothing can hold the engine.
            return Ok(());
        };
        let (reply, receiver) = channel::<()>();
        // A running inference checks this flag and cancels itself, so the
        // queued Reset is reached quickly instead of after a full OCR task.
        self.reset_requested.store(true, Ordering::SeqCst);
        let sent = sender.send(OcrCommand::Reset { reply }).is_ok();
        if !sent {
            self.reset_requested.store(false, Ordering::SeqCst);
            return self.release_dead_worker(&mut inner);
        }
        let outcome = receiver.recv_timeout(timeout);
        self.reset_requested.store(false, Ordering::SeqCst);
        match outcome {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(AppError::handler(
                "OCR 服務仍在處理工作，無法確認模型已釋放，請稍後再試",
            )),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // The worker ended without answering: join it before claiming
                // the engine is gone.
                self.release_dead_worker(&mut inner)
            }
        }
    }

    fn release_dead_worker(&self, inner: &mut ManagerInner) -> AppResult<()> {
        inner.sender = None;
        match inner.handle.take().map(|handle| handle.join()) {
            Some(Err(_)) => Err(AppError::handler("OCR 服務異常結束")),
            _ => Ok(()),
        }
    }

    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        self.shutdown.store(true, Ordering::SeqCst);
        let mut inner = self.inner.lock().expect("ocr manager lock");
        if let Some(sender) = inner.sender.take() {
            trace("dispose: sending shutdown");
            let _ = sender.send(OcrCommand::Shutdown);
            if let Some(handle) = inner.handle.take() {
                let _ = handle.join();
            }
            trace("dispose: worker joined");
        }
    }
}

fn worker_loop(
    receiver: Receiver<OcrCommand>,
    cancelled: Arc<Mutex<HashSet<String>>>,
    shutdown: Arc<AtomicBool>,
    reset_requested: Arc<AtomicBool>,
    resolve_model: ResolveModel,
    on_progress: ProgressSink,
) {
    let mut engine: Option<LatexOcrEngine> = None;
    let mut engine_key: Option<(PathBuf, String)> = None;
    // Session weights are ~180 MiB plus ONNX Runtime arenas. Give the user a
    // warm window between OCR runs, then hand the memory back.
    let idle_timeout = std::env::var("QUIZ_OCR_IDLE_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(60));

    loop {
        let command = match receiver.recv_timeout(idle_timeout) {
            Ok(command) => command,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if engine.take().is_some() {
                    engine_key = None;
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match command {
            OcrCommand::Recognize {
                task_id,
                image,
                reply,
            } => {
                let was_cancelled = cancelled
                    .lock()
                    .map(|mut set| set.remove(&task_id))
                    .unwrap_or(false);
                if was_cancelled || shutdown.load(Ordering::SeqCst) {
                    on_progress(OcrProgressEvent::new(task_id, "cancelled"));
                    let _ = reply.send(Err(AppError::new(CANCELLED_CODE, "OCR 工作已取消")));
                    continue;
                }
                let Some(model) = resolve_model() else {
                    let _ = reply.send(Err(AppError::handler(
                        "OCR 模型尚未安裝，請至設定頁面安裝或匯入模型。",
                    )));
                    continue;
                };

                let key = (model.model_dir.clone(), model.model_version.clone());
                let needs_reload = engine.is_none() || engine_key.as_ref() != Some(&key);
                if needs_reload {
                    on_progress(OcrProgressEvent::new(task_id.clone(), "loading-model"));
                    match LatexOcrEngine::create(
                        &OcrEnginePaths::in_model_dir(&model.model_dir),
                        &model.config,
                    ) {
                        Ok(created) => {
                            engine = Some(created);
                            engine_key = Some(key);
                        }
                        Err(error) => {
                            engine = None;
                            engine_key = None;
                            let _ = reply.send(Err(AppError::handler(format!(
                                "OCR 模型載入失敗：{}",
                                error.message
                            ))));
                            continue;
                        }
                    }
                }

                let Some(active_engine) = engine.as_mut() else {
                    let _ = reply.send(Err(AppError::handler("OCR 模型尚未載入")));
                    continue;
                };

                let cancelled_for_task = Arc::clone(&cancelled);
                let shutdown_for_task = Arc::clone(&shutdown);
                let reset_for_task = Arc::clone(&reset_requested);
                let progress = Arc::clone(&on_progress);
                let progress_task = task_id.clone();
                let mut on_engine_progress = |stage: &'static str, step: u32, max_steps: u32| {
                    progress(
                        OcrProgressEvent::new(progress_task.clone(), stage)
                            .with_steps(step, max_steps),
                    );
                };
                let should_cancel = || {
                    shutdown_for_task.load(Ordering::SeqCst)
                        || reset_for_task.load(Ordering::SeqCst)
                        || cancelled_for_task
                            .lock()
                            .map(|set| set.contains(&task_id))
                            .unwrap_or(false)
                };

                let result =
                    active_engine.recognize(&image, &should_cancel, &mut on_engine_progress);
                if let Ok(mut set) = cancelled.lock() {
                    set.remove(&task_id);
                }
                match result {
                    Ok(result) => {
                        on_progress(OcrProgressEvent::new(task_id.clone(), "done"));
                        let _ = reply.send(Ok(OcrResult {
                            task_id,
                            latex: result.latex,
                            elapsed_ms: result.elapsed_ms,
                            model_version: model.model_version,
                        }));
                    }
                    Err(error) => {
                        if error.code == CANCELLED_CODE {
                            on_progress(OcrProgressEvent::new(task_id, "cancelled"));
                        } else {
                            on_progress(
                                OcrProgressEvent::new(task_id, "error")
                                    .with_message(error.message.clone()),
                            );
                        }
                        let _ = reply.send(Err(error));
                    }
                }
            }
            OcrCommand::Reset { reply } => {
                engine = None;
                engine_key = None;
                let _ = reply.send(());
            }
            OcrCommand::Shutdown => {
                trace("worker: shutdown received");
                break;
            }
        }
    }
    trace("worker: dropping engine");
    drop(engine);
    trace("worker: engine dropped");
}
