use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Version compiled into the current executable.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default update endpoint served by the Next.js app in `update-server/`.
pub const DEFAULT_UPDATE_URL: &str = "https://qcut-studio-update.vercel.app/api/latest";

/// Update endpoint baked at build time (optional) or the default Vercel URL.
pub fn default_update_url() -> String {
    option_env!("QCUT_UPDATE_URL")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_UPDATE_URL)
        .to_string()
}

/// One platform-specific installer entry from `GET /api/latest`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateDownload {
    pub platform: String,
    #[serde(alias = "downloadUrl", alias = "url")]
    pub download_url: String,
    #[serde(alias = "fileName", alias = "filename")]
    pub file_name: String,
    pub sha256: String,
}

/// Release metadata returned by `GET /api/latest` on the update server.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    #[serde(alias = "downloadUrl", alias = "url")]
    pub download_url: String,
    #[serde(alias = "fileName", alias = "filename")]
    pub file_name: String,
    pub sha256: String,
    pub mandatory: bool,
    pub published_at: String,
    pub downloads: Vec<UpdateDownload>,
}

/// Nhận diện bản cài Legacy GPU qua file `tools/ffmpeg/FFMPEG_EDITION.txt`
/// do bộ cài/CI tạo (Standard hoặc Legacy GPU).
fn marker_marks_legacy(text: &str) -> bool {
    text.to_ascii_lowercase().contains("legacy")
}

pub fn is_legacy_gpu_install() -> bool {
    let path = crate::process::tools_root()
        .join("ffmpeg")
        .join("FFMPEG_EDITION.txt");
    fs::read_to_string(path)
        .map(|text| marker_marks_legacy(&text))
        .unwrap_or(false)
}

/// Platform identifier used by the update server for this executable.
pub fn current_platform() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        if cfg!(target_arch = "aarch64") {
            "macos-arm64"
        } else {
            "macos-x86_64"
        }
    }
    #[cfg(target_os = "windows")]
    {
        if is_legacy_gpu_install() {
            "windows-x64-legacy"
        } else {
            "windows-x64"
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        "linux-x64"
    }
}

/// Pick the installer that matches the running OS/CPU and edition from
/// `downloads`. Older servers without `downloads` keep using top-level fields.
fn apply_platform_download_for(info: &mut UpdateInfo, target: &str) -> Result<(), String> {
    let Some(selected) = info
        .downloads
        .iter()
        .find(|item| item.platform.trim().eq_ignore_ascii_case(target))
    else {
        return Err(format!(
            "Phiên bản v{} chưa có bản cài cho nền tảng {}",
            info.version, target
        ));
    };
    if selected.download_url.trim().is_empty() {
        return Err(format!(
            "Phiên bản v{} thiếu liên kết tải cho nền tảng {}",
            info.version, target
        ));
    }
    info.download_url = selected.download_url.clone();
    if !selected.file_name.trim().is_empty() {
        info.file_name = selected.file_name.clone();
    }
    info.sha256 = selected.sha256.clone();
    Ok(())
}

fn apply_platform_download(info: &mut UpdateInfo) -> Result<(), String> {
    if info.downloads.is_empty() {
        return Ok(());
    }
    apply_platform_download_for(info, current_platform())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Error,
    Available,
    Downloading,
    Downloaded,
    DownloadError,
    Launched,
    LaunchError,
}

impl Default for UpdatePhase {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Clone, Debug, Default)]
pub struct UpdateState {
    pub phase: UpdatePhase,
    pub info: Option<UpdateInfo>,
    pub show_modal: bool,
    pub error: Option<String>,
    pub message: String,
    pub received: u64,
    pub total: Option<u64>,
    pub downloaded_path: Option<PathBuf>,
}

impl UpdateState {
    pub fn busy(&self) -> bool {
        matches!(self.phase, UpdatePhase::Checking | UpdatePhase::Downloading)
    }
    pub fn available(&self) -> Option<&UpdateInfo> {
        if self.phase == UpdatePhase::Available
            || self.phase == UpdatePhase::Downloading
            || self.phase == UpdatePhase::Downloaded
            || self.phase == UpdatePhase::DownloadError
            || self.phase == UpdatePhase::Launched
            || self.phase == UpdatePhase::LaunchError
        {
            self.info.as_ref()
        } else {
            None
        }
    }
}

