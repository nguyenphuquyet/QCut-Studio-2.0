use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use serde::Serialize;
use serde_json::{json, Value};

use crate::model::*;
use crate::process::{
    hidden_command, installed_whisper_models, whisper_env_bundled, whisper_env_ready,
    whisper_model_dir, whisper_models_root, whisper_python_exe_in, whisper_python_root,
    whisper_python_root_active,
};

const PYTHON_RELEASE: &str = "20261215";
const PYTHON_VERSION: &str = "3.12.16";
const RUNTIME_MIN_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhisperDownloadState {
    pub status: String,
    pub downloaded: f64,
    pub total: f64,
    pub progress: f64,
    pub error: String,
    pub started_at: u64,
}

static DOWNLOADS: OnceLock<Mutex<HashMap<String, WhisperDownloadState>>> = OnceLock::new();
fn downloads() -> &'static Mutex<HashMap<String, WhisperDownloadState>> {
    DOWNLOADS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Debug)]
struct EnvState {
    status: String,
    progress: f64,
    detail: String,
    error: String,
}

static ENV_STATE: OnceLock<Mutex<EnvState>> = OnceLock::new();
fn env_state() -> &'static Mutex<EnvState> {
    ENV_STATE.get_or_init(|| {
        Mutex::new(EnvState {
            status: "idle".into(),
            progress: 0.0,
            detail: "Chưa cài đặt môi trường Whisper.".into(),
            error: String::new(),
        })
    })
}

fn env_update(status: Option<&str>, progress: Option<f64>, detail: Option<&str>, error: Option<&str>) {
    if let Ok(mut state) = env_state().lock() {
        if let Some(st) = status {
            state.status = st.to_string();
        }
        if let Some(p) = progress {
            state.progress = p.clamp(0.0, 100.0);
        }
        if let Some(d) = detail {
            state.detail = d.to_string();
        }
        if let Some(e) = error {
            state.error = e.to_string();
        }
    }
}

fn env_snapshot(root: &Path) -> Value {
    let ready = whisper_env_ready(root);
    let bundled = whisper_env_bundled(root);
    let state = env_state()
        .lock()
        .map(|s| s.clone())
        .unwrap_or(EnvState {
            status: "idle".into(),
            progress: 0.0,
            detail: String::new(),
            error: String::new(),
        });
    let installing = state.status == "installing";
    let (status, progress, detail, error) = if installing {
        (state.status, state.progress, state.detail, String::new())
    } else if ready {
        (
            "done".to_string(),
            100.0,
            if bundled {
                "Môi trường Whisper có sẵn trong bộ cài (Python + faster-whisper).".to_string()
            } else {
                "Môi trường Whisper đã sẵn sàng (Python + faster-whisper).".to_string()
            },
            String::new(),
        )
    } else if state.status == "error" && !state.error.is_empty() {
        (
            "error".to_string(),
            state.progress,
            if state.detail.is_empty() {
                "Cài đặt môi trường Whisper thất bại.".to_string()
            } else {
                state.detail
            },
            state.error,
        )
    } else {
        (
            "idle".to_string(),
            0.0,
            "Chưa tìm thấy môi trường Whisper đi kèm (tools/python + faster-whisper).".to_string(),
            String::new(),
        )
    };
    json!({
        "status": status,
        "installing": installing,
        "installed": ready || status == "done",
        "bundled": bundled,
        "progress": progress.round(),
        "detail": detail,
        "error": error,
        "python": whisper_python_root_active(root).to_string_lossy().to_string(),
        "log": root.join("whisper-env-install.log").to_string_lossy().to_string(),
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn file_size(file: &Path) -> u64 {
    fs::metadata(file).map(|m| m.len()).unwrap_or(0)
}

fn update_state(id: &str, downloaded: f64, status: Option<&str>) {
    if let Ok(mut map) = downloads().lock() {
        if let Some(state) = map.get_mut(id) {
            state.downloaded = downloaded;
            if let Some(st) = status {
                state.status = st.to_string();
            }
            state.progress = if state.status == "done" {
                100.0
            } else {
                ((downloaded / state.total.max(1.0)) * 100.0)
                    .round()
                    .min(99.0)
            };
        }
    }
}

fn download_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(30))
            .timeout_read(Duration::from_secs(120))
            .timeout_write(Duration::from_secs(30))
            .redirects(10)
            .build()
    })
}

