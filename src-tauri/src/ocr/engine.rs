use super::postprocess::post_process_latex;
use super::preprocess::{
    argmax, crop_to_content, minmax_size, resize_for_loop, to_tensor, RgbaImage,
};
use super::tokenizer::{LatexTokenizer, TokenizerFile};
use crate::error::{AppError, AppResult};
use crate::model::OcrModelConfig;
use ort::environment::Environment;
use ort::ep::CPU;
use ort::memory::Allocator;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

pub const CANCELLED_CODE: &str = "OCR_CANCELLED";

#[derive(Debug, Clone)]
pub struct OcrEnginePaths {
    pub image_resizer: PathBuf,
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub tokenizer: PathBuf,
}

impl OcrEnginePaths {
    pub fn in_model_dir(model_dir: &Path) -> Self {
        Self {
            image_resizer: model_dir.join("image_resizer.onnx"),
            encoder: model_dir.join("encoder.onnx"),
            decoder: model_dir.join("decoder.onnx"),
            tokenizer: model_dir.join("tokenizer.json"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OcrEngineResult {
    pub latex: String,
    pub elapsed_ms: f64,
    pub preprocess_ms: f64,
    pub decode_steps: u32,
}

static RUNTIME_LIBRARY: OnceLock<PathBuf> = OnceLock::new();

/// Target triple whose ONNX Runtime build matches this executable.
pub fn runtime_target() -> &'static str {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else {
        ""
    }
}

/// File name of the ONNX Runtime shared library on this platform.
pub fn runtime_library_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// ONNX Runtime library fetched into the repository for tests and `tauri dev`.
pub fn development_runtime_library() -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("resources")
        .join("onnxruntime")
        .join(runtime_target())
        .join(runtime_library_name());
    path.is_file().then_some(path)
}

/// Points `ort` at the ONNX Runtime shared library shipped next to the app.
/// Must be called before the first OCR engine is created.
pub fn configure_runtime(path: &Path) -> AppResult<()> {
    if !path.is_file() {
        return Err(AppError::new(
            "OCR_RUNTIME_ERROR",
            format!("找不到 ONNX Runtime 函式庫：{}", path.display()),
        ));
    }
    if let Some(existing) = RUNTIME_LIBRARY.get() {
        return if existing == path {
            Ok(())
        } else {
            Err(AppError::new(
                "OCR_RUNTIME_ERROR",
                "ONNX Runtime 已從其他路徑載入，無法重新設定",
            ))
        };
    }
    let _ = RUNTIME_LIBRARY.set(path.to_path_buf());
    Ok(())
}

fn environment() -> AppResult<Environment> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    // With `load-dynamic` there is no runtime to fall back to: touching the
    // `ort` API without a loaded library would panic instead of reporting a
    // useful error, so refuse to continue until the bundled library is set.
    let Some(path) = RUNTIME_LIBRARY.get() else {
        return Err(AppError::new(
            "OCR_RUNTIME_ERROR",
            "ONNX Runtime 尚未載入，OCR 無法使用",
        ));
    };
    let env = ort::init_from(path)
        .map_err(|error| AppError::new("OCR_RUNTIME_ERROR", error.to_string()))?
        .with_name("examify")
        .build()
        .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
    let _ = ENV.set(env.clone());
    Ok(ENV.get().cloned().unwrap_or(env))
}

fn ensure_file(path: &Path) -> AppResult<()> {
    if !path.is_file() {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(AppError::handler(format!("找不到 OCR 模型檔案：{name}")));
    }
    Ok(())
}

fn check_cancel(should_cancel: &dyn Fn() -> bool) -> AppResult<()> {
    if should_cancel() {
        return Err(AppError::new(CANCELLED_CODE, "OCR 工作已取消"));
    }
    Ok(())
}

fn to_app_error<E: std::fmt::Display>(error: E) -> AppError {
    AppError::new("OCR_ENGINE_ERROR", error.to_string())
}

fn inference_threads() -> usize {
    let cores = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    (cores / 2).clamp(1, 4)
}