fn normalize_version(v: &str) -> Vec<u64> {
    let core = v
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    core.split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

/// Returns true when `remote` is a newer semantic-ish version than `current`.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let a = normalize_version(remote);
    let b = normalize_version(current);
    if a.is_empty() {
        return false;
    }
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

fn fetch_latest(endpoint: &str) -> Result<UpdateInfo, String> {
    let url = endpoint.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL kiểm tra cập nhật không hợp lệ (cần http:// hoặc https://)".into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(12))
        .timeout_write(Duration::from_secs(8))
        .build();
    let resp = agent
        .get(url)
        .set("Accept", "application/json")
        .set("User-Agent", &format!("QCut-Studio/{}", APP_VERSION))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Máy chủ cập nhật trả về HTTP {}", code),
            ureq::Error::Transport(t) => {
                format!("Không kết nối được máy chủ cập nhật: {}", t)
            }
        })?;
    let text = resp
        .into_string()
        .map_err(|e| format!("Không đọc được phản hồi cập nhật: {}", e))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| "Phản hồi cập nhật không phải JSON hợp lệ".to_string())?;
    if let Some(err) = value.get("error").and_then(Value::as_str) {
        return Err(format!("Máy chủ cập nhật: {}", err));
    }
    let obj = value.get("release").unwrap_or(&value);
    let mut info: UpdateInfo = serde_json::from_value(obj.clone())
        .map_err(|e| format!("Dữ liệu cập nhật không hợp lệ: {}", e))?;
    if info.version.trim().is_empty() {
        return Err("Máy chủ cập nhật chưa có phiên bản nào".into());
    }
    apply_platform_download(&mut info)?;
    Ok(info)
}

/// Start a background update check. `manual` checks still use the same state;
/// failures are reported in Settings without interrupting the user.
pub fn spawn_check(
    endpoint: String,
    state: Arc<Mutex<UpdateState>>,
    ctx: Option<eframe::egui::Context>,
) {
    {
        if let Ok(mut s) = state.lock() {
            if s.phase == UpdatePhase::Checking || s.phase == UpdatePhase::Downloading {
                return;
            }
            s.phase = UpdatePhase::Checking;
            s.info = None;
            s.show_modal = false;
            s.error = None;
            s.message = "Đang kiểm tra cập nhật...".into();
            s.received = 0;
            s.total = None;
            s.downloaded_path = None;
        }
    }
    if let Some(c) = &ctx {
        c.request_repaint();
    }
    thread::spawn(move || {
        let result = fetch_latest(&endpoint);
        if let Ok(mut s) = state.lock() {
            match result {
                Ok(info) => {
                    if is_newer(&info.version, APP_VERSION) {
                        s.phase = UpdatePhase::Available;
                        s.message = format!("Có bản cập nhật mới v{}", info.version);
                        s.info = Some(info);
                        s.show_modal = true;
                        s.error = None;
                    } else {
                        s.phase = UpdatePhase::UpToDate;
                        s.message =
                            format!("Bạn đang dùng phiên bản mới nhất (v{}).", APP_VERSION);
                        s.info = None;
                        s.error = None;
                    }
                }
                Err(e) => {
                    s.phase = UpdatePhase::Error;
                    s.error = Some(e.clone());
                    s.message = e;
                    s.info = None;
                }
            }
        }
        if let Some(c) = &ctx {
            c.request_repaint();
        }
    });
}

fn sanitize_file_name(name: &str, version: &str) -> String {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    let filtered: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filtered = filtered.trim_matches('.').to_string();
    if filtered.is_empty() {
        format!("QCut-Studio-{}-win-x64.msi", version.trim_start_matches(['v', 'V']))
    } else {
        filtered
    }
}

fn download_name_from_url(url: &str) -> String {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .unwrap_or("");
    // Blob URLs can include a random suffix or path prefix; keep only the last part.
    path.to_string()
}

