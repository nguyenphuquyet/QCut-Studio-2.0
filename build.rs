fn main() {
    println!("cargo:rerun-if-changed=public/logo.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("public/logo.ico");
        res.set("ProductName", "QCut Studio");
        res.set("FileDescription", "QCut Studio");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("OriginalFilename", "qcut-studio.exe");
        res.set("LegalCopyright", "© 2026 QCut Studio");
        if let Err(err) = res.compile() {
            panic!("Không thể nhúng icon/tài nguyên Windows vào exe: {err}");
        }
    }

    #[cfg(target_os = "macos")]
    link_macos_compiler_rt();
}

/// ONNX Runtime được liên kết tĩnh; các object CoreML trong `libonnxruntime.a`
/// gọi `___isPlatformVersionAtLeast` của compiler-rt. Thin LTO loại bỏ định nghĩa
/// yếu trong std nên phải liên kết `libclang_rt.osx.a` tường minh
/// (xem pykeio/ort#681).
#[cfg(target_os = "macos")]
fn link_macos_compiler_rt() {
    use std::path::PathBuf;
    use std::process::Command;

    let mut candidates: Vec<String> = Vec::new();
    if let Ok(cc) = std::env::var("CC") {
        if !cc.trim().is_empty() {
            candidates.push(cc);
        }
    }
    if let Ok(output) = Command::new("xcrun").args(["--find", "clang"]).output() {
        if output.status.success() {
            let clang = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !clang.is_empty() {
                candidates.push(clang);
            }
        }
    }
    candidates.push("clang".to_string());

    for clang in candidates {
        let Ok(output) = Command::new(&clang).arg("-print-resource-dir").output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let resource_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if resource_dir.is_empty() {
            continue;
        }
        let darwin_dir = PathBuf::from(&resource_dir).join("lib").join("darwin");
        let archive = darwin_dir.join("libclang_rt.osx.a");
        if archive.is_file() {
            println!("cargo:rerun-if-changed={}", archive.display());
            println!("cargo:rustc-link-search=native={}", darwin_dir.display());
            println!("cargo:rustc-link-lib=static:-bundle=clang_rt.osx");
            return;
        }
    }

    panic!(
        "Không tìm thấy libclang_rt.osx.a trong compiler-rt của clang; \
         cài Xcode Command Line Tools hoặc đặt CC trỏ tới clang có compiler-rt"
    );
}
