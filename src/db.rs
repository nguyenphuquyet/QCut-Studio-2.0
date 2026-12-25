use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use rand::RngCore;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::model::*;

pub struct Db {
    pub root: PathBuf,
    pub conn: Mutex<Connection>,
    key: [u8; 32],
}

const ASSET_NAME: &str = r"^[a-zA-Z0-9_-]+\.[a-zA-Z0-9]+$";
const MEDIA_EXT: [&str; 15] = [
    ".mp4", ".mov", ".mkv", ".webm", ".mp3", ".wav", ".m4a", ".aac", ".flac", ".ogg", ".avi",
    ".m4v", ".mpeg", ".mpg", ".opus",
];

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

impl Db {
    pub fn open(root: PathBuf) -> Result<Arc<Self>, String> {
        fs::create_dir_all(&root).map_err(err)?;
        fs::create_dir_all(root.join("assets")).map_err(err)?;
        fs::create_dir_all(root.join("audio-diagnostics")).ok();
        fs::create_dir_all(root.join("frames")).ok();
        let key_path = root.join(".secret-key");
        let key_vec = if key_path.exists() {
            fs::read(&key_path).map_err(err)?
        } else {
            let mut key = [0u8; 32];
            OsRng.fill_bytes(&mut key);
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&key_path)
            {
                Ok(mut f) => {
                    use std::io::Write;
                    f.write_all(&key).map_err(err)?;
                    key.to_vec()
                }
                Err(_) if key_path.exists() => fs::read(&key_path).map_err(err)?,
                Err(e) => return Err(e.to_string()),
            }
        };
        if key_vec.len() != 32 {
            return Err("File data/.secret-key không hợp lệ (cần 32 byte)".into());
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&key_vec);
        let conn = Connection::open(root.join("studio.sqlite")).map_err(err)?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.busy_timeout(std::time::Duration::from_millis(5000)).ok();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY, data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS versions(id TEXT PRIMARY KEY, projectId TEXT NOT NULL, label TEXT NOT NULL, created TEXT NOT NULL, data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, projectId TEXT NOT NULL, type TEXT NOT NULL, status TEXT NOT NULL, progress REAL DEFAULT 0, step TEXT DEFAULT '', error TEXT DEFAULT '', created TEXT, updated TEXT, result TEXT DEFAULT '', payload TEXT);
             CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY, data TEXT);
             CREATE TABLE IF NOT EXISTS presets(id TEXT PRIMARY KEY,name TEXT,data TEXT);
             CREATE TABLE IF NOT EXISTS links(file TEXT PRIMARY KEY, path TEXT NOT NULL);",
        )
        .map_err(err)?;
        Ok(Arc::new(Self {
            root,
            conn: Mutex::new(conn),
            key,
        }))
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn asset(&self, file: &str) -> Result<PathBuf, String> {
        let re = Regex::new(ASSET_NAME).map_err(err)?;
        if !re.is_match(file) {
            return Err("Tên tài nguyên không hợp lệ".into());
        }
        if file.starts_with("ref-") {
            let conn = self.conn.lock().map_err(err)?;
            let row: Option<String> = conn
                .query_row("SELECT path FROM links WHERE file=?", [file], |r| r.get(0))
                .optional()
                .map_err(err)?;
            return match row {
                Some(path) => Ok(PathBuf::from(path)),
                None => Err("Không tìm thấy liên kết tới file nguồn".into()),
            };
        }
        Ok(self.root.join("assets").join(file))
    }

    pub fn link_asset(&self, input: &str) -> Result<(String, String), String> {
        let mut p = input.trim().to_string();
        if p.len() >= 2 && p.starts_with('"') && p.ends_with('"') {
            p = p[1..p.len() - 1].to_string();
        }
        let path = PathBuf::from(&p);
        if !path.is_absolute() {
            return Err("Cần đường dẫn đầy đủ tới file".into());
        }
        let real = fs::canonicalize(&path).map_err(|_| format!("Không tìm thấy file: {}", p))?;
        let meta = fs::metadata(&real).map_err(err)?;
        if !meta.is_file() {
            return Err("Đường dẫn không phải file".into());
        }
        let ext = real
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if !MEDIA_EXT.contains(&ext.as_str()) {
            return Err("Định dạng không được hỗ trợ".into());
        }
        let file = format!("ref-{}{}", new_id(), ext);
        let name = real
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "media".into());
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT INTO links VALUES(?,?)",
            params![file, real.to_string_lossy().to_string()],
        )
        .map_err(err)?;
        Ok((file, name))
    }

    pub fn copy_media_file(&self, source: &Path, original_name: &str) -> Result<(String, String), String> {
        let ext = source
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if !MEDIA_EXT.contains(&ext.as_str()) {
            return Err("Định dạng không được hỗ trợ".into());
        }
        let file = format!("{}{}", new_id(), ext);
        let dest = self.root.join("assets").join(&file);
        fs::copy(source, &dest).map_err(err)?;
        Ok((file, original_name.to_string()))
    }

    pub fn image_asset(&self, source: &Path) -> Result<String, String> {
        let ext = source
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        if ![".png", ".jpg", ".jpeg", ".webp"].contains(&ext.as_str()) {
            return Err("Định dạng ảnh không được hỗ trợ".into());
        }
        let img = image::open(source).map_err(|e| format!("Không đọc được ảnh: {e}"))?;
        let file = format!("{}.png", new_id());
        let dest = self.root.join("assets").join(&file);
        img.save_with_format(&dest, image::ImageFormat::Png)
            .map_err(|e| format!("Không lưu được ảnh: {e}"))?;
        Ok(file)
    }

    fn project_from_row(data: &str) -> Result<Project, String> {
        // Project cũ chưa có trường timingV2 (serde sẽ điền mặc định true), nên
        // phải kiểm tra JSON gốc để biết có cần nâng sampleFps cũ 4 -> 6 hay không.
        let had_timing_v2 = data.contains("\"timingV2\"");
        let mut p: Project = serde_json::from_str(data).map_err(err)?;
        if p.layers.is_empty() {
            p.layers = create_project(&p.name).layers;
        }
        p.migrate_subtitle_backgrounds();
        if !had_timing_v2 || !p.ocr.timing_v2 {
            p.ocr.timing_v2 = true;
            if (p.ocr.sample_fps - 4.0).abs() < 1e-6 {
                p.ocr.sample_fps = OcrSettings::default().sample_fps;
            }
        }
        if p.translation_reasoning_level.trim().is_empty() {
            p.translation_reasoning_level = "medium".into();
        }
        Ok(p)
    }

    fn get_project_conn(conn: &Connection, id: &str) -> Result<Project, String> {
        let data: Option<String> = conn
            .query_row("SELECT data FROM projects WHERE id=?", [id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        let data = data.ok_or_else(|| "Không tìm thấy project".to_string())?;
        Self::project_from_row(&data)
    }

    pub fn get_project(&self, id: &str) -> Result<Project, String> {
        let conn = self.conn.lock().map_err(err)?;
        Self::get_project_conn(&conn, id)
    }

    pub fn list_projects(&self) -> Result<Vec<Project>, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut stmt = conn.prepare("SELECT data FROM projects").map_err(err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(err)?
            .filter_map(Result::ok)
            .filter_map(|s| Self::project_from_row(&s).ok())
            .collect::<Vec<_>>();
        let mut list = rows;
        list.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(list)
    }

    pub fn project_summaries(&self) -> Result<Vec<ProjectSummary>, String> {
        let projects = self.list_projects()?;
        let conn = self.conn.lock().map_err(err)?;
        let mut out = Vec::new();
        for p in projects {
            let status: Option<String> = conn
                .query_row(
                    "SELECT status FROM jobs WHERE projectId=? ORDER BY CASE WHEN status IN ('processing','queued') THEN 0 ELSE 1 END, created DESC LIMIT 1",
                    [&p.id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?;
            let mut media = p.media.clone();
            if let Some(m) = media.as_mut() {
                m.waveform.clear();
            }
            out.push(ProjectSummary {
                id: p.id,
                name: p.name,
                updated: p.updated,
                created: p.created,
                media,
                segments: p.segments.len(),
                status: status.unwrap_or_else(|| "ready".into()),
            });
        }
        Ok(out)
    }

    pub fn insert_project(&self, name: &str) -> Result<Project, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err("Tên project phải từ 1 đến 200 ký tự".into());
        }
        let p = create_project(name);
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT INTO projects VALUES(?,?)",
            params![p.id, serde_json::to_string(&p).map_err(err)?],
        )
        .map_err(err)?;
        Ok(p)
    }

    pub fn save_project(&self, p: Project, expected: Option<i64>) -> Result<Project, String> {
        let conn = self.conn.lock().map_err(err)?;
        let old = Self::get_project_conn(&conn, &p.id)?;
        if let Some(exp) = expected {
            if old.revision != exp {
                return Err("CONFLICT: Project đã thay đổi. Tải lại trước khi lưu.".into());
            }
        }
        let mut next = p;
        next.revision = old.revision + 1;
        next.updated = now_iso();
        conn.execute(
            "UPDATE projects SET data=? WHERE id=?",
            params![serde_json::to_string(&next).map_err(err)?, next.id],
        )
        .map_err(err)?;
        Ok(next)
    }

    pub fn mutate_project<F>(&self, id: &str, f: F) -> Result<Project, String>
    where
        F: FnOnce(&mut Project) -> Result<(), String>,
    {
        let conn = self.conn.lock().map_err(err)?;
        let mut p = Self::get_project_conn(&conn, id)?;
        f(&mut p)?;
        p.revision += 1;
        p.updated = now_iso();
        conn.execute(
            "UPDATE projects SET data=? WHERE id=?",
            params![serde_json::to_string(&p).map_err(err)?, p.id],
        )
        .map_err(err)?;
        Ok(p)
    }

    pub fn snapshot(&self, p: &Project, label: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT INTO versions VALUES(?,?,?,?,?)",
            params![
                new_id(),
                p.id,
                label,
                now_iso(),
                serde_json::to_string(p).map_err(err)?
            ],
        )
        .map_err(err)?;
        Ok(())
    }

    pub fn list_versions(&self, project_id: &str) -> Result<Vec<VersionInfo>, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut stmt = conn
            .prepare("SELECT id,label,created FROM versions WHERE projectId=? ORDER BY created DESC LIMIT 100")
            .map_err(err)?;
        let rows = stmt
            .query_map([project_id], |r| {
                Ok(VersionInfo {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    created: r.get(2)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }

    pub fn restore_version(&self, project_id: &str, version_id: &str) -> Result<Project, String> {
        let current = self.get_project(project_id)?;
        let data: Option<String> = {
            let conn = self.conn.lock().map_err(err)?;
            conn.query_row(
                "SELECT data FROM versions WHERE id=? AND projectId=?",
                params![version_id, project_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?
        };
        let data = data.ok_or_else(|| "Không tìm thấy phiên bản".to_string())?;
        let mut restored: Project = serde_json::from_str(&data).map_err(err)?;
        restored.id = project_id.to_string();
        self.snapshot(&current, "Trước khôi phục")?;
        self.save_project(restored, None)
    }

    pub fn list_presets(&self) -> Result<Vec<PresetRecord>, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut stmt = conn.prepare("SELECT id,name,data FROM presets").map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let name: String = r.get(1)?;
                let data: String = r.get(2)?;
                Ok((id, name, data))
            })
            .map_err(err)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, data) = row.map_err(err)?;
            if let Ok(data) = serde_json::from_str::<PresetData>(&data) {
                out.push(PresetRecord { id, name, data });
            }
        }
        Ok(out)
    }

    pub fn add_preset(&self, project_id: &str, name: &str) -> Result<String, String> {
        let p = self.get_project(project_id)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err("Tên preset phải từ 1 đến 200 ký tự".into());
        }
        let id = new_id();
        let data = PresetData {
            layers: p.layers,
            canvas: p.canvas,
        };
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT INTO presets VALUES(?,?,?)",
            params![id, name, serde_json::to_string(&data).map_err(err)?],
        )
        .map_err(err)?;
        Ok(id)
    }

    pub fn delete_preset(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.execute("DELETE FROM presets WHERE id=?", [id]).map_err(err)?;
        Ok(())
    }

    pub fn duplicate_project(&self, project_id: &str) -> Result<Project, String> {
        let p = self.get_project(project_id)?;
        let now = now_iso();
        let copy = Project {
            id: new_id(),
            name: format!("{} — bản sao", p.name),
            revision: 0,
            created: now.clone(),
            updated: now,
            ..p
        };
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT INTO projects VALUES(?,?)",
            params![copy.id, serde_json::to_string(&copy).map_err(err)?],
        )
        .map_err(err)?;
        Ok(copy)
    }

    pub fn delete_project(&self, project_id: &str) -> Result<i64, String> {
        let p = self.get_project(project_id)?;
        let jobs = self.get_jobs(Some(project_id))?;
        if jobs.iter().any(|j| j.status == "queued" || j.status == "processing") {
            return Err("Hủy tác vụ đang chạy trước khi xóa project".into());
        }
        let mut owned = vec![serde_json::to_string(&p).map_err(err)?];
        {
            let conn = self.conn.lock().map_err(err)?;
            let mut stmt = conn
                .prepare("SELECT data FROM versions WHERE projectId=?")
                .map_err(err)?;
            let versions = stmt
                .query_map([project_id], |r| r.get::<_, String>(0))
                .map_err(err)?
                .filter_map(Result::ok)
                .collect::<Vec<_>>();
            owned.extend(versions);
            for j in &jobs {
                owned.push(j.result.clone());
                owned.push(serde_json::to_string(&j.payload).unwrap_or_default());
            }
            conn.execute("DELETE FROM projects WHERE id=?", [project_id])
                .map_err(err)?;
            conn.execute("DELETE FROM versions WHERE projectId=?", [project_id])
                .map_err(err)?;
            conn.execute("DELETE FROM jobs WHERE projectId=?", [project_id])
                .map_err(err)?;
        }
        let job_ids: Vec<String> = jobs.iter().map(|j| j.id.clone()).collect();
        self.remove_orphaned_assets(&owned.join("\n"), &job_ids)
    }

    fn referenced_text(&self) -> Result<String, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut out = String::new();
        {
            let mut stmt = conn.prepare("SELECT data FROM projects").map_err(err)?;
            for row in stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(err)?
                .filter_map(Result::ok)
            {
                out.push_str(&row);
                out.push('\n');
            }
        }
        {
            let mut stmt = conn.prepare("SELECT data FROM versions").map_err(err)?;
            for row in stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(err)?
                .filter_map(Result::ok)
            {
                out.push_str(&row);
                out.push('\n');
            }
        }
        {
            let mut stmt = conn.prepare("SELECT data FROM presets").map_err(err)?;
            for row in stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(err)?
                .filter_map(Result::ok)
            {
                out.push_str(&row);
                out.push('\n');
            }
        }
        {
            let mut stmt = conn.prepare("SELECT result,payload FROM jobs").map_err(err)?;
            for row in stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(err)?
                .filter_map(Result::ok)
            {
                out.push_str(&row.0);
                out.push('\n');
                out.push_str(&row.1);
                out.push('\n');
            }
        }
        Ok(out)
    }

    fn remove_orphaned_assets(&self, owned_text: &str, job_ids: &[String]) -> Result<i64, String> {
        let still_used = self.referenced_text()?;
        let re = Regex::new(r"[a-zA-Z0-9_-]+\.[a-zA-Z0-9]+").map_err(err)?;
        let existing = fs::read_dir(self.assets_dir())
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect::<std::collections::HashSet<_>>()
            })
            .unwrap_or_default();
        let mut files = std::collections::HashSet::new();
        for m in re.find_iter(owned_text) {
            files.insert(m.as_str().to_string());
        }
        let mut deleted = 0;
        let conn = self.conn.lock().map_err(err)?;
        for file in files {
            if still_used.contains(&file) {
                continue;
            }
            if file.starts_with("ref-") {
                conn.execute("DELETE FROM links WHERE file=?", [&file]).ok();
                continue;
            }
            if !existing.contains(&file) {
                continue;
            }
            let path = self.root.join("assets").join(&file);
            if fs::remove_file(path).is_ok() {
                deleted += 1;
            }
        }
        drop(conn);
        let diag = self.root.join("audio-diagnostics");
        if let Ok(rd) = fs::read_dir(diag) {
            for entry in rd.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().to_string();
                if job_ids
                    .iter()
                    .any(|id| name.starts_with(&format!("{}-", id)) || name.starts_with(&format!("render-{}-", id)))
                {
                    let _ = if entry.path().is_dir() {
                        fs::remove_dir_all(entry.path())
                    } else {
                        fs::remove_file(entry.path())
                    };
                }
            }
        }
        Ok(deleted)
    }

    fn encrypt(&self, value: &str) -> Result<String, String> {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let mut iv = [0u8; 12];
        OsRng.fill_bytes(&mut iv);
        let mut sealed = cipher
            .encrypt(Nonce::from_slice(&iv), value.as_bytes())
            .map_err(|e| e.to_string())?;
        let tag = sealed.split_off(sealed.len() - 16);
        let mut out = Vec::with_capacity(12 + 16 + sealed.len());
        out.extend_from_slice(&iv);
        out.extend_from_slice(&tag);
        out.extend_from_slice(&sealed);
        Ok(base64::engine::general_purpose::STANDARD.encode(out))
    }

    fn decrypt(&self, value: &str) -> Result<String, String> {
        let b = base64::engine::general_purpose::STANDARD
            .decode(value)
            .map_err(err)?;
        if b.len() < 28 {
            return Err("Dữ liệu mã hóa không hợp lệ".into());
        }
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let mut ct = b[28..].to_vec();
        ct.extend_from_slice(&b[12..28]);
        let plain = cipher
            .decrypt(Nonce::from_slice(&b[..12]), ct.as_ref())
            .map_err(|e| e.to_string())?;
        String::from_utf8(plain).map_err(err)
    }

    pub fn get_settings(&self, secret: bool) -> Result<Settings, String> {
        let data: Option<String> = {
            let conn = self.conn.lock().map_err(err)?;
            conn.query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get(0))
                .optional()
                .map_err(err)?
        };
        let mut value: Value = data
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({}));
        if !value.is_object() {
            value = json!({});
        }
        let encrypted = value
            .get("apiKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let export_dir = match value.get("exportDir") {
            Some(Value::String(s)) => s.clone(),
            _ => export_dir_default(),
        };
        if let Some(obj) = value.as_object_mut() {
            obj.remove("apiKey");
            obj.remove("exportDir");
            obj.remove("hasApiKey");
        }
        let mut settings: Settings = serde_json::from_value(value).unwrap_or_default();
        // One-time migration: enable reasoning levels so new default "medium"
        // applies to existing installs; afterwards the user can turn it off.
        if !settings.reasoning_medium_default_migrated {
            settings.reasoning_medium_default_migrated = true;
            settings.reasoning_levels_enabled = true;
        }
        // One-time migration: before automatic GPU selection existed, new
        // installs stored "cpu" for Whisper/OCR. Move that legacy default to
        // "auto"; explicit values chosen after this migration are preserved.
        if !settings.gpu_auto_default_migrated {
            if settings.whisper_device.trim().is_empty()
                || settings.whisper_device.trim().eq_ignore_ascii_case("cpu")
            {
                settings.whisper_device = "auto".into();
            }
            if settings.rapid_ocr_device.trim().is_empty()
                || settings.rapid_ocr_device.trim().eq_ignore_ascii_case("cpu")
            {
                settings.rapid_ocr_device = "auto".into();
            }
            settings.gpu_auto_default_migrated = true;
        }
        // Migrate old/probed context defaults to the canonical defaults
        // (500k input / 128k output).
        if (settings.translation_input_tokens - 8192.0).abs() < 0.5
            || (settings.translation_input_tokens - 131_072.0).abs() < 0.5
        {
            settings.translation_input_tokens = 500_000.0;
        }
        if (settings.translation_output_tokens - 4096.0).abs() < 0.5
            || (settings.translation_output_tokens - 8192.0).abs() < 0.5
        {
            settings.translation_output_tokens = 128_000.0;
        }
        settings.export_dir = export_dir;
        settings.has_api_key = encrypted.is_some();
        if secret {
            if let Some(enc) = encrypted {
                settings.api_key = Some(self.decrypt(&enc)?);
            }
        }
        Ok(settings)
    }

    pub fn save_settings(&self, input: Settings) -> Result<Settings, String> {
        let export_dir = input.export_dir.trim().to_string();
        if !export_dir.is_empty() && !Path::new(&export_dir).is_absolute() {
            return Err("Thư mục lưu video phải là đường dẫn đầy đủ, ví dụ C:\\Users\\Ten\\Videos".into());
        }
        let old: Value = {
            let conn = self.conn.lock().map_err(err)?;
            conn.query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get::<_, String>(0))
                .optional()
                .map_err(err)?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}))
        };
        let old_key = old
            .get("apiKey")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut value = serde_json::to_value(&input).map_err(err)?;
        if let Some(obj) = value.as_object_mut() {
            obj.remove("apiKey");
            obj.remove("exportDir");
            obj.remove("hasApiKey");
        }
        let encrypted = match input.api_key.as_deref() {
            Some("") => String::new(),
            Some(key) => self.encrypt(key)?,
            None => old_key,
        };
        value["apiKey"] = Value::String(encrypted);
        value["exportDir"] = Value::String(export_dir);
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "INSERT OR REPLACE INTO settings VALUES(1,?)",
            [serde_json::to_string(&value).map_err(err)?],
        )
        .map_err(err)?;
        drop(conn);
        self.get_settings(false)
    }

    pub fn get_jobs(&self, project_id: Option<&str>) -> Result<Vec<Job>, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut out = Vec::new();
        if let Some(pid) = project_id {
            let mut stmt = conn
                .prepare("SELECT * FROM jobs WHERE projectId=? ORDER BY created DESC LIMIT 100")
                .map_err(err)?;
            let rows = stmt.query_map([pid], Self::row_to_job).map_err(err)?;
            for row in rows {
                out.push(row.map_err(err)?);
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT * FROM jobs ORDER BY created DESC LIMIT 100")
                .map_err(err)?;
            let rows = stmt.query_map([], Self::row_to_job).map_err(err)?;
            for row in rows {
                out.push(row.map_err(err)?);
            }
        }
        Ok(out)
    }

    fn row_to_job(row: &rusqlite::Row) -> rusqlite::Result<Job> {
        let payload: String = row.get("payload").unwrap_or_default();
        Ok(Job {
            id: row.get("id")?,
            project_id: row.get("projectId")?,
            kind: row.get("type")?,
            status: row.get("status")?,
            progress: row.get("progress").unwrap_or(0.0),
            step: row.get("step").unwrap_or_default(),
            error: row.get("error").unwrap_or_default(),
            created: row.get("created").unwrap_or_default(),
            updated: row.get("updated").unwrap_or_default(),
            result: row.get("result").unwrap_or_default(),
            payload: serde_json::from_str(&payload).unwrap_or_else(|_| json!({})),
        })
    }

    pub fn get_job(&self, id: &str) -> Result<Option<Job>, String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.query_row("SELECT * FROM jobs WHERE id=?", [id], Self::row_to_job)
            .optional()
            .map_err(err)
    }

    pub fn enqueue(&self, project_id: &str, kind: &str, mut payload: Value) -> Result<String, String> {
        let conn = self.conn.lock().map_err(err)?;
        let mut p = Self::get_project_conn(&conn, project_id)?;
        if kind == "recognition" {
            if p.recognition_engine == "rapidocr"
                && p.media.as_ref().map(|m| m.width <= 0.0).unwrap_or(true)
            {
                return Err("RapidOCR cần video có hình, không hỗ trợ file chỉ có âm thanh.".into());
            }
            payload["recognition"] = json!({
                "engine": p.recognition_engine,
                "source": p.source,
                "ocr": p.ocr,
            });
        }
        let busy: Option<String> = conn
            .query_row(
                "SELECT id FROM jobs WHERE projectId=? AND status IN ('queued','processing') AND type=?",
                params![project_id, kind],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        if busy.is_some() {
            return Err("Tác vụ này đang chạy".into());
        }
        if kind == "export" {
            let pending: Option<String> = conn
                .query_row(
                    "SELECT id FROM jobs WHERE projectId=? AND status IN ('queued','processing') AND type='import' LIMIT 1",
                    [project_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?;
            if pending.is_some() {
                return Err("Chờ nhập media hoàn tất trước khi xuất video.".into());
            }
            let dubbing = payload
                .get("options")
                .and_then(|o| o.get("components"))
                .and_then(|c| c.get("dubbing"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if dubbing && p.features.dubbing && p.mix.mode != "original" {
                audio_timeline(&p, false)?;
            }
            payload["project"] = serde_json::to_value(&p).map_err(err)?;
        }
        conn.execute(
            "INSERT INTO versions VALUES(?,?,?,?,?)",
            params![
                new_id(),
                p.id,
                format!("Trước Auto {}", kind),
                now_iso(),
                serde_json::to_string(&p).map_err(err)?
            ],
        )
        .map_err(err)?;
        let id = new_id();
        let now = now_iso();
        conn.execute(
            "INSERT INTO jobs(id,projectId,type,status,created,updated,payload) VALUES(?,?,?,?,?,?,?)",
            params![id, project_id, kind, "queued", now, now, serde_json::to_string(&payload).map_err(err)?],
        )
        .map_err(err)?;
        Ok(id)
    }

    pub fn job_update(&self, id: &str, patch: JobPatch) -> Result<(), String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "UPDATE jobs SET status=COALESCE(?1,status), progress=COALESCE(?2,progress), step=COALESCE(?3,step), error=COALESCE(?4,error), result=COALESCE(?5,result), updated=?6 WHERE id=?7",
            params![
                patch.status,
                patch.progress,
                patch.step,
                patch.error,
                patch.result,
                now_iso(),
                id
            ],
        )
        .map_err(err)?;
        Ok(())
    }

    pub fn set_job_payload(&self, id: &str, payload: &Value) -> Result<(), String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "UPDATE jobs SET payload=?, updated=? WHERE id=?",
            params![serde_json::to_string(payload).map_err(err)?, now_iso(), id],
        )
        .map_err(err)?;
        Ok(())
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => return false,
        };
        conn.query_row("SELECT status FROM jobs WHERE id=?", [id], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .map(|s| s == "cancelled")
            .unwrap_or(false)
    }

    pub fn cancel_job(&self, id: &str) -> Result<(), String> {
        let job = self.get_job(id)?.ok_or_else(|| "Không tìm thấy job".to_string())?;
        if job.status == "queued" || job.status == "processing" {
            self.job_update(
                id,
                JobPatch {
                    status: Some("cancelled".into()),
                    step: Some("Đã hủy".into()),
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }

    pub fn retry_job(&self, id: &str) -> Result<String, String> {
        let job = self.get_job(id)?.ok_or_else(|| "Không tìm thấy job".to_string())?;
        if job.status != "failed" && job.status != "cancelled" {
            return Err("Hành động không hợp lệ".into());
        }
        self.enqueue(&job.project_id, &job.kind, job.payload)
    }

    pub fn claim_next_job(&self) -> Result<Option<Job>, String> {
        let conn = self.conn.lock().map_err(err)?;
        let row: Option<Job> = conn
            .query_row(
                "SELECT * FROM jobs WHERE status='queued' ORDER BY CASE WHEN type='import' THEN 0 ELSE 1 END, created LIMIT 1",
                [],
                Self::row_to_job,
            )
            .optional()
            .map_err(err)?;
        if let Some(job) = &row {
            conn.execute(
                "UPDATE jobs SET status='processing', step='Khởi động', updated=? WHERE id=?",
                params![now_iso(), job.id],
            )
            .map_err(err)?;
        }
        Ok(row)
    }

    pub fn fail_interrupted_jobs(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(err)?;
        conn.execute(
            "UPDATE jobs SET status='failed', error='Worker bị gián đoạn; bấm Thử lại để chạy tiếp từ phần đã xong.', updated=? WHERE status='processing'",
            [now_iso()],
        )
        .map_err(err)
    }

    pub fn storage_stats(&self) -> Result<(usize, u64, String), String> {
        let mut count = 0usize;
        let mut bytes = 0u64;
        if let Ok(rd) = fs::read_dir(self.assets_dir()) {
            for entry in rd.filter_map(Result::ok) {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        count += 1;
                        bytes += meta.len();
                    }
                }
            }
        }
        Ok((count, bytes, self.root.to_string_lossy().to_string()))
    }

    pub fn cleanup_storage(&self) -> Result<usize, String> {
        let busy = {
            let conn = self.conn.lock().map_err(err)?;
            conn.query_row(
                "SELECT id FROM jobs WHERE status IN ('processing','queued') LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(err)?
        };
        if busy.is_some() {
            return Err("Chờ các job hoàn tất trước khi dọn file".into());
        }
        let strings = self.referenced_text()?;
        let mut count = 0usize;
        if let Ok(rd) = fs::read_dir(self.assets_dir()) {
            for entry in rd.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().to_string();
                if !strings.contains(&name) {
                    if fs::remove_file(entry.path()).is_ok() {
                        count += 1;
                    }
                }
            }
        }
        let conn = self.conn.lock().map_err(err)?;
        let mut stmt = conn.prepare("SELECT file FROM links").map_err(err)?;
        let links = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(err)?
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        drop(stmt);
        for link in links {
            if !strings.contains(&link) {
                conn.execute("DELETE FROM links WHERE file=?", [link]).ok();
            }
        }
        Ok(count)
    }

    pub fn all_jobs(&self) -> Result<Vec<Job>, String> {
        self.get_jobs(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("qcut-db-{}-{}", tag, new_id()));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.clone()
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open(tag: &str) -> (TempRoot, Arc<Db>) {
        let root = TempRoot::new(tag);
        let db = Db::open(root.path()).expect("open db");
        (root, db)
    }

    #[test]
    fn project_lifecycle_and_conflicts() {
        let (_root, db) = open("lifecycle");
        let p = db.insert_project("Demo").unwrap();
        assert_eq!(p.revision, 0);

        let mut next = p.clone();
        next.segments.push(Segment::new(
            0.0,
            2.0,
            "你好".into(),
            "zh".into(),
        ));
        let saved = db.save_project(next, Some(p.revision)).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(db.get_project(&p.id).unwrap().segments.len(), 1);

        let stale = db.save_project(saved.clone(), Some(0)).unwrap_err();
        assert!(stale.contains("CONFLICT"), "{stale}");

        let dup = db.duplicate_project(&p.id).unwrap();
        assert!(dup.name.contains("bản sao"));
        assert_eq!(db.list_projects().unwrap().len(), 2);
        assert_eq!(db.project_summaries().unwrap().len(), 2);
        db.delete_project(&dup.id).unwrap();
        assert_eq!(db.list_projects().unwrap().len(), 1);
        assert!(db.insert_project("   ").is_err());
    }

    #[test]
    fn settings_encrypt_key_and_validate_export_dir() {
        let (root, db) = open("settings");
        let mut s = db.get_settings(false).unwrap();
        s.export_dir = root.path().join("exports").to_string_lossy().to_string();
        s.api_key = Some("selftest-secret".into());
        s.provider = "openai".into();
        db.save_settings(s).unwrap();

        let public = db.get_settings(false).unwrap();
        assert!(public.has_api_key);
        assert!(public.api_key.is_none());
        let secret = db.get_settings(true).unwrap();
        assert_eq!(secret.api_key.as_deref(), Some("selftest-secret"));
        assert_eq!(secret.provider, "openai");

        let mut bad = secret;
        bad.export_dir = "relative/path".into();
        assert!(db.save_settings(bad).is_err());
    }

    #[test]
    fn settings_migrate_legacy_cpu_devices_to_auto() {
        let (_root, db) = open("settings-gpu-auto");
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO settings VALUES(1,?)",
                [json!({
                    "whisperDevice": "cpu",
                    "rapidOcrDevice": "cpu"
                })
                .to_string()],
            )
            .unwrap();
        }
        let migrated = db.get_settings(false).unwrap();
        assert_eq!(migrated.whisper_device, "auto");
        assert_eq!(migrated.rapid_ocr_device, "auto");
        assert!(migrated.gpu_auto_default_migrated);

        let mut explicit = migrated;
        explicit.whisper_device = "cpu".into();
        explicit.rapid_ocr_device = "cpu".into();
        db.save_settings(explicit).unwrap();
        let saved = db.get_settings(false).unwrap();
        assert_eq!(saved.whisper_device, "cpu");
        assert_eq!(saved.rapid_ocr_device, "cpu");
        assert!(saved.gpu_auto_default_migrated);
    }

    #[test]
    fn assets_link_copy_and_validation() {
        let (_root, db) = open("assets");
        let source = db.root.join("source.mp4");
        fs::write(&source, b"fake-media").unwrap();

        let (ref_file, name) = db
            .link_asset(&source.to_string_lossy())
            .expect("link asset");
        assert!(ref_file.starts_with("ref-"));
        assert_eq!(name, "source.mp4");
        assert_eq!(db.asset(&ref_file).unwrap(), fs::canonicalize(&source).unwrap());

        let (copy_file, original) = db.copy_media_file(&source, "clip.mp4").unwrap();
        assert_eq!(original, "clip.mp4");
        assert!(db.asset(&copy_file).unwrap().is_file());

        assert!(db.asset("../evil.mp4").is_err());
        assert!(db.link_asset("relative.mp4").is_err());
        assert!(db.copy_media_file(&source.with_extension("txt"), "x.txt").is_err());
    }

    #[test]
    fn versions_presets_and_restore() {
        let (_root, db) = open("versions");
        let p = db.insert_project("Versions").unwrap();
        db.snapshot(&p, "Trước thử nghiệm").unwrap();
        let versions = db.list_versions(&p.id).unwrap();
        assert_eq!(versions.len(), 1);
        let mut changed = p.clone();
        changed.name = "Đã đổi".into();
        db.save_project(changed, None).unwrap();
        let restored = db.restore_version(&p.id, &versions[0].id).unwrap();
        assert_eq!(restored.name, "Versions");

        let preset = db.add_preset(&p.id, "Preset 1").unwrap();
        assert_eq!(db.list_presets().unwrap().len(), 1);
        db.delete_preset(&preset).unwrap();
        assert!(db.list_presets().unwrap().is_empty());
        assert!(db.add_preset(&p.id, "  ").is_err());
    }

    #[test]
    fn jobs_enqueue_claim_cancel_and_retry_rules() {
        let (_root, db) = open("jobs");
        let p = db.insert_project("Jobs").unwrap();
        let job_id = db.enqueue(&p.id, "recognition", json!({})).unwrap();
        assert!(db.enqueue(&p.id, "recognition", json!({})).is_err());

        let jobs = db.get_jobs(Some(&p.id)).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].status, "queued");

        let claimed = db.claim_next_job().unwrap().expect("claim job");
        assert_eq!(claimed.id, job_id);
        assert!(db.is_cancelled(&job_id) == false);
        db.cancel_job(&job_id).unwrap();
        assert!(db.is_cancelled(&job_id));

        let retried = db.retry_job(&job_id).unwrap();
        assert_ne!(retried, job_id);
        db.cancel_job(&retried).unwrap();
        assert_eq!(db.fail_interrupted_jobs().unwrap(), 0);
    }
}

#[derive(Default, Clone)]
pub struct JobPatch {
    pub status: Option<String>,
    pub progress: Option<f64>,
    pub step: Option<String>,
    pub error: Option<String>,
    pub result: Option<String>,
}
