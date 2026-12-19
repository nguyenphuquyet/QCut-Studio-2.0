use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use image::RgbImage;
use rapidocr_core::config::{
    DetConfig, ExecutionProvider, InferenceOptions, LimitType, PipelineConfig, RapidOcrConfig,
    RecConfig,
};
use rapidocr_core::types::OcrOutput;
use rapidocr_core::{is_cancelled_error, OcrCancellationToken, OcrRuntime, RapidOcr};
use unicode_normalization::UnicodeNormalization;

use crate::db::Db;
use crate::model::OcrRegion;
use crate::process::PipeProcess;

pub enum OcrEvent {
    Progress(f64),
    Segment {
        start: f64,
        end: f64,
        text: String,
    },
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn language_models(language: &str) -> Option<(&'static str, &'static str)> {
    match language {
        "zh" | "ja" => Some(("ch_PP-OCRv5_rec_mobile_infer.onnx", "ppocrv5_dict.txt")),
        "en" => Some(("en_PP-OCRv5_rec_mobile_infer.onnx", "ppocrv5_en_dict.txt")),
        "ko" => Some((
            "korean_PP-OCRv5_rec_mobile_infer.onnx",
            "ppocrv5_korean_dict.txt",
        )),
        "vi" | "fr" | "de" | "es" => Some((
            "latin_PP-OCRv5_rec_mobile_infer.onnx",
            "ppocrv5_latin_dict.txt",
        )),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OcrDeviceMode {
    Cpu,
    Gpu,
    Auto,
}

fn device_mode(device: &str) -> OcrDeviceMode {
    let value = device.trim().to_ascii_lowercase();
    if value.is_empty() || value == "cpu" {
        OcrDeviceMode::Cpu
    } else if value == "auto" {
        OcrDeviceMode::Auto
    } else {
        OcrDeviceMode::Gpu
    }
}

/// Official ONNX Runtime shared-library name for the current platform.
fn ort_library_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Accepts a directory with the library directly inside or under `lib/`,
/// matching both the packaged app layout and extracted official archives.
fn library_in_dir(dir: &Path) -> Option<PathBuf> {
    let name = ort_library_name();
    [dir.join(name), dir.join("lib").join(name)]
        .into_iter()
        .find(|path| path.is_file())
}

fn resolve_configured_cpu_library() -> Option<PathBuf> {
    if let Some(path) = env_path("QCUT_ORT_LIB") {
        return path.is_file().then_some(path);
    }
    if let Some(path) = env_path("ORT_DYLIB_PATH") {
        if path.is_file() {
            return Some(path);
        }
    }
    let path = exe_dir()?.join(ort_library_name());
    path.is_file().then_some(path)
}

/// Optional GPU-capable runtime provided next to the app (`onnxruntime-gpu/`)
/// or through QCUT_ORT_GPU_LIB / QCUT_ORT_GPU_DIR. Never required for CPU use.
fn resolve_optional_gpu_library() -> Option<PathBuf> {
    if let Some(path) = env_path("QCUT_ORT_GPU_LIB") {
        return path.is_file().then_some(path);
    }
    if let Some(dir) = env_path("QCUT_ORT_GPU_DIR") {
        if let Some(path) = library_in_dir(&dir) {
            return Some(path);
        }
    }
    if let Some(dir) = exe_dir() {
        if let Some(path) = library_in_dir(&dir.join("onnxruntime-gpu")) {
            return Some(path);
        }
    }
    // An explicit QCUT_ORT_LIB overrides runtime discovery, so only fall back
    // to ORT_DYLIB_PATH here when no explicit QCut override is set.
    if env_path("QCUT_ORT_LIB").is_none() {
        if let Some(path) = env_path("ORT_DYLIB_PATH") {
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

#[derive(Clone)]
struct LoadedOrtRuntime {
    path: PathBuf,
    runtime: OcrRuntime,
}

static ORT_RUNTIME: OnceLock<Mutex<Option<LoadedOrtRuntime>>> = OnceLock::new();

fn runtime_slot() -> &'static Mutex<Option<LoadedOrtRuntime>> {
    ORT_RUNTIME.get_or_init(|| Mutex::new(None))
}

fn loaded_runtime() -> Option<LoadedOrtRuntime> {
    runtime_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn load_runtime_from(path: &Path) -> Result<LoadedOrtRuntime, String> {
    let canonical = std::fs::canonicalize(path).map_err(|e| {
        format!(
            "Không tìm thấy thư viện ONNX Runtime {}: {}",
            path.display(),
            e
        )
    })?;
    let mut slot = runtime_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = slot.as_ref() {
        if existing.path == canonical {
            return Ok(existing.clone());
        }
        return Err(format!(
            "ONNX Runtime đã được nạp từ {}; chỉ có thể dùng một thư viện mỗi tiến trình (yêu cầu {}).",
            existing.path.display(),
            canonical.display()
        ));
    }
    let runtime = OcrRuntime::load_from(&canonical)
        .map_err(|e| format!("Không thể nạp ONNX Runtime từ {}: {}", canonical.display(), e))?;
    let loaded = LoadedOrtRuntime {
        path: canonical,
        runtime,
    };
    *slot = Some(loaded.clone());
    Ok(loaded)
}

/// Selects the process-wide ONNX Runtime shared library.
///
/// The bundled official CPU-only runtime is used by default. If an optional
/// GPU-capable runtime is placed in `<exe dir>/onnxruntime-gpu` (or provided
/// through QCUT_ORT_GPU_LIB / QCUT_ORT_GPU_DIR), it is loaded first so the same
/// process can switch between CPU and GPU execution providers per OCR job.
fn ensure_runtime() -> Result<LoadedOrtRuntime, String> {
    if let Some(runtime) = loaded_runtime() {
        return Ok(runtime);
    }
    let mut errors: Vec<String> = Vec::new();
    let gpu = resolve_optional_gpu_library();
    if let Some(path) = &gpu {
        match load_runtime_from(path) {
            Ok(runtime) => return Ok(runtime),
            Err(error) => {
                eprintln!("[OCR] Không nạp được ONNX Runtime GPU: {}", error);
                errors.push(error);
            }
        }
    }
    if let Some(path) = resolve_configured_cpu_library() {
        if gpu.as_ref().map(|candidate| candidate != &path).unwrap_or(true) {
            match load_runtime_from(&path) {
                Ok(runtime) => return Ok(runtime),
                Err(error) => errors.push(error),
            }
        }
    }
    if errors.is_empty() {
        let expected = exe_dir()
            .map(|dir| dir.join(ort_library_name()).display().to_string())
            .unwrap_or_else(|| ort_library_name().to_string());
        return Err(format!(
            "Thiếu thư viện ONNX Runtime động ({}). Hãy cài lại ứng dụng hoặc đặt QCUT_ORT_LIB.",
            expected
        ));
    }
    Err(format!(
        "Không thể nạp ONNX Runtime: {}",
        errors.join(" | ")
    ))
}

/// Checks that the dynamic ONNX Runtime can be loaded and reports the
/// execution providers it exposes. Used by Settings → Tools diagnostics.
pub fn runtime_status() -> Result<String, String> {
    let runtime = ensure_runtime()?;
    let mut providers = Vec::new();
    for (label, provider) in [
        ("CPU", ExecutionProvider::Cpu),
        ("CUDA", ExecutionProvider::Cuda),
        ("DirectML", ExecutionProvider::DirectMl),
        ("CoreML", ExecutionProvider::CoreMl),
        ("ROCm", ExecutionProvider::Rocm),
        ("TensorRT", ExecutionProvider::TensorRt),
    ] {
        if provider == ExecutionProvider::Cpu || provider.is_available() {
            providers.push(label);
        }
    }
    Ok(format!(
        "Thư viện động: {} · Execution Provider: {}",
        runtime.path.display(),
        providers.join(", ")
    ))
}

fn gpu_provider_candidates(device: &str) -> Vec<ExecutionProvider> {
    let value = device.trim().to_ascii_lowercase();
    let mut providers = Vec::new();
    if value.contains("cuda") {
        providers.push(ExecutionProvider::Cuda);
    } else if value.contains("directml") || value == "dml" {
        providers.push(ExecutionProvider::DirectMl);
    } else if value.contains("coreml") || value.contains("metal") {
        providers.push(ExecutionProvider::CoreMl);
    } else if value.contains("rocm") {
        providers.push(ExecutionProvider::Rocm);
    } else if value.contains("tensorrt") || value == "trt" {
        providers.push(ExecutionProvider::TensorRt);
    } else {
        #[cfg(target_os = "macos")]
        providers.push(ExecutionProvider::CoreMl);
        #[cfg(target_os = "windows")]
        {
            providers.push(ExecutionProvider::Cuda);
            providers.push(ExecutionProvider::DirectMl);
        }
        #[cfg(target_os = "linux")]
        {
            providers.push(ExecutionProvider::Cuda);
            providers.push(ExecutionProvider::Rocm);
        }
    }
    providers
}

fn provider_label(provider: ExecutionProvider) -> &'static str {
    match provider {
        ExecutionProvider::Cpu => "CPU",
        ExecutionProvider::DirectMl => "DirectML",
        ExecutionProvider::Cuda => "CUDA",
        ExecutionProvider::CoreMl => "CoreML",
        ExecutionProvider::Rocm => "ROCm",
        ExecutionProvider::TensorRt => "TensorRT",
        _ => "GPU",
    }
}

fn build_base_config(
    models_dir: &Path,
    language: &str,
    confidence: f64,
) -> Result<RapidOcrConfig, String> {
    let Some((rec_name, dict_name)) = language_models(language) else {
        return Err(format!("Ngôn ngữ OCR không hợp lệ: {}", language));
    };
    let det_path = models_dir.join("ch_PP-OCRv5_mobile_det.onnx");
    let rec_path = models_dir.join(rec_name);
    let dict_path = models_dir.join(dict_name);
    for path in [&det_path, &rec_path, &dict_path] {
        if !path.is_file() {
            return Err(format!("Thiếu model RapidOCR: {}", path.display()));
        }
    }
    let det = DetConfig::new(
        det_path,
        736,
        LimitType::Max,
        [0.5; 3],
        [0.5; 3],
        0.3,
        0.5,
        1000,
        1.6,
        3,
    );
    let rec = RecConfig::new(rec_path, dict_path, [3, 48, 320], 6);
    let mut cfg = RapidOcrConfig::new(Some(det), None, Some(rec));
    cfg.text_score = confidence as f32;
    Ok(cfg.with_pipeline(PipelineConfig::without_cls()))
}

fn build_engine_for_provider(
    base: &RapidOcrConfig,
    runtime: &OcrRuntime,
    provider: ExecutionProvider,
) -> Result<RapidOcr, String> {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let intra = cores.min(4).max(1);
    let cfg = base.clone().with_inference_options(
        InferenceOptions::new()
            .with_intra_threads(intra)
            .with_inter_threads(1)
            .with_execution_provider(provider),
    );
    RapidOcr::new_with_runtime(cfg, runtime)
        .map_err(|e| format!("RapidOCR ({}): {}", provider_label(provider), e))
}

fn build_engine(
    models_dir: &Path,
    language: &str,
    confidence: f64,
    device: &str,
) -> Result<RapidOcr, String> {
    let base = build_base_config(models_dir, language, confidence)?;
    let runtime = ensure_runtime()?;
    let mode = device_mode(device);
    let mut gpu_errors: Vec<String> = Vec::new();
    if mode != OcrDeviceMode::Cpu {
        for provider in gpu_provider_candidates(device) {
            if !provider.is_available() {
                continue;
            }
            match build_engine_for_provider(&base, &runtime.runtime, provider) {
                Ok(engine) => {
                    eprintln!(
                        "[OCR] Dùng {} từ {}",
                        provider_label(provider),
                        runtime.path.display()
                    );
                    return Ok(engine);
                }
                Err(error) => {
                    eprintln!(
                        "[OCR] {} không khả dụng, chuyển CPU: {}",
                        provider_label(provider),
                        error
                    );
                    gpu_errors.push(error);
                }
            }
        }
        if mode == OcrDeviceMode::Gpu && gpu_errors.is_empty() {
            eprintln!(
                "[OCR] Không tìm thấy GPU execution provider trong {}; dùng CPU.",
                runtime.path.display()
            );
        }
    }
    build_engine_for_provider(&base, &runtime.runtime, ExecutionProvider::Cpu).map_err(|error| {
        if gpu_errors.is_empty() {
            error
        } else {
            format!("{} | GPU: {}", error, gpu_errors.join(" | "))
        }
    })
}

struct LineEntry {
    min_x: f64,
    min_y: f64,
    max_y: f64,
    text: String,
}

/// Group recognized lines into rows and average their confidence.
fn recognized_lines(output: &OcrOutput, confidence: f64) -> (String, f64) {
    let mut entries: Vec<LineEntry> = Vec::new();
    let mut score_sum = 0.0f64;
    let mut score_count: usize = 0;
    for line in &output.lines {
        let text = line.text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        let score = line.score as f64;
        if !score.is_finite() || score < confidence {
            continue;
        }
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for p in &line.bbox.points {
            let x = p[0] as f64;
            let y = p[1] as f64;
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
        }
        score_sum += score;
        score_count += 1;
        entries.push(LineEntry {
            min_x,
            min_y,
            max_y,
            text,
        });
    }
    entries.sort_by(|a, b| {
        a.min_y
            .total_cmp(&b.min_y)
            .then_with(|| a.min_x.total_cmp(&b.min_x))
    });
    struct Row {
        center: f64,
        entries: Vec<LineEntry>,
    }
    let mut rows: Vec<Row> = Vec::new();
    for entry in entries {
        let center = (entry.min_y + entry.max_y) / 2.0;
        let height = entry.max_y - entry.min_y;
        if let Some(last) = rows.last_mut() {
            if (center - last.center).abs() <= f64::max(4.0, height * 0.5) {
                last.entries.push(entry);
                continue;
            }
        }
        rows.push(Row {
            center,
            entries: vec![entry],
        });
    }
    let mut row_texts: Vec<String> = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.entries
            .sort_by(|a, b| a.min_x.total_cmp(&b.min_x));
        let joined = row
            .entries
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        row_texts.push(joined);
    }
    let text = row_texts.join("\n");
    let average = if score_count > 0 {
        score_sum / score_count as f64
    } else {
        0.0
    };
    (text, average)
}

fn text_key(text: &str) -> String {
    text.nfc().filter(|c| !c.is_whitespace()).collect()
}

/// Port of Python difflib.SequenceMatcher(None, a, b, autojunk=False).ratio().
fn sequence_ratio(a: &[char], b: &[char]) -> f64 {
    let la = a.len();
    let lb = b.len();
    if la == 0 && lb == 0 {
        return 1.0;
    }
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, ch) in b.iter().enumerate() {
        b2j.entry(*ch).or_default().push(j);
    }
    let find_longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let mut best_i = alo;
        let mut best_j = blo;
        let mut best_size = 0usize;
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut new_j2len: HashMap<usize, usize> = HashMap::new();
            if let Some(indices) = b2j.get(&a[i]) {
                for &j in indices {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = if j > 0 {
                        j2len.get(&(j - 1)).copied().unwrap_or(0) + 1
                    } else {
                        1
                    };
                    new_j2len.insert(j, k);
                    if k > best_size {
                        best_i = i + 1 - k;
                        best_j = j + 1 - k;
                        best_size = k;
                    }
                }
            }
            j2len = new_j2len;
        }
        while best_i > alo
            && best_j > blo
            && a[best_i - 1] == b[best_j - 1]
        {
            best_i -= 1;
            best_j -= 1;
            best_size += 1;
        }
        while best_i + best_size < ahi
            && best_j + best_size < bhi
            && a[best_i + best_size] == b[best_j + best_size]
        {
            best_size += 1;
        }
        (best_i, best_j, best_size)
    };
    let mut queue: Vec<(usize, usize, usize, usize)> = vec![(0, la, 0, lb)];
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = find_longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort();
    let mut matches = 0usize;
    let mut i1 = 0usize;
    let mut j1 = 0usize;
    let mut k1 = 0usize;
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                matches += k1;
            }
            i1 = i2;
            j1 = j2;
            k1 = k2;
        }
    }
    if k1 > 0 {
        matches += k1;
    }
    (2.0 * matches as f64) / (la + lb) as f64
}

