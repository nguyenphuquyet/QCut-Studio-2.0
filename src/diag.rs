//! Chẩn đoán crash native / lỗi tiến trình con (access violation, abort, illegal instruction...).
//!
//! App chạy `windows_subsystem = "windows"` nên stderr bị mất. Module này:
//!   - chuyển stderr (CRT) sang `<data>/stderr.log` khi không có console,
//!   - bắt SIGABRT / exception nghiêm trọng và ghi vào `<data>/crash.log` kèm các dòng cuối của asr-trace.log,
//!   - nếu lần chạy trước chết giữa chừng khi nhận dạng, ghi chú vào crash.log lúc khởi động.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static TAG: OnceLock<&'static str> = OnceLock::new();

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn tail_lines(path: &Path, n: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(n);
    lines[from..].iter().map(|s| s.to_string()).collect()
}

pub fn crash_log(root: &Path, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("crash.log"))
    {
        let _ = writeln!(f, "{}", text);
    }
}

fn report(kind: &str) {
    let Some(root) = ROOT.get() else { return };
    let tag = TAG.get().copied().unwrap_or("app");
    let mut msg = format!("---- native crash [{}] t={} ----\n{}\n", tag, now_secs(), kind);
    let trace = tail_lines(&root.join("asr-trace.log"), 8);
    if !trace.is_empty() {
        msg.push_str("asr-trace.log (dòng cuối):\n");
        for l in trace {
            msg.push_str("  ");
            msg.push_str(&l);
            msg.push('\n');
        }
    }
    for log_name in [
        "whisper-worker-stderr.log",
        "whisper-env-install.log",
        "stderr.log",
    ] {
        let lines = tail_lines(&root.join(log_name), 12);
        if !lines.is_empty() {
            msg.push_str(&format!("{} (dòng cuối):\n", log_name));
            for l in lines {
                msg.push_str("  ");
                msg.push_str(&l);
                msg.push('\n');
            }
        }
    }
    crash_log(root, &msg);
}

/// Tên dễ đọc cho mã thoát / exception Windows.
pub fn describe_exit_code(code: i64) -> String {
    let u = code as u32;
    let name = match u {
        0xC000_0005 => "ACCESS_VIOLATION (truy cập bộ nhớ sai)",
        0xC000_001D => "ILLEGAL_INSTRUCTION (CPU không hỗ trợ lệnh mà thư viện native dùng, ví dụ AVX2/AVX512)",
        0xC000_0409 => "STACK_BUFFER_OVERRUN / fail-fast (abort)",
        0xC000_00FD => "STACK_OVERFLOW",
        0xC000_0374 => "HEAP_CORRUPTION",
        0xC000_0094 => "INT_DIVIDE_BY_ZERO",
        3 => "abort()",
        134 => "SIGABRT (abort)",
        139 => "SIGSEGV",
        132 => "SIGILL (illegal instruction)",
        _ => "",
    };
    if name.is_empty() {
        format!("mã thoát {} (0x{:08X})", code, u)
    } else {
        format!("mã thoát {} (0x{:08X}) = {}", code, u, name)
    }
}

/// Gọi sớm trong `main` (cả tiến trình chính và tiến trình con Whisper).
pub fn init(root: &Path, tag: &'static str) {
    let _ = ROOT.set(root.to_path_buf());
    let _ = TAG.set(tag);
    if tag == "app" {
        note_unfinished_asr(root);
    }
    platform::redirect_stderr(root);
    platform::install_handlers();
}

/// Nếu asr-trace.log của lần trước không kết thúc bằng "finished", app đã chết giữa chừng.
fn note_unfinished_asr(root: &Path) {
    let path = root.join("asr-trace.log");
    let lines = tail_lines(&path, 6);
    let Some(last) = lines.last() else { return };
    if last.contains(" finished") {
        return;
    }
    let mut msg = format!(
        "---- lần chạy trước kết thúc đột ngột khi nhận dạng Whisper (t={}) ----\n",
        now_secs()
    );
    for l in &lines {
        msg.push_str("  ");
        msg.push_str(l);
        msg.push('\n');
    }
    crash_log(root, &msg);
    // Đánh dấu đã ghi nhận để không báo lại ở lần mở sau.
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&path) {
        let _ = writeln!(f, "{} finished (đã ghi nhận crash trước đó)", now_secs());
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::io::IntoRawHandle;
    use std::path::Path;

    #[repr(C)]
    struct ExceptionRecord {
        code: u32,
        flags: u32,
        record: *mut ExceptionRecord,
        address: *mut c_void,
        num_params: u32,
        info: [usize; 15],
    }
    #[repr(C)]
    struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut c_void,
    }

    unsafe extern "system" {
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*mut ExceptionPointers) -> i32,
        ) -> *mut c_void;
        fn GetStdHandle(id: u32) -> *mut c_void;
        fn SetStdHandle(id: u32, handle: *mut c_void) -> i32;
    }
    unsafe extern "C" {
        fn _open_osfhandle(handle: isize, flags: i32) -> i32;
        fn _dup2(src: i32, dst: i32) -> i32;
        fn signal(sig: i32, handler: usize) -> usize;
    }

    const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
    const SIGABRT: i32 = 22;

    pub fn redirect_stderr(root: &Path) {
        unsafe {
            let cur = GetStdHandle(STD_ERROR_HANDLE) as isize;
            // Có console / pipe hợp lệ (chạy từ terminal) thì giữ nguyên.
            if cur != 0 && cur != -1 {
                return;
            }
            let Ok(f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join("stderr.log"))
            else {
                return;
            };
            let h = f.into_raw_handle();
            SetStdHandle(STD_ERROR_HANDLE, h as *mut c_void);
            let fd = _open_osfhandle(h as isize, 0x0020);
            if fd >= 0 {
                _dup2(fd, 2);
            }
        }
    }

    unsafe extern "system" fn veh(info: *mut ExceptionPointers) -> i32 {
        if info.is_null() || (*info).record.is_null() {
            return 0;
        }
        let rec = &*(*info).record;
        let fatal = matches!(
            rec.code,
            0xC000_0005 | 0xC000_001D | 0xC000_00FD | 0xC000_0409 | 0xC000_0374 | 0xC000_0094 | 0xC000_0096
        );
        if fatal {
            super::report(&format!(
                "Windows exception 0x{:08X} tại địa chỉ {:p} — {}",
                rec.code,
                rec.address,
                super::describe_exit_code(rec.code as i64)
            ));
        }
        0 // EXCEPTION_CONTINUE_SEARCH
    }

    unsafe extern "C" fn on_abort(_sig: i32) {
        super::report("SIGABRT: abort() được gọi. Chi tiết ở stderr.log và các log tiến trình con.");
    }

    pub fn install_handlers() {
        unsafe {
            AddVectoredExceptionHandler(1, veh);
            signal(SIGABRT, on_abort as usize);
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::path::Path;

    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }

    pub fn redirect_stderr(_root: &Path) {}

    unsafe extern "C" fn on_signal(sig: i32) {
        super::report(&format!("tín hiệu {} (6=abort, 11=segv, 4=illegal instruction, 7=bus)", sig));
        // Trả về handler mặc định rồi để tiến trình tự chết lại.
        signal(sig, 0);
    }

    pub fn install_handlers() {
        unsafe {
            for s in [4, 6, 7, 11] {
                signal(s, on_signal as usize);
            }
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use std::path::Path;
    pub fn redirect_stderr(_root: &Path) {}
    pub fn install_handlers() {}
}
