use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::db::Db;
use crate::model::{Settings, WHISPER_MODELS};

/// Directory used to resolve bundled resources and default data/tools.
///
/// Installed and portable builds resolve everything next to the executable so
/// they work from shortcuts or any working directory. `cargo run` builds in
/// `target/debug` or `target/release` keep using the repository root (cwd).
pub fn base_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.to_string_lossy().replace('\\', "/").to_lowercase();
            if !p.contains("/target/debug") && !p.contains("/target/release") {
                return dir.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Directory holding the bundled Python helper scripts (`scripts/`).
pub fn scripts_root() -> PathBuf {
    base_root().join("scripts")
}

pub fn tools_root() -> PathBuf {
    if let Ok(v) = std::env::var("TOOLS_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    base_root().join("tools")
}

/// Per-user writable data directory used when the app lives in a read-only
/// location such as `C:\Program Files\QCut Studio`.
fn user_data_dir() -> Option<PathBuf> {
    for key in ["LOCALAPPDATA", "APPDATA"] {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() {
                return Some(PathBuf::from(v).join("QCut Studio").join("data"));
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return Some(
                PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("QCut Studio")
                    .join("data"),
            );
        }
    }
    None
}

fn in_program_files(base: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    let base_s = norm(base);
    for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(pf) = std::env::var(key) {
            let pf_s = norm(Path::new(&pf));
            if !pf_s.is_empty() && (base_s == pf_s || base_s.starts_with(&format!("{pf_s}\\"))) {
                return true;
            }
        }
    }
    false
}

fn dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-test");
    match std::fs::write(&probe, b"ok") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn default_data_root() -> PathBuf {
    let base = base_root();
    // Installed under Program Files (or any read-only folder): keep user data
    // in %LOCALAPPDATA%\QCut Studio\data. Portable/dev builds keep data next
    // to the executable when that folder is writable.
    if !in_program_files(&base) {
        let local = base.join("data");
        if dir_writable(&local) {
            return local;
        }
    }
    user_data_dir().unwrap_or_else(|| base.join("data"))
}

pub fn data_root() -> PathBuf {
    match std::env::var("STUDIO_DATA_DIR") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => default_data_root(),
    }
}

pub fn library_root() -> PathBuf {
    match std::env::var("LIBRARY_DIR") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => base_root().join("public").join("music"),
    }
}

pub fn whisper_models_root(data_root: &Path) -> PathBuf {
    data_root.join("models").join("whisper")
}
pub fn whisper_model_dir(data_root: &Path, id: &str) -> PathBuf {
    whisper_models_root(data_root).join(format!("faster-whisper-{}", id))
}

fn is_path(v: &str) -> bool {
    v.contains('\\') || v.contains('/') || Path::new(v).is_absolute()
}
fn from_root(v: &str) -> PathBuf {
    let p = PathBuf::from(v);
    if p.is_absolute() {
        p
    } else {
        tools_root()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(p)
    }
}
fn exists(p: &Path) -> bool {
    p.exists()
}
fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{}.exe", name)
    } else {
        name.to_string()
    }
}
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe_name(name));
        if candidate.is_file() {
            return Some(candidate);
        }
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn pick_tool(value: &str, legacy: &[&str], bundled: &Path, fallback: &str) -> String {
    let v = value.trim();
    if !v.is_empty() && !legacy.contains(&v) {
        return if is_path(v) {
            from_root(v).to_string_lossy().to_string()
        } else {
            v.to_string()
        };
    }
    if bundled.is_file() {
        return bundled.to_string_lossy().to_string();
    }
    fallback.to_string()
}