fn same_subtitle(left: &str, right: &str) -> bool {
    let a = text_key(left);
    let b = text_key(right);
    if a == b {
        return true;
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.len().min(b_chars.len()) < 20 {
        return false;
    }
    let a_digits: Vec<char> = a_chars.iter().copied().filter(|c| c.is_numeric()).collect();
    let b_digits: Vec<char> = b_chars.iter().copied().filter(|c| c.is_numeric()).collect();
    if a_digits != b_digits {
        return false;
    }
    sequence_ratio(&a_chars, &b_chars) >= 0.96
}

struct TrackerSegment {
    start: f64,
    end: f64,
    text: String,
}

struct ActiveSubtitle {
    start: f64,
    last: f64,
    text: String,
    votes: Vec<(String, u64, f64)>,
}

struct SubtitleTracker {
    interval: f64,
    duration: f64,
    active: Option<ActiveSubtitle>,
    last_end: f64,
}

impl SubtitleTracker {
    fn new(interval: f64, duration: f64) -> Self {
        Self {
            interval,
            duration,
            active: None,
            last_end: 0.0,
        }
    }

    fn observe(&mut self, timestamp: f64, text: &str, score: f64) -> Vec<TrackerSegment> {
        let boundary = (timestamp - self.interval / 2.0).max(0.0);
        let mut completed = Vec::new();
        let should_finish = match &self.active {
            Some(active) => text.is_empty() || !same_subtitle(&active.text, text),
            None => false,
        };
        if should_finish {
            if let Some(seg) = self.finish(Some(boundary)) {
                completed.push(seg);
            }
        }
        if !text.is_empty() {
            if self.active.is_none() {
                let start = self.last_end.max(boundary);
                self.active = Some(ActiveSubtitle {
                    start,
                    last: timestamp,
                    text: text.to_string(),
                    votes: Vec::new(),
                });
            }
            let active = self.active.as_mut().unwrap();
            active.last = timestamp;
            if let Some(v) = active.votes.iter_mut().find(|(candidate, _, _)| candidate == text) {
                v.1 += 1;
                if score > v.2 {
                    v.2 = score;
                }
            } else {
                active.votes.push((text.to_string(), 1, score.max(0.0)));
            }
            let mut best_text = active.votes[0].0.clone();
            let mut best_count = active.votes[0].1;
            let mut best_score = active.votes[0].2;
            for (candidate, count, best) in active.votes.iter().skip(1) {
                if *count > best_count || (*count == best_count && *best > best_score) {
                    best_count = *count;
                    best_score = *best;
                    best_text = candidate.clone();
                }
            }
            active.text = best_text;
        }
        completed
    }

    fn finish(&mut self, boundary: Option<f64>) -> Option<TrackerSegment> {
        let active = self.active.take()?;
        let mut end = (active.last + self.interval / 2.0).min(self.duration);
        if let Some(b) = boundary {
            end = end.min(b);
        }
        let start = round3(active.start);
        let end = round3(end);
        if end <= start {
            return None;
        }
        self.last_end = end;
        Some(TrackerSegment {
            start,
            end,
            text: active.text,
        })
    }
}

enum Flow {
    Continue,
    Stop,
}

struct OcrPipeline<'a> {
    engine: &'a mut RapidOcr,
    token: &'a OcrCancellationToken,
    tracker: SubtitleTracker,
    fps: f64,
    interval: f64,
    duration: f64,
    next_sample: f64,
    frame_index: u64,
    frame_size: usize,
    out_w: u32,
    out_h: u32,
    confidence: f64,
    pending: Vec<u8>,
    on_event: &'a mut dyn FnMut(OcrEvent),
    db: &'a Arc<Db>,
    job_id: &'a str,
    cancelled: &'a AtomicBool,
}