fn bool_tensor(shape: [usize; 2], values: &[bool]) -> AppResult<Tensor<bool>> {
    let allocator = Allocator::default();
    let mut tensor = Tensor::<bool>::new(&allocator, shape)
        .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
    {
        let (_, data) = tensor
            .try_extract_tensor_mut::<bool>()
            .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
        data.copy_from_slice(values);
    }
    Ok(tensor)
}

pub struct LatexOcrEngine {
    resizer: Session,
    encoder: Session,
    decoder: Session,
    tokenizer: LatexTokenizer,
    config: OcrModelConfig,
}

impl LatexOcrEngine {
    pub fn create(paths: &OcrEnginePaths, config: &OcrModelConfig) -> AppResult<Self> {
        ensure_file(&paths.image_resizer)?;
        ensure_file(&paths.encoder)?;
        ensure_file(&paths.decoder)?;
        ensure_file(&paths.tokenizer)?;

        let env = environment()?;
        let threads = inference_threads();
        // Dynamic image shapes make ONNX Runtime's memory pattern hold on to
        // per-shape arenas; it can be disabled to trade a little speed for a
        // lower peak.
        let memory_pattern = std::env::var("QUIZ_OCR_MEMORY_PATTERN")
            .map(|value| value == "1")
            .unwrap_or(false);
        let build = |path: &Path| -> AppResult<Session> {
            let builder = Session::builder(&env).map_err(to_app_error)?;
            // Built against the API-21 surface on purpose: `ort` only sets ONNX
            // Runtime's automatic EP selection policy (MaxEfficiency) when the
            // `api-22` feature is enabled. That policy's POSIX device discovery
            // can return an empty list on Linux/macOS, which aborts inside ONNX
            // Runtime (`std::vector<const OrtEpDevice*>::front()` assertion,
            // and the equivalent PreferCPU assertion). No policy is set here,
            // so every session uses the explicitly registered CPU provider.
            let builder = builder
                .with_execution_providers([CPU::default()
                    .with_arena_allocator(true)
                    .build()
                    .error_on_failure()])
                .map_err(to_app_error)?;
            let builder = builder
                .with_optimization_level(GraphOptimizationLevel::All)
                .map_err(to_app_error)?;
            let builder = builder
                .with_memory_pattern(memory_pattern)
                .map_err(to_app_error)?;
            let mut builder = builder.with_intra_threads(threads).map_err(to_app_error)?;
            builder.commit_from_file(path).map_err(to_app_error)
        };
        let resizer = build(&paths.image_resizer)?;
        let encoder = build(&paths.encoder)?;
        let decoder = build(&paths.decoder)?;

        let tokenizer_text = std::fs::read_to_string(&paths.tokenizer)?;
        let tokenizer_file: TokenizerFile = serde_json::from_str(&tokenizer_text)?;
        Ok(Self {
            resizer,
            encoder,
            decoder,
            tokenizer: LatexTokenizer::new(tokenizer_file),
            config: config.clone(),
        })
    }

