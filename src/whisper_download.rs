use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

use crate::model::*;
use crate::process::{installed_whisper_models, whisper_model_file, whisper_models_root};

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

fn state_downloaded(id: &str) -> f64 {
    downloads()
        .lock()
        .ok()
        .and_then(|m| m.get(id).map(|s| s.downloaded))
        .unwrap_or(0.0)
}

fn download_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(30))
            .timeout_read(Duration::from_secs(90))
            .timeout_write(Duration::from_secs(30))
            .redirects(10)
            .build()
    })
}

fn download_file(
    repo: &str,
    name: &str,
    directory: &Path,
    id: &str,
    min_bytes: u64,
) -> Result<(), String> {
    let target = directory.join(name);
    let part = PathBuf::from(format!("{}.part", target.to_string_lossy()));
    if file_size(&target) >= min_bytes {
        return Ok(());
    }
    if file_size(&target) > 0 {
        // Leftover truncated file from an older version: drop it and download again.
        let _ = fs::remove_file(&target);
    }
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
                    return Ok(());
                }
                // Part file is bigger than / unrelated to the remote file: start over.
                let _ = fs::remove_file(&part);
                start = 0;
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
            let cur = state_downloaded(id);
            update_state(id, (cur - start as f64).max(0.0), None);
            start = 0;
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
        let mut buf = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    let cur = state_downloaded(id);
                    update_state(id, cur + n as f64, None);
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
        return Ok(());
    }
}

fn run_download(root: PathBuf, id: String, repo: &'static str, bytes: u64) {
    let result: Result<(), String> = (|| {
        let target = whisper_model_file(&root, &id);
        let directory = target
            .parent()
            .ok_or_else(|| "Đường dẫn model Whisper không hợp lệ".to_string())?
            .to_path_buf();
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let part = PathBuf::from(format!("{}.part", target.to_string_lossy()));
        let existing = file_size(&target) + file_size(&part);
        update_state(&id, existing as f64, None);
        let name = format!("ggml-{}.bin", id);
        let min_bytes = (bytes as f64 * 0.97) as u64;
        download_file(repo, &name, &directory, &id, min_bytes)?;
        if file_size(&target) < min_bytes {
            return Err(format!("Model thiếu file sau khi tải: {}", name));
        }
        let cur = state_downloaded(&id);
        update_state(&id, cur.max(bytes as f64), Some("done"));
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
    let model_id = model.id.to_string();
    let repo = model.repo;
    let bytes = model.bytes;
    std::thread::spawn(move || run_download(root, model_id, repo, bytes));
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
    let target = whisper_model_file(root, id);
    if target.exists() {
        fs::remove_file(&target).map_err(|e| e.to_string())?;
    }
    let part = PathBuf::from(format!("{}.part", target.to_string_lossy()));
    if part.exists() {
        fs::remove_file(&part).map_err(|e| e.to_string())?;
    }
    let legacy = whisper_models_root(root).join(format!("faster-whisper-{}", id));
    if legacy.exists() {
        fs::remove_dir_all(&legacy).map_err(|e| e.to_string())?;
    }
    if let Ok(mut map) = downloads().lock() {
        map.remove(id);
    }
    Ok(json!({"ok": true}))
}
