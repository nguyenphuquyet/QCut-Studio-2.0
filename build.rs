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
}
