use examify_lib::model::OcrModelConfig;
use examify_lib::ocr::engine::{LatexOcrEngine, OcrEnginePaths};
use examify_lib::ocr::preprocess::RgbaImage;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TruthSample {
    id: String,
    file: String,
    latex: String,
}

#[derive(Deserialize)]
struct ReferenceResult {
    id: String,
    latex: String,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn decode_png(path: &Path) -> RgbaImage {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("open png"));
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
        png::ColorType::GrayscaleAlpha => {
            for index in (0..bytes.len()).step_by(2) {
                rgba.extend_from_slice(&[
                    bytes[index],
                    bytes[index],
                    bytes[index],
                    bytes[index + 1],
                ]);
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

fn normalize_latex(input: &str) -> String {
    let left_right = input.replace("\\left", "").replace("\\right", "");
    let frac = left_right
        .replace("\\dfrac", "\\frac")
        .replace("\\tfrac", "\\frac");
    let mut result = String::new();
    let mut chars = frac.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek() {
                Some(next) if ",;:! ".contains(*next) => {
                    chars.next();
                    continue;
                }
                _ => {}
            }
        }
        result.push(ch);
    }
    let result = strip_command_group(&result, "\\mathrm");
    let result = strip_command_group(&result, "\\text");
    let result = result
        .replace("\\displaystyle", "")
        .replace("\\textstyle", "");
    result
        .chars()
        .filter(|ch| !matches!(ch, '{' | '}' | '(' | ')' | ' '))
        .collect()
}

fn strip_command_group(input: &str, command: &str) -> String {
    let mut result = String::new();
    let mut rest = input;
    while let Some(index) = rest.find(command) {
        result.push_str(&rest[..index]);
        let after = &rest[index + command.len()..];
        let trimmed = after.trim_start();
        if let Some(open) = trimmed.strip_prefix('{') {
            if let Some(close) = open.find('}') {
                let inner = &open[..close];
                if !inner.contains('{') && !inner.contains('}') {
                    result.push_str(inner);
                    rest = &open[close + 1..];
                    continue;
                }
            }
        }
        result.push_str(command);
        rest = after;
    }
    result.push_str(rest);
    result
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    if a == b {
        return 0;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
        }
        previous = current;
    }
    previous[b.len()]
}

fn similarity(a: &str, b: &str) -> f64 {
    let na: Vec<char> = normalize_latex(a).chars().collect();
    let nb: Vec<char> = normalize_latex(b).chars().collect();
    let max_length = na.len().max(nb.len());
    if max_length == 0 {
        return 1.0;
    }
    1.0 - levenshtein(&na, &nb) as f64 / max_length as f64
}

fn command_set(latex: &str) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut current = String::new();
    for ch in latex.chars() {
        if ch == '\\' {
            if !current.is_empty() {
                *counts.entry(std::mem::take(&mut current)).or_default() += 1;
            }
            current.push(ch);
        } else if current.starts_with('\\') && ch.is_ascii_alphabetic() {
            current.push(ch);
        } else if !current.is_empty() {
            *counts.entry(std::mem::take(&mut current)).or_default() += 1;
        }
    }
    if !current.is_empty() {
        *counts.entry(current).or_default() += 1;
    }
    counts
}

fn structure_f1(reference: &str, candidate: &str) -> f64 {
    let reference = command_set(reference);
    let candidate = command_set(candidate);
    if reference.is_empty() && candidate.is_empty() {
        return 1.0;
    }
    let mut overlap = 0usize;
    for (command, count) in &reference {
        overlap += (*count).min(*candidate.get(command).unwrap_or(&0));
    }
    let reference_total: usize = reference.values().sum();
    let candidate_total: usize = candidate.values().sum();
    if reference_total + candidate_total == 0 {
        return 1.0;
    }
    (2.0 * overlap as f64) / (reference_total + candidate_total) as f64
}

