use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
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
            // macOS .app bundle: the executable lives in Contents/MacOS while
            // resources (tools/, assets/, public/, licenses/) live in
            // Contents/Resources.
            #[cfg(target_os = "macos")]
            {
                if dir
                    .file_name()
                    .map(|n| n.to_string_lossy() == "MacOS")
                    .unwrap_or(false)
                {
                    if let Some(contents) = dir.parent() {
                        let resources = contents.join("Resources");
                        if resources.is_dir() {
                            return resources;
                        }
                    }
                }
            }
            let p = dir.to_string_lossy().replace('\\', "/").to_lowercase();
            if !p.contains("/target/debug") && !p.contains("/target/release") {
                return dir.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Directory holding bundled runtime tools (`tools/`: ffmpeg, piper, models).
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
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return Some(
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                        .join("QCut Studio")
                        .join("data"),
                );
            }
        }
    }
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
    // macOS: keep user data in ~/Library/Application Support. The .app bundle
    // is replaced on update and read-only when Gatekeeper translocates it.
    #[cfg(target_os = "macos")]
    {
        if let Some(dir) = user_data_dir() {
            return dir;
        }
    }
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
    data_root.join("models").join("faster-whisper")
}
pub fn whisper_model_dir(data_root: &Path, id: &str) -> PathBuf {
    whisper_models_root(data_root).join(id)
}
pub fn whisper_worker_script() -> PathBuf {
    tools_root().join("whisper").join("whisper_worker.py")
}
/// Python runtime bundled with the installer/package under `tools/python/`.
pub fn whisper_bundled_python_root() -> PathBuf {
    tools_root().join("python")
}
/// Fallback location used when the app downloads/repairs the Python runtime
/// itself (dev builds without bundled `tools/python/` or recovery installs).
pub fn whisper_python_root(data_root: &Path) -> PathBuf {
    data_root.join("tools").join("python")
}
pub fn whisper_python_exe_in(root: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        root.join("python.exe")
    }
    #[cfg(not(windows))]
    {
        for name in ["python3", "python3.12", "python"] {
            let candidate = root.join("bin").join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
        root.join("bin").join("python3")
    }
}
pub fn whisper_python_exe(data_root: &Path) -> PathBuf {
    whisper_python_exe_in(&whisper_python_root_active(data_root))
}
fn whisper_site_packages_has(root: &Path, pkg: &str) -> bool {
    let mut dirs = vec![root.join("Lib").join("site-packages")];
    if let Ok(rd) = std::fs::read_dir(root.join("lib")) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("python") {
                dirs.push(entry.path().join("site-packages"));
            }
        }
    }
    dirs.into_iter()
        .any(|dir| dir.join(pkg).join("__init__.py").is_file())
}
fn whisper_env_root_ready(root: &Path) -> bool {
    whisper_python_exe_in(root).is_file()
        && whisper_site_packages_has(root, "faster_whisper")
        && whisper_site_packages_has(root, "ctranslate2")
}
/// Active runtime root: a repaired/downloaded runtime in the data directory
/// overrides the bundled one; otherwise use `tools/python/` shipped with the app.
pub fn whisper_python_root_active(data_root: &Path) -> PathBuf {
    let fallback = whisper_python_root(data_root);
    if whisper_env_root_ready(&fallback) {
        fallback
    } else {
        whisper_bundled_python_root()
    }
}
pub fn whisper_env_ready(data_root: &Path) -> bool {
    whisper_env_root_ready(&whisper_python_root(data_root))
        || whisper_env_root_ready(&whisper_bundled_python_root())
}
pub fn whisper_env_bundled(data_root: &Path) -> bool {
    !whisper_env_root_ready(&whisper_python_root(data_root))
        && whisper_env_root_ready(&whisper_bundled_python_root())
}
fn whisper_model_dir_size(def: &crate::model::WhisperModelDef, dir: &Path) -> Option<u64> {
    let mut total = 0u64;
    for file in def.files {
        let meta = std::fs::metadata(dir.join(file.name)).ok()?;
        if !meta.is_file() || meta.len() < (file.bytes as f64 * 0.97) as u64 {
            return None;
        }
        total += meta.len();
    }
    Some(total)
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
        // No voice configured yet: prefer the bundled lively female voice, then
        // fall back to the first available bundled Piper voice.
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
            let preferred = names
                .iter()
                .find(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().eq_ignore_ascii_case(DEFAULT_PIPER_VOICE_FILE))
                        .unwrap_or(false)
                })
                .cloned();
            if let Some(pick) = preferred.or_else(|| names.into_iter().next()) {
                piper_model = pick.to_string_lossy().to_string();
            }
        }
    }
    s.piper_model = piper_model;
    s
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
        if let Some(bytes) = whisper_model_dir_size(m, &dir) {
            out.push(InstalledWhisperModel {
                id: m.id.to_string(),
                label: m.label.to_string(),
                path: dir.to_string_lossy().to_string(),
                bytes,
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
            if !inside_legacy
                && candidate.is_dir()
                && candidate.join("config.json").is_file()
                && candidate.join("model.bin").is_file()
            {
                return candidate.to_string_lossy().to_string();
            }
        }
        let id = crate::model::whisper_model_id(v);
        if !id.is_empty() {
            let dir = whisper_model_dir(data_root, &id);
            if let Some(def) = WHISPER_MODELS.iter().find(|m| m.id == id) {
                if whisper_model_dir_size(def, &dir).is_some() {
                    return dir.to_string_lossy().to_string();
                }
            }
            return String::new();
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

/// Bundled default Piper voice (`Nữ hoạt ngôn`).
pub const DEFAULT_PIPER_VOICE_FILE: &str = "CapcutNuHoatNgon.onnx";

/// Friendly Vietnamese label for a Piper voice name or path.
pub fn piper_voice_label(name_or_path: &str) -> String {
    let file = name_or_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name_or_path)
        .trim();
    let stem = if file.to_ascii_lowercase().ends_with(".onnx") && file.len() > 5 {
        &file[..file.len() - 5]
    } else if file.to_ascii_lowercase().ends_with(".json") && file.len() > 5 {
        &file[..file.len() - 5]
    } else {
        file
    };
    match stem.to_ascii_lowercase().as_str() {
        "capcutnuhoatngon" => format!("Nữ hoạt ngôn ({})", stem),
        "capcutnamtutin" => format!("Nam tự tin ({})", stem),
        _ => stem.to_string(),
    }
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

pub fn hidden_command(exe: &str) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    // Unix: let bundled helpers (e.g. Piper) find shared libraries shipped next
    // to the executable instead of relying on the user's environment.
    #[cfg(unix)]
    {
        if let Some(dir) = Path::new(exe).parent() {
            if !dir.as_os_str().is_empty() && dir.is_dir() {
                let key = if cfg!(target_os = "macos") {
                    "DYLD_LIBRARY_PATH"
                } else {
                    "LD_LIBRARY_PATH"
                };
                let mut value = dir.to_string_lossy().to_string();
                if let Ok(existing) = std::env::var(key) {
                    if !existing.is_empty() {
                        value.push(':');
                        value.push_str(&existing);
                    }
                }
                cmd.env(key, value);
            }
        }
    }
    cmd
}

pub struct PipeProcess<'a> {
    exe: String,
    child: Child,
    rx: std::sync::mpsc::Receiver<Vec<u8>>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<String>>,
    db: Option<&'a Db>,
    job_id: Option<String>,
    started: Instant,
    timeout: Duration,
    stop_error: Option<String>,
    status: Option<ExitStatus>,
}

impl<'a> PipeProcess<'a> {
    pub fn spawn(
        db: Option<&'a Db>,
        exe: &str,
        args: &[String],
        job_id: Option<&str>,
        timeout: Option<Duration>,
        stdin_data: Option<&[u8]>,
    ) -> Result<Self, String> {
        let mut cmd = hidden_command(exe);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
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
            if let Some(input) = stdin_data {
                let _ = stdin.write_all(input);
            }
            drop(stdin);
        }
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(32);
        let stdout_thread = stdout.map(|mut s| {
            std::thread::spawn(move || {
                let mut buf = [0u8; 64 * 1024];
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
                            let count = text.chars().count();
                            if count > 16000 {
                                let skip = count - 16000;
                                if let Some((idx, _)) = text.char_indices().nth(skip) {
                                    text.drain(..idx);
                                }
                            }
                        }
                    }
                }
                text
            })
        });
        Ok(Self {
            exe: exe.to_string(),
            child,
            rx,
            stdout_thread,
            stderr_thread,
            db,
            job_id: job_id.map(String::from),
            started: Instant::now(),
            timeout: timeout.unwrap_or(Duration::from_secs(12 * 3600)),
            stop_error: None,
            status: None,
        })
    }

    pub fn try_receive(&mut self) -> Option<Vec<u8>> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(std::sync::mpsc::TryRecvError::Empty)
            | Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        }
    }

    pub fn receive(&mut self, wait: Duration) -> Option<Vec<u8>> {
        match self.rx.recv_timeout(wait) {
            Ok(v) => Some(v),
            Err(_) => None,
        }
    }

    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>, String> {
        if self.status.is_some() {
            return Ok(self.status);
        }
        match self.child.try_wait() {
            Ok(Some(st)) => {
                self.status = Some(st);
                Ok(Some(st))
            }
            Ok(None) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }

    /// Returns Err when cancelled or timed out (and kills the process).
    pub fn guard(&mut self) -> Result<(), String> {
        if let Some(err) = &self.stop_error {
            return Err(err.clone());
        }
        if let (Some(db), Some(id)) = (self.db, self.job_id.as_deref()) {
            if db.is_cancelled(id) {
                self.kill();
                self.stop_error = Some("Đã hủy".into());
                return Err("Đã hủy".into());
            }
        }
        if self.started.elapsed() > self.timeout {
            self.kill();
            self.stop_error = Some("Tác vụ vượt quá thời gian cho phép".into());
            return Err("Tác vụ vượt quá thời gian cho phép".into());
        }
        Ok(())
    }

    pub fn finish(&mut self, on_chunk: &mut dyn FnMut(&[u8])) -> Result<(), String> {
        loop {
            while let Some(chunk) = self.try_receive() {
                on_chunk(&chunk);
            }
            let done = self
                .stdout_thread
                .as_ref()
                .map(|t| t.is_finished())
                .unwrap_or(true);
            if done {
                break;
            }
            if let Some(chunk) = self.receive(Duration::from_millis(20)) {
                on_chunk(&chunk);
            }
        }
        if let Some(t) = self.stdout_thread.take() {
            let _ = t.join();
        }
        while let Some(chunk) = self.try_receive() {
            on_chunk(&chunk);
        }
        let stderr_text = self
            .stderr_thread
            .take()
            .and_then(|t| t.join().ok())
            .unwrap_or_default();
        let status = match self.status {
            Some(st) => st,
            None => self.child.wait().map_err(|e| e.to_string())?,
        };
        if let Some(err) = &self.stop_error {
            return Err(err.clone());
        }
        if status.success() {
            return Ok(());
        }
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
            Path::new(&self.exe)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.exe.clone()),
            code,
            tail
        ))
    }

    pub fn finish_ignoring_status(&mut self, on_chunk: &mut dyn FnMut(&[u8])) {
        let _ = self.finish(on_chunk);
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
    let mut proc = PipeProcess::spawn(
        db,
        exe,
        args,
        options.job_id,
        options.timeout,
        options.input.map(|s| s.as_bytes()),
    )?;
    let mut out = String::new();
    let mut pending = Vec::new();
    let mut stop_error: Option<String> = None;
    loop {
        while let Some(chunk) = proc.try_receive() {
            push_utf8(&mut pending, &chunk, &mut out, &mut options.on_data);
        }
        if let Err(e) = proc.guard() {
            stop_error = Some(e);
            break;
        }
        match proc.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if let Some(chunk) = proc.receive(Duration::from_millis(40)) {
                    push_utf8(&mut pending, &chunk, &mut out, &mut options.on_data);
                }
            }
            Err(e) => {
                proc.kill();
                stop_error = Some(e);
                break;
            }
        }
    }
    let result = proc.finish(&mut |chunk| {
        push_utf8(&mut pending, chunk, &mut out, &mut options.on_data);
    });
    if let Some(e) = stop_error {
        return Err(e);
    }
    result?;
    Ok(out)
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
        if !whisper_env_ready(&db.root) {
            return Err(
                "Thiếu môi trường Whisper (Python + faster-whisper trong tools/python). Vào Cài đặt → Model Whisper để cài lại hoặc cài lại ứng dụng."
                    .into(),
            );
        }
        let model_dir = Path::new(&s.whisper_model);
        if s.whisper_model.is_empty()
            || !model_dir.is_dir()
            || !model_dir.join("config.json").is_file()
            || !model_dir.join("model.bin").is_file()
        {
            return Err("Chưa tải model faster-whisper. Vào Cài đặt → Model Whisper.".into());
        }
        if !whisper_worker_script().is_file() {
            return Err(format!(
                "Thiếu script worker: {}",
                whisper_worker_script().display()
            ));
        }
        Ok(())
    });
    let rapidocr = check_result(|| {
        let models = tools_root().join("models").join("rapidocr");
        let required = [
            "ch_PP-OCRv5_mobile_det.onnx",
            "ch_PP-OCRv5_rec_mobile_infer.onnx",
            "en_PP-OCRv5_rec_mobile_infer.onnx",
            "korean_PP-OCRv5_rec_mobile_infer.onnx",
            "latin_PP-OCRv5_rec_mobile_infer.onnx",
            "ppocrv5_dict.txt",
            "ppocrv5_en_dict.txt",
            "ppocrv5_korean_dict.txt",
            "ppocrv5_latin_dict.txt",
        ];
        for name in required {
            if !models.join(name).is_file() {
                return Err(format!(
                    "Thiếu model RapidOCR: {} (trong tools/models/rapidocr).",
                    name
                ));
            }
        }
        crate::ocr::runtime_status().map_err(|e| format!("ONNX Runtime động: {}", e))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_name_is_platform_specific() {
        if cfg!(windows) {
            assert_eq!(exe_name("piper"), "piper.exe");
        } else {
            assert_eq!(exe_name("piper"), "piper");
        }
    }

    #[test]
    fn voice_labels_are_human_readable() {
        assert!(piper_voice_label("CapcutNuHoatNgon.onnx").starts_with("Nữ hoạt ngôn"));
        assert!(piper_voice_label("C:\\voices\\CapcutNamTuTin.onnx").starts_with("Nam tự tin"));
        assert_eq!(piper_voice_label("custom-voice.onnx"), "custom-voice");
        assert_eq!(piper_voice_label(""), "");
    }

    #[test]
    fn path_helpers() {
        assert!(is_path("/tmp/x"));
        assert!(is_path("C:\\tmp\\x"));
        assert!(!is_path("piper"));
        let absolute = if cfg!(windows) {
            PathBuf::from("C:\\qcut-test\\clip.mp4")
        } else {
            PathBuf::from("/tmp/qcut-test/clip.mp4")
        };
        assert_eq!(from_root(&absolute.to_string_lossy()), absolute);
        assert_eq!(basename("/tmp/clip.mp4"), "clip.mp4");
        assert_eq!(basename("clip.mp4"), "clip.mp4");
    }
}