impl<'a> OcrPipeline<'a> {
    fn feed(&mut self, chunk: &[u8]) -> Result<Flow, String> {
        self.pending.extend_from_slice(chunk);
        let mut offset = 0usize;
        let mut flow = Flow::Continue;
        while self.pending.len() - offset >= self.frame_size {
            let bytes = self.pending[offset..offset + self.frame_size].to_vec();
            offset += self.frame_size;
            match self.process_frame(bytes) {
                Ok(Flow::Continue) => {}
                Ok(Flow::Stop) => {
                    flow = Flow::Stop;
                    break;
                }
                Err(e) => {
                    self.pending.drain(..offset);
                    return Err(e);
                }
            }
        }
        self.pending.drain(..offset);
        Ok(flow)
    }

    fn process_frame(&mut self, bytes: Vec<u8>) -> Result<Flow, String> {
        let timestamp = self.frame_index as f64 / self.fps;
        self.frame_index += 1;
        if timestamp >= self.duration {
            return Ok(Flow::Stop);
        }
        if timestamp + 1e-6 < self.next_sample {
            return Ok(Flow::Continue);
        }
        self.next_sample = ((timestamp / self.interval).floor() + 1.0) * self.interval;
        if self.cancelled.load(Ordering::SeqCst) || self.db.is_cancelled(self.job_id) {
            return Err("Đã hủy".into());
        }
        let image = RgbImage::from_raw(self.out_w, self.out_h, bytes)
            .ok_or_else(|| "Không dựng được khung hình OCR".to_string())?;
        let output = match self.engine.run_image_cancellable(&image, self.token) {
            Ok(output) => output,
            Err(e) => {
                if is_cancelled_error(&e)
                    || self.token.is_cancelled()
                    || self.cancelled.load(Ordering::SeqCst)
                {
                    return Err("Đã hủy".into());
                }
                return Err(format!("RapidOCR: {}", e));
            }
        };
        let (text, score) = recognized_lines(&output, self.confidence);
        let completed = self.tracker.observe(timestamp, &text, score);
        for seg in completed {
            (self.on_event)(OcrEvent::Segment {
                start: seg.start,
                end: seg.end,
                text: seg.text,
            });
        }
        let progress = ((timestamp / self.duration) * 100.0).min(99.0);
        (self.on_event)(OcrEvent::Progress(progress));
        Ok(Flow::Continue)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn recognize(
    input: &Path,
    ffmpeg: &str,
    models_dir: &Path,
    language: &str,
    device: &str,
    fps: f64,
    confidence: f64,
    duration: f64,
    region: &OcrRegion,
    start: f64,
    width: f64,
    height: f64,
    db: &Arc<Db>,
    job_id: &str,
    on_event: &mut dyn FnMut(OcrEvent),
) -> Result<(), String> {
    if !fps.is_finite()
        || !(1.0..=12.0).contains(&fps)
        || !confidence.is_finite()
        || !(0.1..=1.0).contains(&confidence)
        || !duration.is_finite()
        || duration <= 0.0
    {
        return Err("Tham số lấy mẫu, độ tin cậy hoặc thời lượng OCR không hợp lệ.".into());
    }
    if !start.is_finite() || start < 0.0 || start >= duration {
        return Err("Vị trí bắt đầu OCR không hợp lệ.".into());
    }
    if !width.is_finite() || width <= 0.0 || !height.is_finite() || height <= 0.0 {
        return Err("RapidOCR cần video có hình.".into());
    }
    let values = [region.left, region.top, region.right, region.bottom];
    if values
        .iter()
        .any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0)
    {
        return Err("Giá trị vùng OCR phải nằm trong khoảng 0..1.".into());
    }
    if region.left >= region.right || region.top >= region.bottom {
        return Err("Vùng OCR phải có chiều rộng và chiều cao lớn hơn 0.".into());
    }
    if language_models(language).is_none() {
        return Err(format!("Ngôn ngữ OCR không hợp lệ: {}", language));
    }

    let left = (region.left * width).trunc() as i64;
    let right = (region.right * width).ceil() as i64;
    let top = (region.top * height).trunc() as i64;
    let bottom = (region.bottom * height).ceil() as i64;
    let crop_w = right - left;
    let crop_h = bottom - top;
    if crop_w <= 0 || crop_h <= 0 {
        return Err("Vùng OCR rỗng.".into());
    }
    let (out_w, out_h) = if crop_w > 1280 {
        let scaled_h = ((crop_h as f64) * 1280.0 / crop_w as f64).round() as i64;
        (1280i64, scaled_h.max(1))
    } else {
        (crop_w, crop_h)
    };
    let out_w = out_w as u32;
    let out_h = out_h as u32;

    let mut engine = build_engine(models_dir, language, confidence, device)?;

    let cancel_token = OcrCancellationToken::new();
    let cancelled = Arc::new(AtomicBool::new(false));
    let monitor_stop = Arc::new(AtomicBool::new(false));
    let monitor = {
        let dbc = Arc::clone(db);
        let jid = job_id.to_string();
        let flag = Arc::clone(&cancelled);
        let stop = Arc::clone(&monitor_stop);
        let token = cancel_token.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if dbc.is_cancelled(&jid) {
                    flag.store(true, Ordering::SeqCst);
                    let _ = token.try_cancel();
                    break;
                }
                std::thread::park_timeout(Duration::from_millis(80));
            }
        })
    };

    let result: Result<(), String> = (|| {
        (on_event)(OcrEvent::Progress(
            ((start / duration) * 100.0).min(99.0),
        ));
        let interval = 1.0 / fps;
        let mut vf = format!(
            "fps=fps={}:round=up,crop={}:{}:{}:{}",
            fps, crop_w, crop_h, left, top
        );
        if crop_w > 1280 {
            vf.push_str(&format!(",scale=1280:{}:flags=bilinear", out_h));
        }
        let args: Vec<String> = vec![
            "-v".into(),
            "error".into(),
            "-nostdin".into(),
            "-noautorotate".into(),
            "-i".into(),
            input.to_string_lossy().to_string(),
            "-vf".into(),
            vf,
            "-an".into(),
            "-sn".into(),
            "-dn".into(),
            "-f".into(),
            "rawvideo".into(),
            "-pix_fmt".into(),
            "rgb24".into(),
            "pipe:1".into(),
        ];
        let mut proc = PipeProcess::spawn(Some(db), ffmpeg, &args, Some(job_id), None, None)?;
        let frame_size = out_w as usize * out_h as usize * 3;
        let mut pipeline = OcrPipeline {
            engine: &mut engine,
            token: &cancel_token,
            tracker: SubtitleTracker::new(interval, duration),
            fps,
            interval,
            duration,
            next_sample: start,
            frame_index: 0,
            frame_size,
            out_w,
            out_h,
            confidence,
            pending: Vec::new(),
            on_event,
            db,
            job_id,
            cancelled: &cancelled,
        };

        let mut outcome: Result<(), String> = Ok(());
        let mut early_stop = false;
        let mut natural_exit = false;
        'read: loop {
            while let Some(chunk) = proc.try_receive() {
                match pipeline.feed(&chunk) {
                    Ok(Flow::Continue) => {}
                    Ok(Flow::Stop) => {
                        early_stop = true;
                        break 'read;
                    }
                    Err(e) => {
                        outcome = Err(e);
                        break 'read;
                    }
                }
            }
            if let Err(e) = proc.guard() {
                outcome = Err(e);
                break 'read;
            }
            match proc.try_wait() {
                Ok(Some(_)) => {
                    natural_exit = true;
                    break 'read;
                }
                Ok(None) => {
                    if let Some(chunk) = proc.receive(Duration::from_millis(20)) {
                        match pipeline.feed(&chunk) {
                            Ok(Flow::Continue) => {}
                            Ok(Flow::Stop) => {
                                early_stop = true;
                                break 'read;
                            }
                            Err(e) => {
                                outcome = Err(e);
                                break 'read;
                            }
                        }
                    }
                }
                Err(e) => {
                    outcome = Err(e);
                    break 'read;
                }
            }
        }

        if natural_exit {
            let mut feed_err: Option<String> = None;
            let mut feed_stop = false;
            let finish_result: Result<(), String>;
            {
                let mut feed = |chunk: &[u8]| {
                    if feed_err.is_some() || feed_stop {
                        return;
                    }
                    match pipeline.feed(chunk) {
                        Ok(Flow::Continue) => {}
                        Ok(Flow::Stop) => feed_stop = true,
                        Err(e) => feed_err = Some(e),
                    }
                };
                finish_result = proc.finish(&mut feed);
            }
            if let Some(e) = feed_err {
                outcome = Err(e);
            } else if let Err(e) = finish_result {
                outcome = Err(e);
            } else if feed_stop {
                early_stop = true;
            }
        } else {
            proc.kill();
            proc.finish_ignoring_status(&mut |_| {});
        }

        if db.is_cancelled(job_id) || cancelled.load(Ordering::SeqCst) {
            return Err("Đã hủy".into());
        }
        if let Err(e) = outcome {
            return Err(e);
        }
        if early_stop || natural_exit {
            if let Some(seg) = pipeline.tracker.finish(None) {
                (pipeline.on_event)(OcrEvent::Segment {
                    start: seg.start,
                    end: seg.end,
                    text: seg.text,
                });
            }
            (pipeline.on_event)(OcrEvent::Progress(100.0));
        }
        Ok(())
    })();

    monitor_stop.store(true, Ordering::Relaxed);
    monitor.thread().unpark();
    let _ = monitor.join();
    result
}