/// Resumable HTTP download into `target` using a `.part` sibling file.
fn download_url(
    url: &str,
    target: &Path,
    min_bytes: u64,
    label: &str,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if file_size(target) >= min_bytes {
        return Ok(());
    }
    if file_size(target) > 0 {
        let _ = fs::remove_file(target);
    }
    let part = PathBuf::from(format!("{}.part", target.to_string_lossy()));
    let mut start = file_size(&part);
    loop {
        let mut req = download_agent()
            .get(url)
            .set("Accept", "application/octet-stream")
            .set("User-Agent", "QCut-Studio");
        if start > 0 {
            req = req.set("Range", &format!("bytes={}-", start));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(416, _)) if start > 0 => {
                if file_size(&part) >= min_bytes {
                    fs::rename(&part, target).map_err(|e| e.to_string())?;
                    return Ok(());
                }
                let _ = fs::remove_file(&part);
                start = 0;
                on_progress(0, None);
                continue;
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("Tải {} thất bại (HTTP {})", label, code));
            }
            Err(e) => return Err(format!("Tải {} thất bại: {}", label, e)),
        };
        let status = resp.status();
        if start > 0 && status != 206 {
            start = 0;
            on_progress(0, None);
        }
        let content_len: Option<u64> = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let expected_total = content_len.map(|c| c + start);
        let mut reader = resp.into_reader();
        let mut file = if start > 0 {
            fs::OpenOptions::new().append(true).open(&part)
        } else {
            fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part)
        }
        .map_err(|e| e.to_string())?;
        let mut got = start;
        let mut buf = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    got += n as u64;
                    on_progress(got, expected_total);
                }
                Err(e) => return Err(format!("Tải {} thất bại: {}", label, e)),
            }
        }
        drop(file);
        let got = file_size(&part);
        if let Some(exp) = expected_total {
            if got < exp {
                return Err(format!(
                    "Tải {} chưa đủ ({} / {} byte). Bấm tải lại để tiếp tục.",
                    label, got, exp
                ));
            }
        }
        if got < min_bytes {
            return Err(format!(
                "Tải {} chưa đủ ({} / {} byte). Bấm tải lại để tiếp tục.",
                label, got, min_bytes
            ));
        }
        fs::rename(&part, target).map_err(|e| e.to_string())?;
        return Ok(());
    }
}