pub fn resolve_tools(mut s: Settings, data_root: &Path) -> Settings {
    let root = tools_root();
    s.python = pick_tool(
        &s.python,
        &["python", "python3"],
        &root.join("python312").join(exe_name("python")),
        "python",
    );
    s.piper = pick_tool(
        &s.piper,
        &["piper"],
        &root.join("piper").join(exe_name("piper")),
        "piper",
    );
    let ffmpeg_bundled = root.join("ffmpeg").join(exe_name("ffmpeg"));
    let ffprobe_bundled = root.join("ffmpeg").join(exe_name("ffprobe"));
    s.ffmpeg = pick_tool(&s.ffmpeg, &[], &ffmpeg_bundled, "");
    s.ffprobe = pick_tool(&s.ffprobe, &[], &ffprobe_bundled, "");
    if s.ffmpeg.is_empty() {
        if let Some(p) = find_on_path("ffmpeg") {
            s.ffmpeg = p.to_string_lossy().to_string();
        } else {
            s.ffmpeg = "ffmpeg".into();
        }
    }
    if s.ffprobe.is_empty() {
        if let Some(p) = find_on_path("ffprobe") {
            s.ffprobe = p.to_string_lossy().to_string();
        } else {
            s.ffprobe = "ffprobe".into();
        }
    }
    s.whisper_model = resolve_whisper_model(&s.whisper_model, data_root);
    let mut piper_model = s.piper_model.trim().to_string();
    if !piper_model.is_empty() {
        if is_path(&piper_model) {
            piper_model = from_root(&piper_model).to_string_lossy().to_string();
        } else {
            let candidate = root.join("models").join("piper").join(&piper_model);
            if candidate.exists() {
                piper_model = candidate.to_string_lossy().to_string();
            }
        }
    }
    if piper_model.is_empty() {
        // No voice configured yet: use the first bundled Piper voice so TTS works out of the box.
        if let Ok(entries) = std::fs::read_dir(root.join("models").join("piper")) {
            let mut names: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|x| x.to_str())
                            .map(|x| x.eq_ignore_ascii_case("onnx"))
                            .unwrap_or(false)
                        && PathBuf::from(format!("{}.json", p.to_string_lossy())).is_file()
                })
                .collect();
            names.sort();
            if let Some(first) = names.into_iter().next() {
                piper_model = first.to_string_lossy().to_string();
            }
        }
    }
    s.piper_model = piper_model;
    s
}

pub fn folder_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in rd.filter_map(Result::ok) {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                sum += meta.len();
            }
        }
    }
    sum
}

#[derive(Clone)]
pub struct InstalledWhisperModel {
    pub id: String,
    pub label: String,
    pub path: String,
    pub bytes: u64,
}

pub fn installed_whisper_models(data_root: &Path) -> Vec<InstalledWhisperModel> {
    let mut out = Vec::new();
    for m in &WHISPER_MODELS {
        let dir = whisper_model_dir(data_root, m.id);
        if dir.join("model.bin").exists() {
            out.push(InstalledWhisperModel {
                id: m.id.to_string(),
                label: m.label.to_string(),
                path: dir.to_string_lossy().to_string(),
                bytes: folder_bytes(&dir),
            });
        }
    }
    out
}

pub fn resolve_whisper_model(value: &str, data_root: &Path) -> String {
    let v = value.trim();
    let legacy_root = tools_root().join("models").join("whisper");
    if !v.is_empty() {
        if is_path(v) {
            let candidate = from_root(v);
            let inside_legacy = candidate.starts_with(&legacy_root);
            if !inside_legacy && candidate.join("model.bin").exists() {
                return candidate.to_string_lossy().to_string();
            }
        }
        let id = crate::model::whisper_model_id(v);
        if !id.is_empty() {
            let dir = whisper_model_dir(data_root, &id);
            return if dir.join("model.bin").exists() {
                dir.to_string_lossy().to_string()
            } else {
                String::new()
            };
        }
        return String::new();
    }
    let installed = installed_whisper_models(data_root);
    installed
        .iter()
        .find(|m| m.id == "large-v3-turbo")
        .or_else(|| installed.first())
        .map(|m| m.path.clone())
        .unwrap_or_default()
}

