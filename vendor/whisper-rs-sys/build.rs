#![allow(clippy::uninlined_format_args)]

extern crate bindgen;
extern crate semver;

use cmake::Config;
use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

fn main() {
    let target = env::var("TARGET").unwrap();
    // Link C++ standard library
    if let Some(cpp_stdlib) = get_cpp_link_stdlib(&target) {
        println!("cargo:rustc-link-lib=dylib={}", cpp_stdlib);
    }
    // Link macOS Accelerate framework for matrix calculations
    if target.contains("apple") {
        println!("cargo:rustc-link-lib=framework=Accelerate");
        #[cfg(feature = "coreml")]
        {
            println!("cargo:rustc-link-lib=framework=Foundation");
            println!("cargo:rustc-link-lib=framework=CoreML");
        }
        #[cfg(feature = "metal")]
        {
            println!("cargo:rustc-link-lib=framework=Foundation");
            println!("cargo:rustc-link-lib=framework=Metal");
            println!("cargo:rustc-link-lib=framework=MetalKit");
        }
    }

    #[cfg(feature = "coreml")]
    println!("cargo:rustc-link-lib=static=whisper.coreml");

    #[cfg(feature = "openblas")]
    {
        if let Ok(openblas_path) = env::var("OPENBLAS_PATH") {
            println!(
                "cargo::rustc-link-search={}",
                PathBuf::from(openblas_path).join("lib").display()
            );
        }
        if cfg!(windows) {
            println!("cargo:rustc-link-lib=libopenblas");
        } else {
            println!("cargo:rustc-link-lib=openblas");
        }
    }
    #[cfg(feature = "cuda")]
    {
        println!("cargo:rustc-link-lib=cublas");
        println!("cargo:rustc-link-lib=cudart");
        println!("cargo:rustc-link-lib=cublasLt");
        println!("cargo:rustc-link-lib=cuda");
        cfg_if::cfg_if! {
            if #[cfg(target_os = "windows")] {
                let cuda_path = PathBuf::from(env::var("CUDA_PATH").unwrap()).join("lib/x64");
                println!("cargo:rustc-link-search={}", cuda_path.display());
            } else {
                println!("cargo:rustc-link-lib=culibos");
                println!("cargo:rustc-link-search=/usr/local/cuda/lib64");
                println!("cargo:rustc-link-search=/usr/local/cuda/lib64/stubs");
                println!("cargo:rustc-link-search=/opt/cuda/lib64");
                println!("cargo:rustc-link-search=/opt/cuda/lib64/stubs");
            }
        }
    }
    #[cfg(feature = "hipblas")]
    {
        println!("cargo:rustc-link-lib=hipblas");
        println!("cargo:rustc-link-lib=rocblas");
        println!("cargo:rustc-link-lib=amdhip64");

        cfg_if::cfg_if! {
            if #[cfg(target_os = "windows")] {
                panic!("Due to a problem with the last revision of the ROCm 5.7 library, it is not possible to compile the library for the windows environment.\nSee https://github.com/ggerganov/whisper.cpp/issues/2202 for more details.")
            } else {
                println!("cargo:rerun-if-env-changed=HIP_PATH");

                let hip_path = match env::var("HIP_PATH") {
                    Ok(path) =>PathBuf::from(path),
                    Err(_) => PathBuf::from("/opt/rocm"),
                };
                let hip_lib_path = hip_path.join("lib");

                println!("cargo:rustc-link-search={}",hip_lib_path.display());
            }
        }
    }

    #[cfg(feature = "openmp")]
    {
        if target.contains("gnu") {
            println!("cargo:rustc-link-lib=gomp");
        } else if target.contains("apple") {
            println!("cargo:rustc-link-lib=omp");
            println!("cargo:rustc-link-search=/opt/homebrew/opt/libomp/lib");
        }
    }

    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-env-changed=GGML_BACKEND_DL");
    println!("cargo:rerun-if-env-changed=GGML_CPU_ALL_VARIANTS");
    println!("cargo:rerun-if-env-changed=GGML_NATIVE");
    println!("cargo:rerun-if-env-changed=BUILD_SHARED_LIBS");
    println!("cargo:rerun-if-env-changed=LIBCLANG_PATH");
    println!("cargo:rerun-if-env-changed=LLVMInstallDir");
    println!("cargo:rerun-if-env-changed=CMAKE_C_COMPILER");
    println!("cargo:rerun-if-env-changed=CMAKE_CXX_COMPILER");

    // Dynamic backend loading (GGML_BACKEND_DL=ON) requires shared ggml/whisper
    // core libraries and builds every backend (including ggml-cpu-* variants)
    // as runtime-loaded MODULE libraries.
    let dynamic_backends = env::var("GGML_BACKEND_DL")
        .map(|v| {
            matches!(
                v.trim().to_ascii_uppercase().as_str(),
                "ON" | "1" | "TRUE" | "YES"
            )
        })
        .unwrap_or(false);
    let shared_libs = dynamic_backends || cfg!(feature = "intel-sycl");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let whisper_root = out.join("whisper.cpp");

    if !whisper_root.exists() {
        std::fs::create_dir_all(&whisper_root).unwrap();
        fs_extra::dir::copy("./whisper.cpp", &out, &Default::default()).unwrap_or_else(|e| {
            panic!(
                "Failed to copy whisper sources into {}: {}",
                whisper_root.display(),
                e
            )
        });
    }

    if env::var("WHISPER_DONT_GENERATE_BINDINGS").is_ok() {
        let _: u64 = std::fs::copy("src/bindings.rs", out.join("bindings.rs"))
            .expect("Failed to copy bindings.rs");
    } else {
        // https://github.com/rust-lang/rust-bindgen/issues/2691
        // https://github.com/rust-lang/rust-bindgen/issues/3264
        // https://gitlab.freedesktop.org/gstreamer/gst-plugins-rs/-/issues/779
        let package_msrv = match option_env!("CARGO_PKG_RUST_VERSION") {
            Some(v) if !v.is_empty() => {
                let v = semver::Version::parse(v).expect("Invalid CARGO_PKG_RUST_VERSION");
                bindgen::RustTarget::stable(v.minor, v.patch)
            }
            // as_chunks in utilities.rs requires 1.88+
            _ => bindgen::RustTarget::stable(88, 0),
        }
        .map_err(|v| v.to_string())
        .unwrap();

        let mut bindings = bindgen::Builder::default()
            .rust_edition(bindgen::RustEdition::Edition2021)
            .rust_target(package_msrv)
            .header("wrapper.h");

        #[cfg(feature = "metal")]
        {
            bindings = bindings.header("whisper.cpp/ggml/include/ggml-metal.h");
        }
        #[cfg(feature = "vulkan")]
        {
            bindings = bindings
                .header("whisper.cpp/ggml/include/ggml-vulkan.h")
                .clang_arg("-DGGML_USE_VULKAN=1");
        }

        let bindings = bindings
            .clang_arg("-I./whisper.cpp/")
            .clang_arg("-I./whisper.cpp/include")
            .clang_arg("-I./whisper.cpp/ggml/include")
            .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
            .generate();

        match bindings {
            Ok(b) => {
                let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
                b.write_to_file(out_path.join("bindings.rs"))
                    .expect("Couldn't write bindings!");
            }
            Err(e) => {
                println!("cargo:warning=Unable to generate bindings: {}", e);
                println!("cargo:warning=Using bundled bindings.rs, which may be out of date");
                // copy src/bindings.rs to OUT_DIR
                std::fs::copy("src/bindings.rs", out.join("bindings.rs"))
                    .expect("Unable to copy bindings.rs");
            }
        }
    };

    // stop if we're on docs.rs
    if env::var("DOCS_RS").is_ok() {
        return;
    }

    let mut config = Config::new(&whisper_root);

    config
        .profile("Release")
        .define("BUILD_SHARED_LIBS", if shared_libs { "ON" } else { "OFF" })
        .define("WHISPER_ALL_WARNINGS", "OFF")
        .define("WHISPER_ALL_WARNINGS_3RD_PARTY", "OFF")
        .define("WHISPER_BUILD_TESTS", "OFF")
        .define("WHISPER_BUILD_EXAMPLES", "OFF")
        .very_verbose(true)
        .pic(true);

    if cfg!(target_os = "windows") {
        // /utf-8 and /EHsc are MSVC/clang-cl flags; GNU/MinGW toolchains reject them.
        // CMake is invoked with explicit CMAKE_CXX_FLAGS, overriding its default /EHsc,
        // and clang-cl disables C++ exceptions unless /EHsc is passed.
        if target.contains("msvc") {
            config.cxxflag("/utf-8");
            config.cxxflag("/EHsc");
        }
        println!("cargo:rustc-link-lib=advapi32");
    }

    if cfg!(feature = "coreml") {
        config.define("WHISPER_COREML", "ON");
        config.define("WHISPER_COREML_ALLOW_FALLBACK", "1");
    }

    if cfg!(feature = "cuda") {
        config.define("GGML_CUDA", "ON");
        config.define("CMAKE_POSITION_INDEPENDENT_CODE", "ON");
        config.define("CMAKE_CUDA_FLAGS", "-Xcompiler=-fPIC");
    }

    if cfg!(feature = "hipblas") {
        config.define("GGML_HIP", "ON");
        config.define("CMAKE_C_COMPILER", "hipcc");
        config.define("CMAKE_CXX_COMPILER", "hipcc");
        println!("cargo:rerun-if-env-changed=AMDGPU_TARGETS");
        if let Ok(gpu_targets) = env::var("AMDGPU_TARGETS") {
            config.define("AMDGPU_TARGETS", gpu_targets);
        }
    }

    if cfg!(feature = "vulkan") {
        config.define("GGML_VULKAN", "ON");
        if cfg!(windows) {
            println!("cargo:rerun-if-env-changed=VULKAN_SDK");
            println!("cargo:rustc-link-lib=vulkan-1");
            let vulkan_path = match env::var("VULKAN_SDK") {
                Ok(path) => PathBuf::from(path),
                Err(_) => panic!(
                    "Please install Vulkan SDK and ensure that VULKAN_SDK env variable is set"
                ),
            };
            let vulkan_lib_path = vulkan_path.join("Lib");
            println!("cargo:rustc-link-search={}", vulkan_lib_path.display());
        } else if cfg!(target_os = "macos") {
            println!("cargo:rerun-if-env-changed=VULKAN_SDK");
            println!("cargo:rustc-link-lib=vulkan");
            let vulkan_path = match env::var("VULKAN_SDK") {
                Ok(path) => PathBuf::from(path),
                Err(_) => panic!(
                    "Please install Vulkan SDK and ensure that VULKAN_SDK env variable is set"
                ),
            };
            let vulkan_lib_path = vulkan_path.join("lib");
            println!("cargo:rustc-link-search={}", vulkan_lib_path.display());
        } else {
            println!("cargo:rustc-link-lib=vulkan");
        }
    }

    if cfg!(feature = "openblas") {
        config.define("GGML_BLAS", "ON");
        config.define("GGML_BLAS_VENDOR", "OpenBLAS");
        if env::var("BLAS_INCLUDE_DIRS").is_err() {
            panic!("BLAS_INCLUDE_DIRS environment variable must be set when using OpenBLAS");
        }
        config.define("BLAS_INCLUDE_DIRS", env::var("BLAS_INCLUDE_DIRS").unwrap());
        println!("cargo:rerun-if-env-changed=BLAS_INCLUDE_DIRS");
    }

    if cfg!(feature = "metal") {
        config.define("GGML_METAL", "ON");
        config.define("GGML_METAL_NDEBUG", "ON");
        config.define("GGML_METAL_EMBED_LIBRARY", "ON");
    } else {
        // Metal is enabled by default, so we need to explicitly disable it
        config.define("GGML_METAL", "OFF");
    }

    if cfg!(debug_assertions) || cfg!(feature = "force-debug") {
        // debug builds are too slow to even remotely be usable,
        // so we build with optimizations even in debug mode
        config.define("CMAKE_BUILD_TYPE", "RelWithDebInfo");
        config.cxxflag("-DWHISPER_DEBUG");
    } else {
        // we're in release mode, explicitly set to release mode
        // see also https://codeberg.org/tazz4843/whisper-rs/issues/226
        config.define("CMAKE_BUILD_TYPE", "Release");
    }

    // Allow passing any WHISPER or CMAKE compile flags
    for (key, value) in env::vars() {
        let is_whisper_flag =
            key.starts_with("WHISPER_") && key != "WHISPER_DONT_GENERATE_BINDINGS";
        let is_ggml_flag = key.starts_with("GGML_");
        let is_cmake_flag = key.starts_with("CMAKE_");
        if is_whisper_flag || is_ggml_flag || is_cmake_flag {
            config.define(&key, &value);
        }
    }

    if cfg!(not(feature = "openmp")) {
        config.define("GGML_OPENMP", "OFF");
    }

    if cfg!(feature = "intel-sycl") {
        config.define("GGML_SYCL", "ON");
        config.define("GGML_SYCL_TARGET", "INTEL");
        config.define("CMAKE_C_COMPILER", "icx");
        config.define("CMAKE_CXX_COMPILER", "icpx");
    }

    // On Windows MSVC targets, build whisper.cpp/ggml with clang-cl instead of
    // the MSVC compiler. clang-cl emits proper AVX+F16C code, allowing the
    // ivybridge/piledriver CPU backend variants (which real MSVC cannot build)
    // and avoiding stack-spilled SIMD code in the older AVX-only variants.
    // The Rust compiler target stays x86_64-pc-windows-msvc; only the native
    // CMake C/C++ compiler changes.
    if target.contains("msvc")
        && cfg!(target_os = "windows")
        && !cfg!(feature = "hipblas")
        && !cfg!(feature = "intel-sycl")
    {
        let clang_cl = find_clang_cl();
        config.generator_toolset("ClangCL");
        if env::var_os("CMAKE_C_COMPILER").is_none() {
            let compiler = clang_cl
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "clang-cl".to_string());
            config.define("CMAKE_C_COMPILER", &compiler);
        }
        if env::var_os("CMAKE_CXX_COMPILER").is_none() {
            let compiler = clang_cl
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "clang-cl".to_string());
            config.define("CMAKE_CXX_COMPILER", &compiler);
        }
        if let Some(bin) = clang_cl.as_ref().and_then(|p| p.parent()) {
            // VS generator uses the ClangCL toolset; keep clang-cl/LLVM tools
            // on PATH for both CMake compiler probes and MSBuild.
            let mut paths = vec![bin.to_path_buf()];
            if let Some(existing) = env::var_os("PATH") {
                paths.extend(env::split_paths(&existing));
            }
            if let Ok(joined) = env::join_paths(paths) {
                env::set_var("PATH", joined);
            }
        }
        match &clang_cl {
            Some(path) => println!(
                "cargo:warning=Using clang-cl for native whisper.cpp/ggml build: {}",
                path.display()
            ),
            None => println!(
                "cargo:warning=clang-cl not found in PATH/LLVM locations; relying on Visual Studio ClangCL toolset"
            ),
        }
    }

    let destination = config.build();

    add_link_search_path(&out.join("build")).unwrap();

    println!("cargo:rustc-link-search=native={}", destination.display());
    if dynamic_backends {
        // Core libraries are SHARED; backends (CPU, BLAS, Metal, CUDA, ...)
        // are MODULE plugins loaded at runtime with ggml_backend_load_all*.
        println!("cargo:rustc-link-lib=dylib=whisper");
        println!("cargo:rustc-link-lib=dylib=ggml");
        println!("cargo:rustc-link-lib=dylib=ggml-base");
        copy_dynamic_libraries(&out).unwrap_or_else(|e| {
            panic!(
                "Failed to copy dynamic ggml/whisper libraries into Cargo profile dir: {}",
                e
            )
        });
    } else if cfg!(feature = "intel-sycl") {
        println!("cargo:rustc-link-lib=whisper");
        println!("cargo:rustc-link-lib=ggml");
        println!("cargo:rustc-link-lib=ggml-base");
        println!("cargo:rustc-link-lib=ggml-cpu");
    } else {
        println!("cargo:rustc-link-lib=static=whisper");
        println!("cargo:rustc-link-lib=static=ggml");
        println!("cargo:rustc-link-lib=static=ggml-base");
        println!("cargo:rustc-link-lib=static=ggml-cpu");
    }
    if !dynamic_backends {
        if cfg!(target_os = "macos") || cfg!(feature = "openblas") {
            println!("cargo:rustc-link-lib=static=ggml-blas");
        }
        if cfg!(feature = "vulkan") {
            if cfg!(feature = "intel-sycl") {
                println!("cargo:rustc-link-lib=ggml-vulkan");
            } else {
                println!("cargo:rustc-link-lib=static=ggml-vulkan");
            }
        }

        if cfg!(feature = "hipblas") {
            println!("cargo:rustc-link-lib=static=ggml-hip");
        }

        if cfg!(feature = "metal") {
            println!("cargo:rustc-link-lib=static=ggml-metal");
        }

        if cfg!(feature = "cuda") {
            println!("cargo:rustc-link-lib=static=ggml-cuda");
        }

        if cfg!(feature = "openblas") {
            println!("cargo:rustc-link-lib=static=ggml-blas");
        }

        if cfg!(feature = "intel-sycl") {
            println!("cargo:rustc-link-lib=ggml-sycl");
        }
    }

    println!(
        "cargo:WHISPER_CPP_VERSION={}",
        get_whisper_cpp_version(&whisper_root)
            .expect("Failed to read whisper.cpp CMake config")
            .expect("Could not find whisper.cpp version declaration"),
    );

    // for whatever reason this file is generated during build and triggers cargo complaining
    _ = std::fs::remove_file("bindings/javascript/package.json");
}