fn download_file(
    repo: &str,
    name: &str,
    directory: &Path,
    min_bytes: u64,
    on_progress: &mut dyn FnMut(u64),
) -> Result<(), String> {
    let target = directory.join(name);
    if file_size(&target) >= min_bytes {
        on_progress(file_size(&target));
        return Ok(());
    }
    if file_size(&target) > 0 {
        // Leftover truncated file from an interrupted run: drop it and download again.
        let _ = fs::remove_file(&target);
    }
    let part = PathBuf::from(format!("{}.part", target.to_string_lossy()));
    let mut start = file_size(&part);
    let url = format!("https://huggingface.co/{}/resolve/main/{}", repo, name);
    let token = std::env::var("HF_TOKEN").ok().unwrap_or_default();
    let mut signed_in = false;
    loop {
        let mut req = download_agent()
            .get(&url)
            .set("Accept", "application/octet-stream")
            .set("User-Agent", "QCut-Studio");
        if start > 0 {
            req = req.set("Range", &format!("bytes={}-", start));
        }
        if !token.is_empty() && !signed_in {
            req = req.set("Authorization", &format!("Bearer {}", token));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(416, _)) if start > 0 => {
                if file_size(&part) >= min_bytes {
                    fs::rename(&part, &target).map_err(|e| e.to_string())?;
                    on_progress(file_size(&target));
                    return Ok(());
                }
                // Part file is bigger than / unrelated to the remote file: start over.
                let _ = fs::remove_file(&part);
                start = 0;
                on_progress(0);
                continue;
            }
            Err(ureq::Error::Status(403, _)) if !token.is_empty() && !signed_in => {
                // Some CDN redirects drop auth headers; retry without auth once.
                signed_in = true;
                continue;
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("Tải {} thất bại (HTTP {})", name, code));
            }
            Err(e) => return Err(format!("Tải {} thất bại: {}", name, e)),
        };
        let status = resp.status();
        // A CDN may ignore Range and return 200: restart writing from the beginning.
        if start > 0 && status != 206 {
            start = 0;
            on_progress(0);
        }
        let content_len: Option<u64> = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let expected_total: Option<u64> = content_len.map(|c| c + start);
        let mut reader = resp.into_reader();
        let mut file = if start > 0 {
            fs::OpenOptions::new().append(true).open(&part)
        } else {
            fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part)
        }
        .map_err(|e| e.to_string())?;
        let mut got = start;
        let mut buf = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    got += n as u64;
                    on_progress(got);
                }
                Err(e) => return Err(format!("Tải {} thất bại: {}", name, e)),
            }
        }
        drop(file);
        let got = file_size(&part);
        if let Some(exp) = expected_total {
            if got < exp {
                return Err(format!(
                    "Tải {} chưa đủ ({} / {} byte). Bấm tải lại để tiếp tục.",
                    name, got, exp
                ));
            }
        }
        if got < min_bytes {
            return Err(format!(
                "Tải {} chưa đủ ({} / {} byte). Bấm tải lại để tiếp tục.",
                name, got, min_bytes
            ));
        }
        fs::rename(&part, &target).map_err(|e| e.to_string())?;
        on_progress(got);
        return Ok(());
    }
}

fn run_download(root: PathBuf, model: &'static WhisperModelDef) {
    let id = model.id.to_string();
    let result: Result<(), String> = (|| {
        let directory = whisper_model_dir(&root, &id);
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let mut base = 0.0f64;
        for file in model.files {
            let min_bytes = (file.bytes as f64 * 0.97) as u64;
            download_file(model.repo, file.name, &directory, min_bytes, &mut |got| {
                update_state(&id, base + got as f64, None);
            })?;
            base += file.bytes as f64;
            update_state(&id, base, None);
        }
        for file in model.files {
            let min_bytes = (file.bytes as f64 * 0.97) as u64;
            if file_size(&directory.join(file.name)) < min_bytes {
                return Err(format!("Model thiếu file sau khi tải: {}", file.name));
            }
        }
        update_state(&id, model.bytes as f64, Some("done"));
        Ok(())
    })();
    if let Err(err) = result {
        if let Ok(mut map) = downloads().lock() {
            if let Some(state) = map.get_mut(&id) {
                state.status = "error".into();
                state.error = err;
            }
        }
    }
}

pub fn whisper_model_status(root: &Path) -> Value {
    let installed: HashMap<String, (String, u64)> = installed_whisper_models(root)
        .into_iter()
        .map(|m| (m.id, (m.path, m.bytes)))
        .collect();
    let map = downloads().lock().ok().map(|m| m.clone()).unwrap_or_default();
    let mut models: Vec<Value> = Vec::new();
    for m in WHISPER_MODELS.iter() {
        let local = installed.get(m.id);
        let download = map.get(m.id);
        models.push(json!({
            "id": m.id,
            "label": m.label,
            "description": m.description,
            "size": m.bytes,
            "sizeLabel": format_bytes(m.bytes as f64),
            "recommended": m.recommended,
            "installed": local.is_some(),
            "path": local.map(|x| x.0.clone()).unwrap_or_default(),
            "installedBytes": local.map(|x| x.1).unwrap_or(0),
            "download": download,
        }));
    }
    let any_installed = models
        .iter()
        .any(|m| m.get("installed").and_then(Value::as_bool).unwrap_or(false));
    json!({
        "root": whisper_models_root(root).to_string_lossy().to_string(),
        "anyInstalled": any_installed,
        "env": env_snapshot(root),
        "models": models,
    })
}

