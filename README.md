# QCut Studio 2.0 (Rust)

Ứng dụng dựng video, phụ đề, dịch, lồng tiếng và xuất bản viết hoàn toàn bằng **Rust + egui/eframe**, hỗ trợ Windows, Linux và macOS. Toàn bộ nhận dạng giọng nói, OCR và VAD đều chạy native trong Rust, không cần Python.

## Tính năng

- Nhận dạng lời thoại bằng **Whisper.cpp** (model GGML) + **VAD Silero** native
- Quét phụ đề cứng bằng **RapidOCR + ONNX Runtime** native, mặc định CPU-only, có thể chuyển sang GPU nếu có thư viện/phần cứng hỗ trợ
- Dịch phụ đề bằng AI theo bộ 10 prompt thể loại + prompt tùy chỉnh, có cửa sổ ngữ cảnh
- Quản lý phân đoạn, phụ đề, lồng tiếng (Piper), nhạc nền, overlay
- Thiết kế layer trên preview, timeline nhiều track
- Xuất video hoàn chỉnh bằng FFmpeg
- Giao diện sáng/tối, cửa sổ tùy biến không viền

## Yêu cầu build

- [Rust](https://rustup.rs/) **stable >= 1.92** (do `rapidocr-core`/`ort-sys` yêu cầu). Trên Windows nên dùng toolchain MSVC (`x86_64-pc-windows-msvc`).
- **CMake** và **LLVM/libclang** (cho `whisper-rs` biên dịch whisper.cpp và bindgen):
  - Windows: cài CMake + LLVM, đặt `LIBCLANG_PATH` trỏ tới thư mục chứa `libclang.dll` (ví dụ `C:\Program Files\LLVM\bin`).
  - Linux: `cmake clang llvm libclang-dev` cùng các thư viện hệ thống (X11/Wayland/OpenGL/ALSA) — xem bước cài đặt trong workflow CI.
  - macOS: `brew install llvm cmake`, đặt `LIBCLANG_PATH=$(brew --prefix llvm)/lib`.

```powershell
cargo build --release
```

File exe nằm tại `target\release\qcut-studio.exe`.

- Bản Windows được build với subsystem `windows`: **không mở cửa sổ console/PowerShell** khi chạy.
- Icon và thông tin phiên bản được nhúng vào exe qua `build.rs` (`public/logo.ico`).
- Ứng dụng cũng đặt icon cửa sổ/taskbar từ `public/logo.png`.
- ONNX Runtime được **nạp động lúc chạy** (`ort` dùng feature `load-dynamic`), không liên kết tĩnh và không biên dịch ONNX Runtime từ mã nguồn. Bước build không cần tải hay liên kết ONNX Runtime; thư viện động chính thức của Microsoft được CI đóng gói cạnh file thực thi.
- Mặc định dùng gói **CPU-only chính thức ONNX Runtime v1.31.0** để tương thích mọi phần cứng, kể cả CPU đời cũ thiếu AVX2/BMI2/FMA (như Xeon E3-1220 V2 Ivy Bridge) và VM không GPU. Giao diện vẫn cho chọn CPU / Tự động / GPU (CUDA, DirectML, CoreML, ROCm, TensorRT); nếu thiếu thư viện GPU hoặc EP không khả dụng, ứng dụng tự quay về CPU thay vì lỗi.

## Chạy thử

```powershell
cargo run --release
```

Ứng dụng cần toàn bộ thư viện và công cụ đặt **cùng cấp với file thực thi**:

```
qcut-studio.exe          # trên Linux/macOS: qcut-studio
onnxruntime.dll          # Linux: libonnxruntime.so · macOS: libonnxruntime.dylib
onnxruntime_providers_shared.dll   # Linux: libonnxruntime_providers_shared.so (nếu có)
msvcp140.dll             # Windows: VC++ runtime app-local cho onnxruntime.dll
msvcp140_1.dll
vcruntime140.dll
vcruntime140_1.dll
onnxruntime-gpu/         # tùy chọn: thư viện ONNX Runtime GPU tương thích (xem bên dưới)
whisper.dll              # Linux: libwhisper.so* · macOS: libwhisper*.dylib
ggml.dll                 # Linux: libggml.so* · macOS: libggml*.dylib
ggml-base.dll            # Linux: libggml-base.so* · macOS: libggml-base*.dylib
ggml-cpu-*.dll           # Linux/macOS: libggml-cpu-*.so (nạp động theo CPU lúc chạy)
assets/                  # font Be Vietnam Pro
public/                  # logo, nhạc mẫu (public/music)
licenses/                # giấy phép ONNX Runtime / VC++ runtime
tools/
  ffmpeg/                # ffmpeg, ffprobe (bản static)
  piper/                 # Piper TTS
  models/
    piper/               # giọng Piper tiếng Việt (.onnx + .onnx.json)
    rapidocr/            # model RapidOCR (.onnx) + từ điển (.txt)
    vad/                 # model Silero VAD (ggml-silero-v5.1.2.bin)
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ.

> Toàn bộ `tools/` (`piper/`, `models/piper/`, `models/rapidocr/`, `models/vad/`) được lưu trực tiếp trong git; chỉ model Whisper (GGML) được tải trong ứng dụng.

## Dữ liệu & công cụ

- **Đã tích hợp sẵn** trong bộ cài/bản portable: FFmpeg/FFprobe, Piper cùng giọng tiếng Việt, model RapidOCR + từ điển, model VAD Silero, cùng thư viện ONNX Runtime động chính thức bản CPU-only (Windows kèm VC++ runtime app-local; Linux/macOS kèm `.so`/`.dylib`).
- **Chỉ model Whisper (GGML)** được tải trong ứng dụng (mục Cài đặt → Quản lý model) và lưu ở `<dữ liệu>/models/whisper/ggml-<id>.bin`. Các model có sẵn: `tiny`, `small`, `large-v3-turbo`, `large-v3` (tải từ `ggerganov/whisper.cpp`).
- **Nhận dạng lời thoại** dùng Whisper.cpp native trên CPU, tự lọc khoảng lặng bằng VAD Silero khi bật trong Cài đặt; audio được giải mã và chia cửa sổ 30 giây qua FFmpeg.
- **Quét phụ đề cứng** dùng RapidOCR 0.3 + ONNX Runtime động; hỗ trợ zh/ja (ch), en, ko, vi/fr/de/es (latin), lấy mẫu khung hình qua FFmpeg. Mặc định chạy CPU-only; có thể chọn thiết bị OCR theo dự án hoặc mặc định toàn cục (xem mục bên dưới).
- **Chọn thiết bị OCR / ONNX Runtime động:**
  - Mặc định `CPU` dùng thư viện chính thức CPU-only đặt cạnh file thực thi: Windows `onnxruntime.dll`, Linux `libonnxruntime.so`, macOS `libonnxruntime.dylib`. Có thể ghi đè bằng `QCUT_ORT_LIB` hoặc `ORT_DYLIB_PATH` (đường dẫn tới file thư viện).
  - Trong tab Nhận dạng → RapidOCR có mục **Thiết bị OCR** theo từng dự án (`Theo cài đặt chung`, `CPU`, `Tự động`, `GPU`, `CUDA`, `DirectML`, `CoreML`, `ROCm`, `TensorRT`); mục **Cài đặt → Công cụ & thư mục → Thiết bị OCR mặc định** đặt giá trị toàn cục.
  - `CPU`: luôn dùng CPU. `auto`: thử các GPU execution provider có sẵn trong thư viện đang nạp, nếu không có thì CPU. `gpu`: ưu tiên GPU theo thứ tự nền tảng (macOS: CoreML; Windows: CUDA → DirectML; Linux: CUDA → ROCm) rồi tự quay về CPU nếu thư viện không hỗ trợ, thiếu driver/phần cứng hoặc khởi tạo session thất bại. Chỉ định tên EP (`cuda`, `directml`/`dml`, `coreml`/`metal`, `rocm`, `tensorrt`/`trt`) để ép một EP cụ thể, vẫn tự fallback CPU khi không khả dụng.
  - Muốn thử GPU: đặt thư viện ONNX Runtime GPU tương thích vào thư mục `onnxruntime-gpu/` cạnh file thực thi (có thể để file trực tiếp hoặc trong `onnxruntime-gpu/lib/`), hoặc chỉ định `QCUT_ORT_GPU_DIR` (thư mục) / `QCUT_ORT_GPU_LIB` (file thư viện). Runtime GPU tương thích có thể tải từ gói official `gpu_cuda12`/`gpu_cuda13` của Microsoft (Windows/Linux) hoặc gói DirectML/CoreML phù hợp; bản CPU-only mặc định không chứa GPU EP nên khi chọn GPU sẽ tự dùng CPU.
  - Nếu có thư viện GPU, ứng dụng nạp nó trước để một tiến trình có thể chuyển CPU/GPU theo từng job; nếu nạp thất bại sẽ thử thư viện CPU. ONNX Runtime chỉ cho phép một thư viện được nạp trong mỗi tiến trình nên không thể đổi sang thư viện khác giữa chừng nếu chưa khởi động lại ứng dụng.
  - Khi chạy trong repo (`cargo run`), đặt `QCUT_ORT_LIB` trỏ tới thư viện động đã tải (ví dụ file trong `.tmp/ort-official/.../lib/`) hoặc chép thư viện cạnh exe.
- Vị trí dữ liệu người dùng (SQLite, project, asset, model Whisper...):
  - Bản cài đặt Windows mặc định (`%LOCALAPPDATA%\Programs\QCut Studio`): thư mục `data\` cạnh file exe.
  - Nếu cài vào thư mục chỉ đọc (ví dụ `C:\Program Files`): `%LOCALAPPDATA%\QCut Studio\data`.
  - Bản portable/chạy từ repo: thư mục `data/` cạnh file exe (hoặc thư mục gốc dự án) nếu ghi được.
  - Có thể ghi đè bằng biến môi trường `STUDIO_DATA_DIR`.
- Thư viện nhạc mẫu lấy từ `public/music` cạnh file exe (hoặc `LIBRARY_DIR`).
- Có thể ghi đè thư mục công cụ bằng `TOOLS_DIR`; từng công cụ (Whisper model, Piper, FFmpeg, FFprobe) có thể đổi trong Cài đặt.
- Nhà cung cấp AI (OpenAI/Anthropic/Gemini/Ollama...) cấu hình trong Cài đặt → Nhà cung cấp AI.

## Đóng gói Windows (NSIS tiếng Việt)

Workflow dùng `installer/windows.nsi` để tạo bộ cài NSIS Unicode giao diện tiếng Việt. Bộ cài:

- Cài **theo từng người dùng** (không cần quyền quản trị viên) vào `%LOCALAPPDATA%\Programs\QCut Studio`.
- Đặt `qcut-studio.exe`, thư viện ONNX Runtime động chính thức (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`, VC++ runtime app-local), `assets\`, `public\`, `licenses\` và `tools\` (Piper + giọng, RapidOCR + từ điển, VAD Silero, FFmpeg/FFprobe) **cùng cấp** trong thư mục cài đặt.
- Tạo lối tắt Desktop / Start Menu cho người dùng hiện tại (có thể bỏ chọn), mục Uninstall trong Windows và **giữ lại** dữ liệu người dùng trong `data\` khi gỡ cài đặt.
- Bản portable `.zip` giữ nguyên cấu trúc thư mục trên và lưu dữ liệu trong `data\` cạnh exe.

Lưu ý tương thích CPU (Whisper/ggml): `.cargo/config.toml` bật **Dynamic Backend Loading** (`GGML_NATIVE=OFF`, `GGML_BACKEND_DL=ON`, `GGML_CPU_ALL_VARIANTS=ON`). `whisper-rs-sys` được vendor tại `vendor/whisper-rs-sys` để build `BUILD_SHARED_LIBS=ON` và liên kết động (`whisper`, `ggml`, `ggml-base`), còn mọi biến thể CPU (`ggml-cpu-x64`, `-sse42`, `-sandybridge`, `-haswell`, `-skylakex`, `-cannonlake`, `-cascadelake`, `-icelake`, `-alderlake`, ...) là module động. Lúc chạy, trước khi khởi tạo Whisper, ứng dụng gọi `ggml_backend_load_all_from_path` với thư mục chứa file thực thi; ggml tự chọn backend có điểm cao nhất mà CPU hiện tại hỗ trợ (máy mới dùng AVX2/AVX512, máy cũ tự lùi về x64/SSE4.2/AVX, không crash). Nếu thiếu `ggml-cpu-*.dll`/`libggml-cpu-*.so` cạnh exe, ứng dụng báo lỗi rõ ràng. Khi đổi cấu hình native cần build lại: `cargo clean -p whisper-rs-sys` rồi `cargo build --release`. Bản build tự chép các thư viện động vào `target/release` để chạy thử bằng `cargo run --release`; khi đóng gói phải chép đủ `whisper*`, `ggml*` và `ggml-cpu-*` cạnh file thực thi.

Build thủ công trên Windows (sau khi đã `cargo build --release`):

```powershell
$stage = "dist\QCut-Studio"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\qcut-studio.exe" "$stage\qcut-studio.exe" -Force
# Thư viện động Whisper/ggml + toàn bộ backend CPU (nạp động lúc chạy).
Copy-Item "target\release\whisper.dll", "target\release\ggml*.dll" $stage -Force
Copy-Item "assets", "public", "tools" $stage -Recurse -Force
Copy-Item "README.md", "LICENSE" "$stage\" -Force