#[derive(Clone)]
pub struct PiperVoice {
    pub name: String,
    pub path: String,
    pub ready: bool,
}
pub fn list_piper_voices() -> Vec<PiperVoice> {
    let dir = tools_root().join("models").join("piper");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !path.is_file() || !name.to_lowercase().ends_with(".onnx") {
            continue;
        }
        let stem = name[..name.len() - 5].to_string();
        let ready = dir.join(format!("{}.json", name)).exists();
        out.push(PiperVoice {
            name: stem,
            path: path.to_string_lossy().to_string(),
            ready,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub struct RunOptions<'a> {
    pub job_id: Option<&'a str>,
    pub input: Option<&'a str>,
    pub on_data: Option<&'a mut dyn FnMut(&str)>,
    pub timeout: Option<Duration>,
}
impl<'a> Default for RunOptions<'a> {
    fn default() -> Self {
        Self {
            job_id: None,
            input: None,
            on_data: None,
            timeout: None,
        }
    }
}

fn push_utf8(
    pending: &mut Vec<u8>,
    chunk: &[u8],
    out: &mut String,
    on_data: &mut Option<&mut dyn FnMut(&str)>,
) {
    pending.extend_from_slice(chunk);
    loop {
        if pending.is_empty() {
            break;
        }
        match std::str::from_utf8(pending) {
            Ok(s) => {
                let text = s.to_string();
                out.push_str(&text);
                if let Some(cb) = on_data.as_mut() {
                    cb(&text);
                }
                pending.clear();
            }
            Err(e) => {
                let valid = e.valid_up_to();
                if valid > 0 {
                    let text = String::from_utf8_lossy(&pending[..valid]).to_string();
                    out.push_str(&text);
                    if let Some(cb) = on_data.as_mut() {
                        cb(&text);
                    }
                    pending.drain(..valid);
                }
                if e.error_len().is_some() {
                    pending.remove(0);
                    out.push('\u{FFFD}');
                } else {
                    break;
                }
            }
        }
    }
    if out.len() > 8 * 1024 * 1024 {
        let mut cut = out.len() - 8 * 1024 * 1024;
        while cut < out.len() && !out.is_char_boundary(cut) {
            cut += 1;
        }
        out.drain(..cut);
    }
}

pub fn run(
    db: &Db,
    exe: &str,
    args: &[String],
    options: RunOptions<'_>,
) -> Result<String, String> {
    run_inner(Some(db), exe, args, options)
}
pub fn run_plain(
    exe: &str,
    args: &[String],
    input: Option<&str>,
    timeout: Option<Duration>,
) -> Result<String, String> {
    run_inner(
        None,
        exe,
        args,
        RunOptions {
            input,
            timeout,
            ..Default::default()
        },
    )
}

fn run_inner(
    db: Option<&Db>,
    exe: &str,
    args: &[String],
    mut options: RunOptions<'_>,
) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("HF_HUB_DISABLE_XET", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().map_err(|_| {
        format!(
            "Không chạy được {}. Kiểm tra dependency trong Settings.",
            Path::new(exe)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| exe.to_string())
        )
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(input) = options.input {
            let _ = stdin.write_all(input.as_bytes());
        }
        drop(stdin);
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let stdout_thread = stdout.map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
    });
    let stderr_thread = stderr.map(|mut s| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let mut buf = [0u8; 4096];
            loop {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        text.push_str(&String::from_utf8_lossy(&buf[..n]));
                        if text.len() > 16000 {
                            text = text[text.len() - 16000..].to_string();
                        }
                    }
                }
            }
            text
        })
    });
    let start = Instant::now();
    let timeout = options.timeout.unwrap_or(Duration::from_secs(12 * 3600));
    let mut out = String::new();
    let mut pending = Vec::new();
    let mut stop_error: Option<String> = None;
    loop {
        while let Ok(chunk) = rx.try_recv() {
            push_utf8(&mut pending, &chunk, &mut out, &mut options.on_data);
        }
        if let (Some(id), Some(db)) = (options.job_id, db) {
            if db.is_cancelled(id) {
                let _ = child.kill();
                stop_error = Some("Đã hủy".into());
                break;
            }
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            stop_error = Some("Tác vụ vượt quá thời gian cho phép".into());
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                let _ = child.kill();
                stop_error = Some(e.to_string());
                break;
            }
        }
    }
    while let Ok(chunk) = rx.try_recv() {
        push_utf8(&mut pending, &chunk, &mut out, &mut options.on_data);
    }
    if let Some(t) = stdout_thread {
        let _ = t.join();
    }
    while let Ok(chunk) = rx.try_recv() {
        push_utf8(&mut pending, &chunk, &mut out, &mut options.on_data);
    }
    if !pending.is_empty() {
        let text = String::from_utf8_lossy(&pending).to_string();
        out.push_str(&text);
        if let Some(cb) = options.on_data.as_mut() {
            cb(&text);
        }
    }
    let stderr_text = stderr_thread
        .and_then(|t| t.join().ok())
        .unwrap_or_default();
    let status = child.wait().map_err(|e| e.to_string())?;
    if let Some(e) = stop_error {
        return Err(e);
    }
    if status.success() {
        Ok(out)
    } else {
        let code = status.code().unwrap_or(-1);
        let tail: String = stderr_text
            .chars()
            .rev()
            .take(3000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        Err(format!(
            "{} thất bại ({}): {}",
            Path::new(exe)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| exe.to_string()),
            code,
            tail
        ))
    }
}