pub fn start_whisper_download(root: &Path, id: &str) -> Result<WhisperDownloadState, String> {
    let model = WHISPER_MODELS
        .iter()
        .find(|m| m.id == id.trim())
        .ok_or_else(|| "Model Whisper không hợp lệ".to_string())?;
    {
        let map = downloads().lock().map_err(|_| "download lock".to_string())?;
        if let Some(cur) = map.get(model.id) {
            if cur.status == "downloading" {
                return Ok(cur.clone());
            }
        }
        if map.values().any(|d| d.status == "downloading") {
            return Err("Đang tải một model khác. Chờ hoàn tất rồi tải tiếp.".into());
        }
    }
    let state = WhisperDownloadState {
        status: "downloading".into(),
        downloaded: 0.0,
        total: model.bytes as f64,
        progress: 0.0,
        error: String::new(),
        started_at: now_ms(),
    };
    {
        let mut map = downloads().lock().map_err(|_| "download lock".to_string())?;
        map.insert(model.id.to_string(), state.clone());
    }
    let root = root.to_path_buf();
    std::thread::spawn(move || run_download(root, model));
    Ok(state)
}

pub fn remove_whisper_model(root: &Path, id: &str) -> Result<Value, String> {
    if !WHISPER_MODELS.iter().any(|m| m.id == id) {
        return Err("Model Whisper không hợp lệ".into());
    }
    {
        let map = downloads().lock().map_err(|_| "download lock".to_string())?;
        if map
            .get(id)
            .map(|d| d.status == "downloading")
            .unwrap_or(false)
        {
            return Err("Model đang được tải, không thể xóa".into());
        }
    }
    let dir = whisper_model_dir(root, id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    // Legacy layout from earlier builds.
    for legacy in [
        whisper_models_root(root).join(format!("faster-whisper-{}", id)),
        whisper_models_root(root).join(format!("ggml-{}.bin", id)),
    ] {
        if legacy.is_dir() {
            let _ = fs::remove_dir_all(&legacy);
        } else if legacy.is_file() {
            let _ = fs::remove_file(&legacy);
        }
    }
    if let Ok(mut map) = downloads().lock() {
        map.remove(id);
    }
    Ok(json!({"ok": true}))
}

// ---------------------------------------------------------------------------
// Whisper runtime environment: standalone Python + faster-whisper (pip)
// ---------------------------------------------------------------------------

fn python_triple() -> Result<&'static str, String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Ok("x86_64-pc-windows-msvc");
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        return Ok("aarch64-pc-windows-msvc");
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        return Ok("x86_64-unknown-linux-gnu");
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        return Ok("aarch64-unknown-linux-gnu");
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        return Ok("x86_64-apple-darwin");
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Ok("aarch64-apple-darwin");
    }
    #[allow(unreachable_code)]
    Err(format!(
        "Chưa hỗ trợ tải Python runtime cho nền tảng {} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    ))
}

fn python_runtime_url(triple: &str) -> String {
    format!(
        "https://github.com/astral-sh/python-build-standalone/releases/download/{}/cpython-{}+{}-{}-install_only_stripped.tar.gz",
        PYTHON_RELEASE, PYTHON_VERSION, PYTHON_RELEASE, triple
    )
}

fn python_archive_path(root: &Path, triple: &str) -> PathBuf {
    root.join("tools")
        .join("_downloads")
        .join(format!(
            "python-runtime-{}-{}.tar.gz",
            PYTHON_VERSION, triple
        ))
}

/// Strip the top-level `python/` folder from a tar entry path and reject unsafe
/// paths (absolute, drive prefixes, `..`).
fn stripped_relative(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let first = parts.next()?;
    let mut out = PathBuf::new();
    let mut first_is_python = false;
    if let Component::Normal(name) = first {
        if name.to_string_lossy().eq_ignore_ascii_case("python") {
            first_is_python = true;
        } else if !name.is_empty() {
            out.push(name);
        }
    } else {
        return None;
    }
    for comp in parts {
        match comp {
            Component::Normal(name) => {
                if !name.is_empty() {
                    out.push(name);
                }
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() && !first_is_python {
        return None;
    }
    Some(out)
}

fn sanitize_link_target(target: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut comps = target.components().peekable();
    let mut first = true;
    while let Some(comp) = comps.next() {
        match comp {
            Component::Normal(name) => {
                if first
                    && comps.peek().is_some()
                    && name.to_string_lossy().eq_ignore_ascii_case("python")
                {
                    first = false;
                    continue;
                }
                first = false;
                out.push(name);
            }
            Component::CurDir => {
                first = false;
            }
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32, is_dir: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mut perm = mode & 0o777;
    if perm == 0 {
        perm = if is_dir { 0o755 } else { 0o644 };
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(perm));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32, _is_dir: bool) {}

fn extract_python_archive(archive_path: &Path, staging: &Path) -> Result<(), String> {
    if staging.exists() {
        fs::remove_dir_all(staging).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    let file = File::open(archive_path)
        .map_err(|e| format!("Không mở được gói Python runtime: {}", e))?;
    let decoder = GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let mut count = 0usize;
    let entries = archive.entries().map_err(|e| e.to_string())?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("Gói Python runtime bị lỗi: {}", e))?;
        let raw_path = entry
            .path()
            .map_err(|e| format!("Đường dẫn trong gói Python không hợp lệ: {}", e))?
            .into_owned();
        let rel = match stripped_relative(&raw_path) {
            Some(r) => r,
            None => continue,
        };
        if rel.as_os_str().is_empty() {
            fs::create_dir_all(staging).map_err(|e| e.to_string())?;
            continue;
        }
        let dest = staging.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let kind = entry.header().entry_type();
        let mode = entry.header().mode().unwrap_or(0o644);
        if kind.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            set_mode(&dest, mode, true);
        } else if kind.is_symlink() {
            let link = entry
                .link_name()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Symlink thiếu đích trong gói Python".to_string())?;
            let target = sanitize_link_target(&link)
                .ok_or_else(|| "Symlink không an toàn trong gói Python".to_string())?;
            if dest.exists() || dest.symlink_metadata().is_ok() {
                let _ = fs::remove_file(&dest);
            }
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&target, &dest).map_err(|e| e.to_string())?;
            }
            #[cfg(not(unix))]
            {
                // Windows standalone builds normally contain no symlinks; fall back
                // to copying the target if one appears in another platform's archive.
                let src = staging.join(&target);
                if src.is_file() {
                    fs::copy(&src, &dest).map_err(|e| e.to_string())?;
                } else if src.is_dir() {
                    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                }
            }
        } else if kind.is_hard_link() {
            let link = entry
                .link_name()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Hardlink thiếu đích trong gói Python".to_string())?;
            let target = sanitize_link_target(&link)
                .ok_or_else(|| "Hardlink không an toàn trong gói Python".to_string())?;
            let src = staging.join(&target);
            if dest.exists() {
                let _ = fs::remove_file(&dest);
            }
            if fs::hard_link(&src, &dest).is_err() {
                fs::copy(&src, &dest).map_err(|e| e.to_string())?;
            }
        } else if kind.is_file() {
            if dest.exists() {
                let _ = fs::remove_file(&dest);
            }
            let mut out = File::create(&dest).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
            set_mode(&dest, mode, false);
        } else {
            continue;
        }
        count += 1;
    }
    if count == 0 {
        return Err("Gói Python runtime rỗng hoặc không đúng định dạng".into());
    }
    Ok(())
}

fn install_runtime(root: &Path) -> Result<(), String> {
    let tools_dir = root.join("tools");
    fs::create_dir_all(&tools_dir).map_err(|e| e.to_string())?;
    let triple = python_triple()?;
    let url = python_runtime_url(triple);
    let archive = python_archive_path(root, triple);
    if let Some(parent) = archive.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mut downloaded_now = false;
    let mut last_emit = Instant::now() - Duration::from_secs(2);
    let mut download = |archive: &Path, downloaded_now: &mut bool| -> Result<(), String> {
        if file_size(archive) < RUNTIME_MIN_BYTES {
            env_update(
                Some("installing"),
                Some(3.0),
                Some("Đang tải Python runtime..."),
                Some(""),
            );
            let mut cb = |got: u64, total: Option<u64>| {
                if last_emit.elapsed() < Duration::from_millis(120) {
                    return;
                }
                last_emit = Instant::now();
                let est_total = total.unwrap_or(22_400_000);
                let fraction = (got as f64 / est_total.max(1) as f64).clamp(0.0, 1.0);
                env_update(
                    None,
                    Some(3.0 + fraction * 30.0),
                    Some("Đang tải Python runtime..."),
                    None,
                );
            };
            download_url(&url, archive, RUNTIME_MIN_BYTES, "Python runtime", &mut cb)?;
            *downloaded_now = true;
        } else {
            env_update(
                Some("installing"),
                Some(33.0),
                Some("Đã có Python runtime trong bộ đệm, bỏ qua tải..."),
                Some(""),
            );
        }
        Ok(())
    };
    download(&archive, &mut downloaded_now)?;

    let staging = tools_dir.join("python.staging");
    env_update(
        None,
        Some(36.0),
        Some("Đang giải nén Python runtime..."),
        None,
    );
    if let Err(first_err) = extract_python_archive(&archive, &staging) {
        if downloaded_now {
            return Err(first_err);
        }
        // Cached archive may be corrupted from an interrupted download: fetch it again once.
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(&staging);
        download(&archive, &mut downloaded_now)?;
        env_update(
            None,
            Some(36.0),
            Some("Đang giải nén Python runtime..."),
            None,
        );
        extract_python_archive(&archive, &staging)?;
    }

    let python_root = whisper_python_root(root);
    if python_root.exists() {
        env_update(
            None,
            Some(40.0),
            Some("Đang thay thế Python runtime cũ..."),
            None,
        );
        fs::remove_dir_all(&python_root).map_err(|e| {
            format!(
                "Không xóa được thư mục Python cũ {}: {}",
                python_root.display(),
                e
            )
        })?;
    }
    if let Some(parent) = python_root.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::rename(&staging, &python_root).map_err(|e| {
        format!(
            "Không chuyển được Python runtime vào {}: {}",
            python_root.display(),
            e
        )
    })?;
    let python = whisper_python_exe_in(&python_root);
    if !python.is_file() {
        return Err(format!(
            "Không tìm thấy Python sau khi giải nén: {}",
            python.display()
        ));
    }

    let log_path = root.join("whisper-env-install.log");
    let log_file = File::create(&log_path)
        .map_err(|e| format!("Không tạo được log cài đặt {}: {}", log_path.display(), e))?;
    let log_err = log_file.try_clone().map_err(|e| e.to_string())?;
    env_update(
        None,
        Some(48.0),
        Some("Đang cài đặt faster-whisper..."),
        None,
    );
    let mut cmd = hidden_command(&python.to_string_lossy());
    cmd.args([
        "-m",
        "pip",
        "install",
        "--no-cache-dir",
        "--disable-pip-version-check",
        "--no-warn-script-location",
        "--progress-bar",
        "off",
        "faster-whisper",
    ])
    .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
    .env("PYTHONNOUSERSITE", "1")
    .env("PYTHONUTF8", "1")
    .stdin(Stdio::null())
    .stdout(Stdio::from(log_file))
    .stderr(Stdio::from(log_err));
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Không chạy được pip trong Python runtime ({}): {}",
            python.display(),
            e
        )
    })?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let elapsed = started.elapsed().as_secs_f64();
        let progress = 50.0 + 38.0 * (1.0 - (-elapsed / 35.0).exp());
        env_update(None, Some(progress.min(88.0)), None, None);
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        let tail = crate::diag::tail_lines(&log_path, 6);
        let detail = tail.join(" | ");
        return Err(format!(
            "Cài đặt faster-whisper thất bại (mã {}).{} Xem log: {}",
            code,
            if detail.is_empty() {
                String::new()
            } else {
                format!(" {}", detail)
            },
            log_path.display()
        ));
    }

    env_update(
        None,
        Some(94.0),
        Some("Đang kiểm tra môi trường Whisper..."),
        None,
    );
    let mut check = hidden_command(&python.to_string_lossy());
    check
        .args([
            "-c",
            "import faster_whisper, ctranslate2; print(ctranslate2.__version__)",
        ])
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = check
        .output()
        .map_err(|e| format!("Không kiểm tra được môi trường Whisper: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(4).collect();
        let msg = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
        return Err(format!(
            "Không import được faster-whisper sau khi cài đặt: {}",
            if msg.is_empty() {
                "lỗi không rõ".to_string()
            } else {
                msg
            }
        ));
    }
    if !whisper_env_ready(root) {
        return Err("Môi trường Whisper chưa sẵn sàng sau khi cài đặt. Hãy bấm Cài lại / Sửa lỗi.".into());
    }
    env_update(
        Some("done"),
        Some(100.0),
        Some("Môi trường Whisper đã sẵn sàng."),
        Some(""),
    );
    Ok(())
}