# ONNX Runtime động chính thức (CPU-only mặc định) + VC++ runtime app-local.
$ortVersion = "1.31.0"
$ortZip = ".tmp\ort-official\onnxruntime-win-x64-$ortVersion.zip"
$ortRoot = ".tmp\ort-official\win\onnxruntime-win-x64-$ortVersion"
New-Item -ItemType Directory -Force -Path ".tmp\ort-official", "$stage\licenses\onnxruntime", "$stage\licenses\vc_runtime" | Out-Null
if (-not (Test-Path $ortZip)) {
  curl.exe -L --fail --retry 5 -o $ortZip "https://github.com/microsoft/onnxruntime/releases/download/v$ortVersion/onnxruntime-win-x64-$ortVersion.zip"
}
if ((Get-FileHash $ortZip -Algorithm SHA256).Hash.ToLowerInvariant() -ne "3958d8a44984160692c1b4ffd0de3cb48f8c39f9d34bb31e433db06e30b82195") { throw "SHA256 ONNX Runtime không khớp" }
Expand-Archive -Path $ortZip -DestinationPath ".tmp\ort-official\win" -Force
Copy-Item "$ortRoot\lib\onnxruntime.dll", "$ortRoot\lib\onnxruntime_providers_shared.dll" $stage -Force
Copy-Item "$ortRoot\LICENSE", "$ortRoot\ThirdPartyNotices.txt", "$ortRoot\VERSION_NUMBER", "$ortRoot\GIT_COMMIT_ID", "$ortRoot\README.md", "$ortRoot\Privacy.md" "$stage\licenses\onnxruntime\" -Force
foreach ($dll in @("msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll")) {
  Copy-Item "$env:SystemRoot\System32\$dll" "$stage\$dll" -Force
}
"Microsoft Visual C++ Redistributable runtime DLLs (app-local deployment).`r`nLicense: https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files" | Set-Content "$stage\licenses\vc_runtime\NOTICE.txt" -Encoding UTF8