pub fn probe(db: &Db, ffprobe: &str, file: &Path) -> Result<Value, String> {
    let args = vec![
        "-v".into(),
        "error".into(),
        "-show_format".into(),
        "-show_streams".into(),
        "-of".into(),
        "json".into(),
        file.to_string_lossy().to_string(),
    ];
    let text = run(
        db,
        ffprobe,
        &args,
        RunOptions {
            timeout: Some(Duration::from_secs(30)),
            ..Default::default()
        },
    )?;
    serde_json::from_str(&text).map_err(|e| format!("FFprobe trả JSON không hợp lệ: {e}"))
}

static GRAPH_OPTIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
pub fn filter_graph_option(db: &Db, ffmpeg: &str) -> String {
    let cache = GRAPH_OPTIONS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(v) = map.get(ffmpeg) {
            return v.clone();
        }
    }
    let args = vec!["-hide_banner".into(), "-h".into(), "full".into()];
    let option = match run(
        db,
        ffmpeg,
        &args,
        RunOptions {
            timeout: Some(Duration::from_secs(20)),
            ..Default::default()
        },
    ) {
        Ok(help) if help.contains("-filter_complex_script") => "-filter_complex_script",
        _ => "-/filter_complex",
    }
    .to_string();
    if let Ok(mut map) = cache.lock() {
        map.insert(ffmpeg.to_string(), option.clone());
    }
    option
}

fn check_result(f: impl FnOnce() -> Result<(), String>) -> Value {
    match f() {
        Ok(()) => json!({"ready": true, "message": "Ready"}),
        Err(e) => json!({"ready": false, "message": e}),
    }
}

pub fn dependencies(db: &Db, s: &Settings) -> Value {
    let ffmpeg = check_result(|| {
        run_plain(&s.ffmpeg, &["-version".into()], None, Some(Duration::from_secs(15)))?;
        Ok(())
    });
    let ffprobe = check_result(|| {
        run_plain(&s.ffprobe, &["-version".into()], None, Some(Duration::from_secs(15)))?;
        Ok(())
    });
    let whisper = check_result(|| {
        run_plain(
            &s.python,
            &["-c".into(), "import faster_whisper; print('Ready')".into()],
            None,
            Some(Duration::from_secs(30)),
        )?;
        if s.whisper_model.is_empty()
            || !Path::new(&s.whisper_model).join("model.bin").exists()
        {
            return Err("Chưa tải model Whisper. Vào Cài đặt → Quản lý model.".into());
        }
        Ok(())
    });
    let rapidocr = check_result(|| {
        run_plain(
            &s.python,
            &[
                "-c".into(),
                "import rapidocr, onnxruntime, av; print('RapidOCR + ONNX Runtime ready')".into(),
            ],
            None,
            Some(Duration::from_secs(30)),
        )?;
        Ok(())
    });
    let piper = check_result(|| {
        run_plain(&s.piper, &["--help".into()], None, Some(Duration::from_secs(15)))?;
        if s.piper_model.is_empty()
            || !Path::new(&s.piper_model).exists()
            || !Path::new(&format!("{}.json", s.piper_model)).exists()
        {
            return Err("Cần model .onnx và .onnx.json trong Settings".into());
        }
        Ok(())
    });
    let local = check_result(|| {
        let base = s.base_url.trim_end_matches('/');
        let url = if s.provider == "ollama" {
            format!("{}/api/tags", base)
        } else {
            format!("{}/models", base)
        };
        let mut req = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(10))
            .build()
            .get(&url);
        if let Some(key) = &s.api_key {
            req = req.set("Authorization", &format!("Bearer {}", key));
        }
        req.call().map_err(|e| e.to_string())?;
        Ok(())
    });
    json!({
        "ffmpeg": ffmpeg,
        "ffprobe": ffprobe,
        "whisper": whisper,
        "rapidocr": rapidocr,
        "piper": piper,
        "local": local,
    })
}

pub fn basename(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}
