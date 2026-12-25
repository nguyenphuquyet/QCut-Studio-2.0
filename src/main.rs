#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod account;
mod app;
mod asr;
mod audio_play;
mod db;
mod diag;
mod export;
mod icons;
mod library;
mod model;
mod ocr;
mod ocr_filter;
mod preview;
mod process;
mod render;
mod selftest;
mod theme;
mod translation;
mod tts;
mod update;
mod video_frames;
mod whisper_download;
mod worker;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

pub(crate) const WINDOW_TITLE: &str = "QCut Studio";

fn find_font(file: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("fonts").join(file));
        // Running the exe from target/<triple>/debug: walk up to repo root.
        let mut dir = cwd;
        for _ in 0..6 {
            candidates.push(dir.join("assets").join("fonts").join(file));
            if !dir.pop() {
                break;
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("fonts").join(file));
            candidates.push(dir.join("resources").join("assets").join("fonts").join(file));
            // macOS .app bundle: Contents/MacOS -> Contents/Resources.
            candidates.push(
                dir.join("..")
                    .join("Resources")
                    .join("assets")
                    .join("fonts")
                    .join(file),
            );
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("fonts").join(file));
    candidates.into_iter().find(|p| p.is_file())
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let bundled = [
        ("BeVietnamPro-Regular.ttf", "bv-regular"),
        ("BeVietnamPro-Medium.ttf", "bv-medium"),
        ("BeVietnamPro-SemiBold.ttf", "bv-semibold"),
        ("BeVietnamPro-Bold.ttf", "bv-bold"),
    ];
    let mut loaded = Vec::new();
    let mut cjk_key: Option<String> = None;
    for (file, key) in bundled {
        if let Some(path) = find_font(file) {
            if let Ok(bytes) = std::fs::read(&path) {
                fonts
                    .font_data
                    .insert(key.to_string(), Arc::new(egui::FontData::from_owned(bytes)));
                loaded.push(key.to_string());
            }
        }
    }
    // CJK fallback for Chinese/Japanese/Korean source text.
    let sys_fonts = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msyh.ttf",
        "C:/Windows/Fonts/msyhbd.ttc",
        "C:/Windows/Fonts/simsun.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/msgothic.ttc",
        "C:/Windows/Fonts/malgun.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ];
    for (i, path) in sys_fonts.iter().enumerate() {
        let p = PathBuf::from(path);
        if p.is_file() {
            if let Ok(bytes) = std::fs::read(&p) {
                let key = format!("sys-cjk-{}", i);
                fonts
                    .font_data
                    .insert(key.clone(), Arc::new(egui::FontData::from_owned(bytes)));
                cjk_key = Some(key);
                break;
            }
        }
    }
    if !loaded.is_empty() {
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            for (i, key) in loaded.iter().enumerate() {
                list.insert(i.min(list.len()), key.clone());
            }
            if let Some(cjk) = &cjk_key {
                list.push(cjk.clone());
            }
        }
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.push(loaded[0].clone());
            if let Some(cjk) = &cjk_key {
                list.push(cjk.clone());
            }
        }
        for (file_key, family) in [
            ("bv-medium", "bv-medium"),
            ("bv-semibold", "bv-semibold"),
            ("bv-bold", "bv-bold"),
        ] {
            if loaded.iter().any(|k| k == file_key) {
                let mut list = vec![file_key.to_string()];
                if let Some(cjk) = &cjk_key {
                    list.push(cjk.clone());
                }
                list.push("bv-regular".to_string());
                fonts
                    .families
                    .insert(egui::FontFamily::Name(family.into()), list);
            }
        }
    } else if let Some(cjk) = cjk_key {
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, cjk.clone());
        }
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.push(cjk);
        }
    }
    ctx.set_fonts(fonts);
}

fn app_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(include_bytes!("../public/logo.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

/// macOS: ad-hoc signed builds carry no Developer ID, so a downloaded bundle
/// keeps the com.apple.quarantine attribute. Clear it from the whole .app in
/// the background so bundled helpers (Python, FFmpeg, Piper) can be spawned
/// without Gatekeeper blocking them.
#[cfg(target_os = "macos")]
fn clear_bundle_quarantine() {
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut cur: Option<&std::path::Path> = exe.parent();
        let mut bundle: Option<PathBuf> = None;
        while let Some(dir) = cur {
            if dir.extension().and_then(|e| e.to_str()) == Some("app") {
                bundle = Some(dir.to_path_buf());
                break;
            }
            cur = dir.parent();
        }
        let Some(app) = bundle else {
            return;
        };
        let _ = process::hidden_command("/usr/bin/xattr")
            .arg("-dr")
            .arg("com.apple.quarantine")
            .arg(&app)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

fn main() -> eframe::Result {
    // Headless self-test for CI (`qcut-studio --self-test [report.json]`).
    if let Some(pos) = std::env::args().position(|a| a == "--self-test") {
        let report = std::env::args()
            .nth(pos + 1)
            .filter(|arg| !arg.starts_with("--"));
        std::process::exit(selftest::run(report.as_deref()));
    }
    // Reproducible export benchmark (`qcut-studio --benchmark [report.json]`).
    if let Some(pos) = std::env::args().position(|a| a == "--benchmark") {
        let report = std::env::args()
            .nth(pos + 1)
            .filter(|arg| !arg.starts_with("--"));
        std::process::exit(export::benchmark::run(report.as_deref()));
    }
    #[cfg(target_os = "macos")]
    clear_bundle_quarantine();
    let root = process::data_root();
    let _ = std::fs::create_dir_all(&root);
    // Lưu vị trí/kích thước/trạng thái cửa sổ vào thư mục dữ liệu để lần mở sau khôi phục đúng như lúc đóng.
    let window_state_path = root.join("window-state.ron");
    diag::init(&root, "app");
    {
        let crash_root = root.clone();
        std::panic::set_hook(Box::new(move |info| {
            use std::io::Write;
            let bt = std::backtrace::Backtrace::force_capture();
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(crash_root.join("crash.log"))
            {
                let thread = std::thread::current();
                let _ = writeln!(
                    f,
                    "---- panic (thread {}) ----\n{}\n{}",
                    thread.name().unwrap_or("?"),
                    info,
                    bt
                );
            }
        }));
    }
    theme::init(&root);
    let db = db::Db::open(root).expect("Không thể mở dữ liệu QCut Studio");
    worker::start_worker(db.clone());

    // Default size that fits a 13" MacBook screen instead of opening larger
    // than the usable desktop area.
    let default_size = if cfg!(target_os = "macos") {
        [1280.0, 800.0]
    } else {
        [1440.0, 920.0]
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(default_size)
        .with_min_inner_size([1100.0, 680.0])
        // Windows/Linux keep the custom borderless chrome with its own caption
        // buttons. macOS uses the native title bar (rounded corners, shadow and
        // traffic lights); the titlebar is transparent with full-size content so
        // the app header merges with it instead of showing a second grey bar.
        .with_decorations(cfg!(target_os = "macos"))
        .with_fullsize_content_view(cfg!(target_os = "macos"))
        .with_titlebar_shown(!cfg!(target_os = "macos"))
        .with_title_shown(!cfg!(target_os = "macos"))
        // macOS: hide the native traffic lights and draw them ourselves so
        // they are vertically centred with the 48px app header instead of
        // sitting higher in the transparent titlebar strip.
        .with_titlebar_buttons_shown(!cfg!(target_os = "macos"))
        .with_resizable(true)
        .with_transparent(false)
        .with_title(WINDOW_TITLE);
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        persistence_path: Some(window_state_path),
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc, db)))
        }),
    )
}