& "C:\Program Files (x86)\NSIS\makensis.exe" `
  /DVERSION=2.3.1 /DVERSION4=2.3.1.0 `
  "/DSTAGE_DIR=$PWD\$stage" "/DICON_FILE=$PWD\public\logo.ico" `
  "/DLICENSE_FILE=$PWD\LICENSE" `
  "/DOUTFILE=$PWD\dist\QCut-Studio-2.3.1-win-x64-setup.exe" `
  "installer\windows.nsi"
```

Bộ runtime tools (`tools/piper/`, `tools/models/`) được lưu trực tiếp trong repo và CI sao chép vào gói build; FFmpeg/FFprobe static được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/`. ONNX Runtime là thư viện động chính thức của Microsoft (`v1.31.0`, bản CPU-only cho Windows/Linux/macOS arm64, có kiểm tra SHA256) được CI tải và đặt cạnh file thực thi; không còn liên kết tĩnh hay biên dịch ONNX Runtime từ mã nguồn.

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 | `windows-latest` (MSVC) | Bộ cài NSIS tiếng Việt `QCut-Studio-<version>-win-x64-setup.exe` (cài theo người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio`) + bản portable `.zip`, đầy đủ exe + thư viện động whisper/ggml (`whisper.dll`, `ggml.dll`, `ggml-base.dll`, toàn bộ `ggml-cpu-*.dll`) + ONNX Runtime động CPU-only (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`) + VC++ runtime + `assets/` + `public/` + `licenses/` + `tools/` (Piper, RapidOCR, VAD, FFmpeg/FFprobe) |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `libwhisper.so*` + `libggml.so*` + `libggml-base.so*` + toàn bộ `libggml-cpu-*.so` + `libonnxruntime.so` + `libonnxruntime_providers_shared.so` + `assets/` + `public/` + `licenses/` + `tools/` gồm model Piper/RapidOCR/VAD và `tools/ffmpeg/`) |
| macOS arm64 | `macos-latest` | Một file nén duy nhất `QCut-Studio-<version>-macos-arm64.zip` (nhị phân + `libwhisper*.dylib` + `libggml*.dylib` + toàn bộ `libggml-cpu-*.so` + `libonnxruntime.dylib` + `assets/` + `public/` + `licenses/` + `tools/` gồm model Piper/RapidOCR/VAD và `tools/ffmpeg/`; ONNX Runtime 1.31.0 chính thức chỉ có bản macOS arm64) |

- Mọi lần push/PR hoặc chạy tay đều upload artifact build.
- Khi push tag dạng `v*`, job `release` tạo GitHub Release và đính kèm toàn bộ gói của các nền tảng.
- Bộ Piper binary đóng gói sẵn trong repo là bản Windows x64 (`tools/piper/piper.exe`). Trên Linux/macOS, bản build kèm sẵn model Piper/RapidOCR/VAD, RapidOCR và VAD chạy native; Piper có thể dùng binary cài trên hệ thống (`PATH` hoặc cấu hình trong Cài đặt).