/// Download the installer into the temp directory in the background, verify
/// SHA-256 when the server provides one, and leave it ready to launch.
pub fn spawn_download(
    info: UpdateInfo,
    state: Arc<Mutex<UpdateState>>,
    ctx: Option<eframe::egui::Context>,
) {
    {
        if let Ok(mut s) = state.lock() {
            if s.phase == UpdatePhase::Downloading {
                return;
            }
            s.phase = UpdatePhase::Downloading;
            s.info = Some(info.clone());
            s.show_modal = true;
            s.error = None;
            s.message = "Đang tải bản cập nhật...".into();
            s.received = 0;
            s.total = None;
            s.downloaded_path = None;
        }
    }
    if let Some(c) = &ctx {
        c.request_repaint();
    }
    thread::spawn(move || {
        let result = download_to_file(&info, &state, ctx.as_ref());
        if let Ok(mut s) = state.lock() {
            match result {
                Ok(path) => {
                    s.phase = UpdatePhase::Downloaded;
                    s.downloaded_path = Some(path);
                    s.error = None;
                    s.message = "Đã tải xong bản cập nhật.".into();
                }
                Err(e) => {
                    s.phase = UpdatePhase::DownloadError;
                    s.error = Some(e.clone());
                    s.message = e;
                }
            }
        }
        if let Some(c) = &ctx {
            c.request_repaint();
        }
    });
}

fn download_to_file(
    info: &UpdateInfo,
    state: &Arc<Mutex<UpdateState>>,
    ctx: Option<&eframe::egui::Context>,
) -> Result<PathBuf, String> {
    let url = info.download_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Liên kết tải xuống không hợp lệ".into());
    }
    let raw_name = if info.file_name.trim().is_empty() {
        download_name_from_url(url)
    } else {
        info.file_name.trim().to_string()
    };
    let file_name = sanitize_file_name(&raw_name, &info.version);
    let dir = std::env::temp_dir().join("qcut-studio-updates");
    fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục tải xuống: {}", e))?;
    let final_path = dir.join(&file_name);
    let part_path = dir.join(format!("{}.part", file_name));
    let _ = fs::remove_file(&part_path);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(30))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", &format!("QCut-Studio/{}", APP_VERSION))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Máy chủ tải xuống trả về HTTP {}", code),
            ureq::Error::Transport(t) => format!("Không tải được bản cập nhật: {}", t),
        })?;
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.trim().parse::<u64>().ok());
    if let Ok(mut s) = state.lock() {
        s.total = total;
    }
    let mut reader = resp.into_reader();
    let mut file =
        File::create(&part_path).map_err(|e| format!("Không tạo được file tải xuống: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut last_report = Instant::now();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                return Err(format!("Lỗi khi tải bản cập nhật: {}", e));
            }
        };
        if let Err(e) = file.write_all(&buf[..n]) {
            let _ = fs::remove_file(&part_path);
            return Err(format!("Lỗi khi ghi file cập nhật: {}", e));
        }
        hasher.update(&buf[..n]);
        received += n as u64;
        if last_report.elapsed() >= Duration::from_millis(120) {
            last_report = Instant::now();
            if let Ok(mut s) = state.lock() {
                s.received = received;
                s.total = total;
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        }
    }
    if let Err(e) = file.flush() {
        let _ = fs::remove_file(&part_path);
        return Err(format!("Lỗi khi ghi file cập nhật: {}", e));
    }
    drop(file);

    let expected = info.sha256.trim().to_lowercase();
    if !expected.is_empty() {
        let actual = hasher.finish_hex();
        if actual != expected {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "Mã kiểm tra SHA-256 không khớp (mong đợi {}, nhận {}). Đã hủy bản tải xuống.",
                expected, actual
            ));
        }
    }
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Không hoàn tất được file cập nhật: {}", e))?;
    if let Ok(mut s) = state.lock() {
        s.received = received;
        s.total = Some(total.unwrap_or(received));
    }
    Ok(final_path)
}

/// Open an http(s) URL in the system browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Liên kết không hợp lệ".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "start", "", url]);
        // Never flash a console window next to the GUI app.
        cmd.creation_flags(0x08000000);
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt: {}", e))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt: {}", e))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt: {}", e))
    }
}

fn open_folder_for(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg("/select,")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được thư mục: {}", e))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được thư mục: {}", e))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được thư mục: {}", e))
    }
}