fn percentile(values: &[f64], p: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if sorted.is_empty() {
        return 0.0;
    }
    let index = (((p / 100.0) * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[index]
}

#[cfg(windows)]
fn memory_counters() -> Option<(u64, u64)> {
    use std::ffi::c_void;
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
    }
    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    let mut counters: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    (ok != 0).then_some((
        counters.working_set_size as u64,
        counters.peak_working_set_size as u64,
    ))
}

#[cfg(target_os = "linux")]
fn memory_counters() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut current = None;
    let mut peak = None;
    for line in status.lines() {
        let parse = |rest: &str| -> Option<u64> {
            rest.trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()
                .map(|kib| kib * 1024)
        };
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            current = parse(rest);
        }
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            peak = parse(rest);
        }
    }
    Some((current?, peak?))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn memory_counters() -> Option<(u64, u64)> {
    None
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Baseline {
    model: BaselineModel,
    timing: BaselineTiming,
    quality: BaselineQuality,
    #[serde(default)]
    resource_usage: Option<BaselineResourceUsage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaselineResourceUsage {
    #[serde(default)]
    rss_before_load_bytes: u64,
    #[serde(default)]
    rss_after_load_bytes: u64,
    #[serde(default)]
    rss_after_run_bytes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaselineModel {
    load_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaselineTiming {
    mean_ms: f64,
    median_ms: f64,
    p90_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaselineQuality {
    similarity_to_truth: f64,
    structure_f1: f64,
    reference_agreement: f64,
}

fn load_baseline(root: &Path) -> Option<Baseline> {
    let text = std::fs::read_to_string(root.join("ocr-samples/benchmark.json")).ok()?;
    serde_json::from_str(&text).ok()
}

// Floors sit just under the measured Rust result and the committed Electron
// baseline, with a small margin for cross-platform CPU kernel differences, so
// a regression fails the test instead of silently passing.
const MIN_SIMILARITY: f64 = 0.64;
const MIN_STRUCTURE_F1: f64 = 0.55;
const MIN_REFERENCE_AGREEMENT: f64 = 0.50;
const MIN_REFERENCE_MATCHES: usize = 7;

#[test]
fn ocr_matches_reference_benchmark() {
    let root = repo_root();
    let runtime = examify_lib::ocr::engine::development_runtime_library()
        .expect("ONNX Runtime library missing; run `pnpm ort:fetch`");
    examify_lib::ocr::engine::configure_runtime(&runtime).unwrap();
    let samples_dir = root.join("ocr-samples");
    let model_dir = root.join("resources/ocr/models/rapid-latex-ocr");
    let truth_path = samples_dir.join("ground-truth.json");
    assert!(
        truth_path.is_file() && model_dir.join("encoder.onnx").is_file(),
        "OCR benchmark requires resources/ocr/models/rapid-latex-ocr and ocr-samples; run `cargo test` from the repository checkout"
    );
    let samples: Vec<TruthSample> =
        serde_json::from_str(&std::fs::read_to_string(&truth_path).unwrap()).unwrap();
    let reference_path = samples_dir.join("reference.json");
    let references: Vec<ReferenceResult> = if reference_path.is_file() {
        serde_json::from_str(&std::fs::read_to_string(&reference_path).unwrap()).unwrap()
    } else {
        Vec::new()
    };
    let reference_by_id: HashMap<&str, &str> = references
        .iter()
        .map(|entry| (entry.id.as_str(), entry.latex.as_str()))
        .collect();

    let rss_before_load = memory_counters().map(|(working, _)| working);
    let load_start = Instant::now();
    let mut engine = LatexOcrEngine::create(
        &OcrEnginePaths::in_model_dir(&model_dir),
        &OcrModelConfig::default(),
    )
    .unwrap();
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let rss_after_load = memory_counters().map(|(working, _)| working);

    let mut times: Vec<f64> = Vec::new();
    let mut similarity_sum = 0.0;
    let mut f1_sum = 0.0;
    let mut reference_matches = 0usize;
    for sample in &samples {
        let image = decode_png(&samples_dir.join(&sample.file));
        let start = Instant::now();
        let result = engine
            .recognize(&image, &|| false, &mut |_, _, _| {})
            .unwrap();
        let time_ms = start.elapsed().as_secs_f64() * 1000.0;
        times.push(time_ms);
        let similarity_to_truth = similarity(&sample.latex, &result.latex);
        let f1 = structure_f1(&sample.latex, &result.latex);
        similarity_sum += similarity_to_truth;
        f1_sum += f1;
        let matches_reference = reference_by_id
            .get(sample.id.as_str())
            .map(|reference| normalize_latex(reference) == normalize_latex(&result.latex))
            .unwrap_or(false);
        if matches_reference {
            reference_matches += 1;
        }
        println!(
            "{:<18} {:>6.0}ms steps={:>3} sim={:.2} {}{}",
            sample.id,
            time_ms,
            result.decode_steps,
            similarity_to_truth,
            result.latex,
            if reference_by_id.contains_key(sample.id.as_str()) {
                format!("  ref={}", if matches_reference { "match" } else { "diff" })
            } else {
                String::new()
            }
        );
    }

    let count = samples.len() as f64;
    let mean_similarity = similarity_sum / count;
    let mean_f1 = f1_sum / count;
    let reference_agreement = reference_matches as f64 / count;
    let mean_time = times.iter().sum::<f64>() / count;
    let median_time = percentile(&times, 50.0);
    let p90_time = percentile(&times, 90.0);
    let rss_after_run = memory_counters().map(|(working, _)| working);
    let peak_bytes = memory_counters().map(|(_, peak)| peak);
    drop(engine);
    let rss_after_drop = memory_counters().map(|(working, _)| working);
    if let (Some(before), Some(loaded), Some(run), Some(dropped)) = (
        rss_before_load,
        rss_after_load,
        rss_after_run,
        rss_after_drop,
    ) {
        println!(
            "  workingSet beforeLoad={:.1} MiB afterLoad={:.1} MiB afterRun={:.1} MiB afterDrop={:.1} MiB",
            mib(before),
            mib(loaded),
            mib(run),
            mib(dropped)
        );
    }

    println!("\nOCR benchmark: Rust/Tauri (this run) vs Electron/onnxruntime-node (ocr-samples/benchmark.json)");
    match load_baseline(&root) {
        Some(baseline) => {
            println!(
                "  load       {:>7.0}ms   baseline {:>7.0}ms",
                load_ms, baseline.model.load_ms
            );
            println!(
                "  mean       {:>7.0}ms   baseline {:>7.0}ms",
                mean_time, baseline.timing.mean_ms
            );
            println!(
                "  median     {:>7.0}ms   baseline {:>7.0}ms",
                median_time, baseline.timing.median_ms
            );
            println!(
                "  p90        {:>7.0}ms   baseline {:>7.0}ms",
                p90_time, baseline.timing.p90_ms
            );
            println!(
                "  similarity {:>7.3}    baseline {:>7.3}",
                mean_similarity, baseline.quality.similarity_to_truth
            );
            println!(
                "  structureF1{:>7.3}    baseline {:>7.3}",
                mean_f1, baseline.quality.structure_f1
            );
            println!(
                "  refAgreement{:>6.3}    baseline {:>7.3}",
                reference_agreement, baseline.quality.reference_agreement
            );
            if let Some(usage) = &baseline.resource_usage {
                println!(
                    "  electron workingSet beforeLoad={:.1} MiB afterLoad={:.1} MiB afterRun={:.1} MiB",
                    mib(usage.rss_before_load_bytes),
                    mib(usage.rss_after_load_bytes),
                    mib(usage.rss_after_run_bytes)
                );
            }
        }
        None => {
            println!(
                "  load={load_ms:.0}ms mean={mean_time:.0}ms median={median_time:.0}ms p90={p90_time:.0}ms similarity={mean_similarity:.3} structureF1={mean_f1:.3} referenceAgreement={reference_agreement:.3}"
            );
        }
    }
    match peak_bytes {
        Some(bytes) => println!(
            "  peakWorkingSet {:.1} MiB",
            bytes as f64 / (1024.0 * 1024.0)
        ),
        None => println!("  peakWorkingSet n/a on this platform"),
    }

    assert!(
        mean_similarity >= MIN_SIMILARITY,
        "similarity regressed: {mean_similarity} < {MIN_SIMILARITY}"
    );
    assert!(
        mean_f1 >= MIN_STRUCTURE_F1,
        "structure F1 regressed: {mean_f1} < {MIN_STRUCTURE_F1}"
    );
    assert!(
        reference_agreement >= MIN_REFERENCE_AGREEMENT,
        "reference agreement regressed: {reference_agreement} < {MIN_REFERENCE_AGREEMENT}"
    );
    assert!(
        reference_matches >= MIN_REFERENCE_MATCHES,
        "only {reference_matches} samples matched the Electron reference output, expected at least {MIN_REFERENCE_MATCHES}"
    );

    #[cfg(target_os = "macos")]
    {
        // ONNX Runtime 1.22 aborts in its C++ static destructors on macOS
        // (microsoft/onnxruntime#24579, fixed upstream in 1.24.1). Every
        // assertion has run and the engine is dropped, so leave without the
        // remaining C++ teardown - the same workaround the application uses.
        // _exit (not std::process::exit) skips the __cxa_atexit handlers too.
        extern "C" {
            fn _exit(code: i32) -> !;
        }
        eprintln!("skipping C++ teardown after a passing OCR benchmark on macOS");
        unsafe { _exit(0) }
    }
}