fn is_shared_output(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if cfg!(windows) {
        lower.ends_with(".dll")
            && (lower.starts_with("whisper")
                || lower.starts_with("libwhisper")
                || lower.starts_with("ggml")
                || lower.starts_with("libggml"))
    } else {
        (lower.starts_with("libwhisper") || lower.starts_with("libggml"))
            && (lower.ends_with(".dylib") || lower.contains(".so"))
    }
}

fn collect_shared_libraries(dir: &Path, out: &mut BTreeMap<String, PathBuf>) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_shared_libraries(&path, out)?;
        } else if path.is_file() {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_shared_output(&name) {
                out.entry(name).or_insert(path);
            }
        }
    }
    Ok(())
}

fn cargo_profile_dir(out: &Path) -> std::io::Result<PathBuf> {
    let mut cur = out;
    while let Some(parent) = cur.parent() {
        if cur.file_name().and_then(|n| n.to_str()) == Some("build") {
            return Ok(parent.to_path_buf());
        }
        cur = parent;
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!(
            "Cannot locate Cargo profile directory from OUT_DIR={}",
            out.display()
        ),
    ))
}

fn copy_dynamic_libraries(out: &Path) -> std::io::Result<()> {
    let profile_dir = cargo_profile_dir(out)?;
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();

    // Installed artifacts first (they contain the canonical versioned links on Unix).
    for sub in ["bin", "lib", "lib64"] {
        collect_shared_libraries(&out.join(sub), &mut files)?;
    }
    // Build-tree artifacts (required on Windows, where CMake's install target
    // does not install DLLs/import libraries for these targets).
    collect_shared_libraries(&out.join("build"), &mut files)?;

    if files.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "No dynamic ggml/whisper libraries were produced (expected whisper, ggml, ggml-base and ggml-cpu-* plugins)",
        ));
    }

    let has = |needle: &str| {
        files
            .keys()
            .any(|name| name.to_ascii_lowercase().contains(needle))
    };
    let has_whisper = files
        .keys()
        .any(|name| {
            let lower = name.to_ascii_lowercase();
            lower.starts_with("whisper") || lower.starts_with("libwhisper")
        });
    let has_ggml_base = has("ggml-base");
    let has_cpu_variant = has("ggml-cpu-");
    let has_ivybridge = has("ggml-cpu-ivybridge");
    if !has_whisper || !has_ggml_base || !has_cpu_variant {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "Incomplete dynamic ggml/whisper build (whisper={has_whisper}, ggml-base={has_ggml_base}, ggml-cpu-*={has_cpu_variant}); files={:?}",
                files.keys().collect::<Vec<_>>()
            ),
        ));
    }
    if cfg!(target_os = "windows") && !has_ivybridge {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "Dynamic Windows build is missing ggml-cpu-ivybridge.dll (requires clang-cl AVX+F16C CPU variant); files={:?}",
                files.keys().collect::<Vec<_>>()
            ),
        ));
    }

    let mut copied = Vec::new();
    for (name, src) in &files {
        let dst = profile_dir.join(name);
        std::fs::copy(src, &dst)?;
        copied.push(name.clone());
    }

    // The ggml dl loader requires the exact platform extension (".so" on
    // Linux/macOS). If CMake only emitted versioned plugin names, add an
    // unversioned alias next to them in the Cargo profile directory.
    if !cfg!(windows) {
        for (name, src) in &files {
            let lower = name.to_ascii_lowercase();
            if lower.starts_with("libggml-cpu-") {
                if let Some(idx) = lower.find(".so.") {
                    let alias = format!("{}.so", &name[..idx]);
                    if !files.contains_key(&alias) {
                        std::fs::copy(src, profile_dir.join(&alias))?;
                        copied.push(alias);
                    }
                }
            }
        }
    }
    copied.sort();
    copied.dedup();
    println!(
        "cargo:warning=Dynamic ggml/whisper libraries copied to {}: {}",
        profile_dir.display(),
        copied.join(", ")
    );
    Ok(())
}