    pub fn recognize(
        &mut self,
        image: &RgbaImage,
        should_cancel: &dyn Fn() -> bool,
        on_progress: &mut dyn FnMut(&'static str, u32, u32),
    ) -> AppResult<OcrEngineResult> {
        let started = Instant::now();

        let cropped = crop_to_content(image)?;
        let initial = minmax_size(&cropped, &self.config);

        let mut ratio = 1.0f64;
        let mut width = initial.width;
        let mut height = initial.height;
        let mut prepared = initial.clone();
        for _ in 0..10 {
            check_cancel(should_cancel)?;
            height = (height as f64 * ratio) as usize;
            prepared = resize_for_loop(&initial, ratio, width, height, &self.config);
            let tensor = to_tensor(&prepared);
            let probs = self.run_resizer(tensor, prepared.width, prepared.height)?;
            let bucket = argmax(&probs);
            width = (bucket + 1) * 32;
            if width == prepared.width {
                break;
            }
            ratio = width as f64 / prepared.width as f64;
        }

        let preprocess_ms = started.elapsed().as_secs_f64() * 1000.0;
        on_progress("preprocessing", 0, self.config.max_seq_len as u32);
        check_cancel(should_cancel)?;

        let encoder_input = Tensor::from_array((
            [1usize, 1, prepared.height, prepared.width],
            to_tensor(&prepared),
        ))
        .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
        let encoder_outputs = self
            .encoder
            .run(ort::inputs!["input" => encoder_input])
            .map_err(to_app_error)?;
        let context = encoder_outputs
            .get("output")
            .ok_or_else(|| AppError::handler("OCR 編碼器沒有輸出"))?;

        let mut ids: Vec<i64> = vec![self.config.bos_token];
        let mut mask: Vec<bool> = vec![true];
        let mut decode_steps = 0u32;

        for step in 0..self.config.max_seq_len {
            check_cancel(should_cancel)?;
            let window_start = ids.len().saturating_sub(self.config.max_seq_len);
            let window_ids: Vec<i64> = ids[window_start..].to_vec();
            let window_mask: Vec<bool> = mask[window_start..].to_vec();
            let sequence_length = window_ids.len();

            let x_tensor = Tensor::from_array(([1usize, sequence_length], window_ids))
                .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
            let mask_tensor = bool_tensor([1, sequence_length], &window_mask)?;

            let vocabulary_size;
            let best;
            {
                let outputs = self
                    .decoder
                    .run(ort::inputs!["x" => x_tensor, "mask" => mask_tensor, "context" => context])
                    .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
                let logits = outputs
                    .get("output")
                    .ok_or_else(|| AppError::handler("OCR 解碼器沒有輸出"))?;
                let (shape, data) = logits
                    .try_extract_tensor::<f32>()
                    .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
                vocabulary_size = shape.get(2).copied().unwrap_or(8000) as usize;
                let offset = (sequence_length - 1) * vocabulary_size;
                let mut best_index = 0usize;
                let mut best_value = f32::NEG_INFINITY;
                for index in 0..vocabulary_size {
                    let value = data
                        .get(offset + index)
                        .copied()
                        .unwrap_or(f32::NEG_INFINITY);
                    if value > best_value {
                        best_value = value;
                        best_index = index;
                    }
                }
                best = best_index as i64;
            }
            let _ = vocabulary_size;

            ids.push(best);
            mask.push(true);
            decode_steps += 1;
            on_progress(
                "recognizing",
                step as u32 + 1,
                self.config.max_seq_len as u32,
            );
            if best == self.config.eos_token {
                break;
            }
        }

        let latex = post_process_latex(&self.tokenizer.decode(&ids[1..]));
        if latex.is_empty() {
            return Err(AppError::handler(
                "無法從圖片辨識出公式，請嘗試重新裁切或使用更清晰的圖片。",
            ));
        }
        Ok(OcrEngineResult {
            latex,
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            preprocess_ms,
            decode_steps,
        })
    }

    fn run_resizer(
        &mut self,
        tensor: Vec<f32>,
        width: usize,
        height: usize,
    ) -> AppResult<Vec<f32>> {
        let input = Tensor::from_array(([1usize, 1, height, width], tensor))
            .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
        let outputs = self
            .resizer
            .run(ort::inputs!["input" => input])
            .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
        let output = outputs
            .get("output")
            .ok_or_else(|| AppError::handler("影像縮放模型沒有輸出"))?;
        let (_, data) = output
            .try_extract_tensor::<f32>()
            .map_err(|error| AppError::new("OCR_ENGINE_ERROR", error.to_string()))?;
        Ok(data.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_missing_runtime_instead_of_panicking() {
        // This test binary never calls `configure_runtime`, so the dynamic
        // loader is unset: OCR must fail with a clear error, not a panic.
        let error = environment().expect_err("environment must not load without ONNX Runtime");
        assert_eq!(error.code, "OCR_RUNTIME_ERROR");
    }
}