fn run_env_install(root: PathBuf) {
    if let Err(err) = install_runtime(&root) {
        env_update(
            Some("error"),
            None,
            Some("Cài đặt môi trường Whisper thất bại."),
            Some(&err),
        );
    }
}

/// Start installing the standalone Python runtime + faster-whisper if needed.
pub fn start_whisper_env_install(root: &Path) -> Result<Value, String> {
    if whisper_env_ready(root) {
        return Ok(env_snapshot(root));
    }
    {
        let mut state = env_state().lock().map_err(|_| "env lock".to_string())?;
        if state.status == "installing" {
            drop(state);
            return Ok(env_snapshot(root));
        }
        state.status = "installing".into();
        state.progress = 1.0;
        state.detail = "Đang chuẩn bị cài đặt môi trường Whisper...".into();
        state.error.clear();
    }
    let worker_root = root.to_path_buf();
    std::thread::spawn(move || run_env_install(worker_root));
    Ok(env_snapshot(root))
}

/// Force a clean reinstall of the Whisper runtime (recovers failed/interrupted installs).
pub fn reinstall_whisper_env(root: &Path) -> Result<Value, String> {
    {
        let state = env_state().lock().map_err(|_| "env lock".to_string())?;
        if state.status == "installing" {
            return Err("Đang cài đặt môi trường Whisper. Chờ hoàn tất rồi thử lại.".into());
        }
    }
    let python_root = whisper_python_root(root);
    if python_root.exists() {
        fs::remove_dir_all(&python_root).map_err(|e| {
            format!(
                "Không xóa được môi trường Python cũ {}: {}",
                python_root.display(),
                e
            )
        })?;
    }
    let staging = root.join("tools").join("python.staging");
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    {
        let mut state = env_state().lock().map_err(|_| "env lock".to_string())?;
        state.status = "installing".into();
        state.progress = 1.0;
        state.detail = "Đang chuẩn bị cài lại môi trường Whisper...".into();
        state.error.clear();
    }
    let worker_root = root.to_path_buf();
    std::thread::spawn(move || run_env_install(worker_root));
    Ok(env_snapshot(root))
}

pub fn whisper_env_status(root: &Path) -> Value {
    env_snapshot(root)
}