fn find_clang_cl() -> Option<PathBuf> {
    if let Ok(path) = env::var("CMAKE_C_COMPILER") {
        let p = PathBuf::from(&path);
        if p.is_file() {
            return Some(p);
        }
        if let Some(found) = find_on_path(&path) {
            return Some(found);
        }
    }
    if let Ok(path) = env::var("LLVMInstallDir") {
        let candidate = PathBuf::from(path).join("bin").join("clang-cl.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(path) = env::var("LIBCLANG_PATH") {
        let dir = PathBuf::from(path);
        let candidate = if dir.is_file() {
            dir.parent().map(|d| d.join("clang-cl.exe"))
        } else {
            Some(dir.join("clang-cl.exe"))
        };
        if let Some(candidate) = candidate {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    candidates_clang_cl().into_iter().find(|p| p.is_file())
}

fn candidates_clang_cl() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(found) = find_on_path("clang-cl.exe") {
        candidates.push(found);
    }
    if let Some(program_files) = env::var_os("ProgramFiles") {
        candidates.push(
            PathBuf::from(program_files)
                .join("LLVM")
                .join("bin")
                .join("clang-cl.exe"),
        );
    }
    candidates
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

// From https://github.com/alexcrichton/cc-rs/blob/fba7feded71ee4f63cfe885673ead6d7b4f2f454/src/lib.rs#L2462
fn get_cpp_link_stdlib(target: &str) -> Option<&'static str> {
    if target.contains("msvc") {
        None
    } else if target.contains("apple") || target.contains("freebsd") || target.contains("openbsd") {
        Some("c++")
    } else if target.contains("android") {
        Some("c++_shared")
    } else {
        Some("stdc++")
    }
}

fn add_link_search_path(dir: &std::path::Path) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }

    // Only emit directories that actually contain linkable artifacts. With
    // GGML_CPU_ALL_VARIANTS the CMake build tree has hundreds of nested
    // CMakeFiles/objects directories; exposing all of them as plain `-L`
    // paths makes rustc add them to PATH on Windows during proc-macro
    // expansion, overflowing the 32767-char environment limit and causing
    // spurious E0463 "can't find crate" errors. Emitting `native=` also keeps
    // these paths out of PATH on modern rustc.
    let mut has_linkable = false;
    let mut subdirs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            subdirs.push(path);
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".lib")
                || lower.ends_with(".a")
                || lower.ends_with(".dll")
                || lower.ends_with(".dylib")
                || lower.contains(".so")
            {
                has_linkable = true;
            }
        }
    }
    if has_linkable {
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
    for sub in subdirs {
        add_link_search_path(&sub)?;
    }
    Ok(())
}

fn get_whisper_cpp_version(whisper_root: &std::path::Path) -> std::io::Result<Option<String>> {
    let cmake_lists = BufReader::new(File::open(whisper_root.join("CMakeLists.txt"))?);

    for line in cmake_lists.lines() {
        let line = line?;

        if let Some(suffix) = line.strip_prefix(r#"project("whisper.cpp" VERSION "#) {
            let whisper_cpp_version = suffix.trim_end_matches(')');
            return Ok(Some(whisper_cpp_version.into()));
        }
    }

    Ok(None)
}