/// Launch a downloaded installer. Only executables/installers are run;
/// archives or unknown files reveal their folder instead.
/// Returns `Ok(true)` when a real installer/application was launched and
/// `Ok(false)` when only the containing folder was opened.
pub fn launch_update(path: &Path) -> Result<bool, String> {
    if !path.is_file() {
        return Err("Không tìm thấy file cập nhật đã tải".into());
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "msi" => {
            #[cfg(windows)]
            {
                std::process::Command::new("msiexec")
                    .arg("/i")
                    .arg(path)
                    .spawn()
                    .map(|_| true)
                    .map_err(|e| format!("Không mở được bộ cài đặt: {}", e))
            }
            #[cfg(not(windows))]
            {
                open_folder_for(path).map(|_| false)
            }
        }
        "exe" => {
            #[cfg(windows)]
            {
                std::process::Command::new(path)
                    .spawn()
                    .map(|_| true)
                    .map_err(|e| format!("Không mở được bộ cài đặt: {}", e))
            }
            #[cfg(not(windows))]
            {
                open_folder_for(path).map(|_| false)
            }
        }
        // macOS installers: Installer.app handles .pkg, DiskImageMounter opens
        // .dmg — both are launched through LaunchServices without a terminal.
        "pkg" | "dmg" => {
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("open")
                    .arg(path)
                    .spawn()
                    .map(|_| true)
                    .map_err(|e| format!("Không mở được bộ cài đặt: {}", e))
            }
            #[cfg(not(target_os = "macos"))]
            {
                open_folder_for(path).map(|_| false)
            }
        }
        _ => open_folder_for(path).map(|_| false),
    }
}

pub fn reveal_downloaded(path: &Path) -> Result<(), String> {
    open_folder_for(path)
}

// ---------- Minimal SHA-256 (dependency-free) ----------

struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    len: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buffer: [0; 64],
            buffered: 0,
            len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        if self.buffered > 0 {
            let need = 64 - self.buffered;
            let take = need.min(data.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&data[..take]);
            self.buffered += take;
            data = &data[take..];
            if self.buffered == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffered = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffered = data.len();
        }
    }

    fn finish(mut self) -> [u8; 32] {
        let bit_len = self.len.wrapping_mul(8);
        let mut pad = [0u8; 128];
        pad[0] = 0x80;
        let pad_len = if self.buffered < 56 {
            56 - self.buffered
        } else {
            120 - self.buffered
        };
        self.update(&pad[..pad_len]);
        self.update(&bit_len.to_be_bytes());
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn finish_hex(self) -> String {
        self.finish()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_prefix_and_lengths() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("v1.0.2", "1.0.0"));
        assert!(is_newer("1.0.10", "1.0.9"));
        assert!(is_newer("2.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("", "1.0.0"));
    }

    #[test]
    fn platform_download_is_selected_for_running_target() {
        let target = current_platform();
        let other = if target == "windows-x64" {
            "linux-x64"
        } else {
            "windows-x64"
        };
        let mut info = UpdateInfo {
            version: "1.0.0".into(),
            download_url: "https://example.test/legacy".into(),
            file_name: "legacy.msi".into(),
            sha256: "legacy".into(),
            downloads: vec![
                UpdateDownload {
                    platform: other.into(),
                    download_url: "https://example.test/other".into(),
                    file_name: "other.bin".into(),
                    sha256: "other".into(),
                },
                UpdateDownload {
                    platform: target.into(),
                    download_url: "https://example.test/proxy".into(),
                    file_name: "target.zip".into(),
                    sha256: "target-sha".into(),
                },
            ],
            ..Default::default()
        };
        apply_platform_download(&mut info).expect("select platform");
        assert_eq!(info.download_url, "https://example.test/proxy");
        assert_eq!(info.file_name, "target.zip");
        assert_eq!(info.sha256, "target-sha");
    }

    #[test]
    fn legacy_gpu_install_selects_only_legacy_installer() {
        let mut info = UpdateInfo {
            version: "1.1.1".into(),
            downloads: vec![
                UpdateDownload {
                    platform: "windows-x64".into(),
                    download_url: "https://example.test/standard-setup.exe".into(),
                    file_name: "QCut-Studio-1.1.1-win64-setup.exe".into(),
                    sha256: "standard-sha".into(),
                },
                UpdateDownload {
                    platform: "windows-x64-legacy".into(),
                    download_url: "https://example.test/legacy-setup.exe".into(),
                    file_name: "QCut-Studio-1.1.1-win64-legacy-gpu-setup.exe".into(),
                    sha256: "legacy-sha".into(),
                },
            ],
            ..Default::default()
        };
        apply_platform_download_for(&mut info, "windows-x64-legacy").expect("select legacy");
        assert_eq!(info.download_url, "https://example.test/legacy-setup.exe");
        assert_eq!(
            info.file_name,
            "QCut-Studio-1.1.1-win64-legacy-gpu-setup.exe"
        );
        assert_eq!(info.sha256, "legacy-sha");

        let mut standard = UpdateInfo {
            version: "1.1.1".into(),
            downloads: vec![
                UpdateDownload {
                    platform: "windows-x64".into(),
                    download_url: "https://example.test/standard-setup.exe".into(),
                    file_name: "QCut-Studio-1.1.1-win64-setup.exe".into(),
                    sha256: "standard-sha".into(),
                },
                UpdateDownload {
                    platform: "windows-x64-legacy".into(),
                    download_url: "https://example.test/legacy-setup.exe".into(),
                    file_name: "QCut-Studio-1.1.1-win64-legacy-gpu-setup.exe".into(),
                    sha256: "legacy-sha".into(),
                },
            ],
            ..Default::default()
        };
        apply_platform_download_for(&mut standard, "windows-x64").expect("select standard");
        assert_eq!(standard.download_url, "https://example.test/standard-setup.exe");
        assert_eq!(standard.file_name, "QCut-Studio-1.1.1-win64-setup.exe");
    }

    #[test]
    fn legacy_gpu_install_never_falls_back_to_standard_installer() {
        let mut info = UpdateInfo {
            version: "1.1.1".into(),
            downloads: vec![UpdateDownload {
                platform: "windows-x64".into(),
                download_url: "https://example.test/standard-setup.exe".into(),
                file_name: "QCut-Studio-1.1.1-win64-setup.exe".into(),
                sha256: "standard-sha".into(),
            }],
            ..Default::default()
        };
        let err = apply_platform_download_for(&mut info, "windows-x64-legacy").unwrap_err();
        assert!(err.contains("windows-x64-legacy"), "{err}");
        assert_eq!(info.download_url, "");
    }

    #[test]
    fn edition_marker_detects_legacy_gpu() {
        assert!(marker_marks_legacy("edition=Legacy GPU (NVENC SDK 11.1)\r\n"));
        assert!(marker_marks_legacy("edition=legacy gpu"));
        assert!(!marker_marks_legacy("edition=Standard (NVENC SDK 12.1+)\n"));
        assert!(!marker_marks_legacy(""));
    }

    #[test]
    fn legacy_payload_without_downloads_keeps_top_level_fields() {
        let mut info = UpdateInfo {
            version: "1.0.0".into(),
            download_url: "https://example.test/legacy".into(),
            file_name: "legacy.msi".into(),
            sha256: "legacy".into(),
            ..Default::default()
        };
        apply_platform_download(&mut info).expect("legacy allowed");
        assert_eq!(info.download_url, "https://example.test/legacy");
        assert_eq!(info.file_name, "legacy.msi");
    }

    #[test]
    fn sanitize_download_name_strips_paths() {
        assert_eq!(
            sanitize_file_name("..\\evil/QCut Studio 1.0.0.msi", "1.0.0"),
            "QCut_Studio_1.0.0.msi"
        );
        assert_eq!(
            sanitize_file_name("", "v1.0.0"),
            "QCut-Studio-1.0.0-win-x64.msi"
        );
    }

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            Sha256::new().finish_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(
            h.finish_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut h = Sha256::new();
        h.update(b"a");
        h.update(&vec![b'a'; 63]);
        h.update(&vec![b'a'; 1000]);
        assert_eq!(
            h.finish_hex(),
            "5f01009684242196c560c0e926c01519fc314d2b6b24c0d9d7c0a973a5c4c670"
        );
    }
}
