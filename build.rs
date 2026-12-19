fn main() {
    println!("cargo:rerun-if-changed=public/logo.ico");
    println!("cargo:rerun-if-changed=build.rs");

    // Load the bundled ONNX Runtime shared library from next to the executable.
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    #[cfg(target_os = "macos")]
    println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path");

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
}
