# QCut Studio 2.0 (Rust)

Ứng dụng dựng video, phụ đề, dịch, lồng tiếng và xuất bản viết hoàn toàn bằng **Rust + egui/eframe**, hỗ trợ Windows, Linux và macOS. Toàn bộ nhận dạng giọng nói, OCR và VAD đều chạy native trong Rust, không cần Python.

## Tính năng

- Nhận dạng lời thoại bằng **Whisper.cpp** (model GGML) + **VAD Silero** native
- Quét phụ đề cứng bằng **RapidOCR + ONNX Runtime** native (CPU)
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
- Khi build, `ort` (feature `download-binaries` + `copy-dylibs`) tải sẵn ONNX Runtime và **liên kết tĩnh** vào file thực thi (`libonnxruntime.a` trên Linux/macOS, `onnxruntime.lib` trên Windows). Trên Windows, gói prebuilt DirectML kèm `DirectML.dll` được sao chép vào `target\release` và phải đặt cạnh `qcut-studio.exe`; Linux/macOS không cần thư viện `.so`/`.dylib` riêng.
- Trên macOS, `build.rs` liên kết thêm `libclang_rt.osx.a` của clang compiler-rt (các object CoreML gọi `___isPlatformVersionAtLeast`, bị thin LTO loại khỏi std).

## Chạy thử

```powershell
cargo run --release
```

Ứng dụng cần toàn bộ thư viện và công cụ đặt **cùng cấp với file thực thi**:

```
qcut-studio.exe
DirectML.dll            # chỉ Windows (ONNX Runtime directml; Linux/macOS đã liên kết tĩnh)
assets/                 # font Be Vietnam Pro
public/                 # logo, nhạc mẫu (public/music)
tools/
  ffmpeg/               # ffmpeg, ffprobe (bản static)
  piper/                # Piper TTS
  models/
    piper/              # giọng Piper tiếng Việt (.onnx + .onnx.json)
    rapidocr/           # model RapidOCR (.onnx) + từ điển (.txt)
    vad/                # model Silero VAD (ggml-silero-v5.1.2.bin)
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ.

> Toàn bộ `tools/` (`piper/`, `models/piper/`, `models/rapidocr/`, `models/vad/`) được lưu trực tiếp trong git; chỉ model Whisper (GGML) được tải trong ứng dụng.

## Dữ liệu & công cụ

- **Đã tích hợp sẵn** trong bộ cài/bản portable: FFmpeg/FFprobe, Piper cùng giọng tiếng Việt, model RapidOCR + từ điển, model VAD Silero và ONNX Runtime (liên kết tĩnh trong file thực thi; Windows kèm `DirectML.dll`).
- **Chỉ model Whisper (GGML)** được tải trong ứng dụng (mục Cài đặt → Quản lý model) và lưu ở `<dữ liệu>/models/whisper/ggml-<id>.bin`. Các model có sẵn: `tiny`, `small`, `large-v3-turbo`, `large-v3` (tải từ `ggerganov/whisper.cpp`).
- **Nhận dạng lời thoại** dùng Whisper.cpp native trên CPU, tự lọc khoảng lặng bằng VAD Silero khi bật trong Cài đặt; audio được giải mã và chia cửa sổ 30 giây qua FFmpeg.
- **Quét phụ đề cứng** dùng RapidOCR 0.3 + ONNX Runtime native trên CPU; hỗ trợ zh/ja (ch), en, ko, vi/fr/de/es (latin), lấy mẫu khung hình qua FFmpeg.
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
- Đặt `qcut-studio.exe`, `DirectML.dll`, `assets\`, `public\` và `tools\` (Piper + giọng, RapidOCR + từ điển, VAD Silero, FFmpeg/FFprobe) **cùng cấp** trong thư mục cài đặt.
- Tạo lối tắt Desktop / Start Menu cho người dùng hiện tại (có thể bỏ chọn), mục Uninstall trong Windows và **giữ lại** dữ liệu người dùng trong `data\` khi gỡ cài đặt.
- Bản portable `.zip` giữ nguyên cấu trúc thư mục trên và lưu dữ liệu trong `data\` cạnh exe.

Build thủ công trên Windows (sau khi đã `cargo build --release`):

```powershell
$stage = "dist\QCut-Studio"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\qcut-studio.exe" "$stage\qcut-studio.exe" -Force
Get-ChildItem "target\release" -Filter "*.dll" | ForEach-Object { [System.IO.File]::Copy($_.FullName, (Join-Path $stage $_.Name), $true) }
Copy-Item "assets", "public", "tools" $stage -Recurse -Force
Copy-Item "README.md", "LICENSE" "$stage\" -Force
& "C:\Program Files (x86)\NSIS\makensis.exe" `
  /DVERSION=2.3.1 /DVERSION4=2.3.1.0 `
  "/DSTAGE_DIR=$PWD\$stage" "/DICON_FILE=$PWD\public\logo.ico" `
  "/DLICENSE_FILE=$PWD\LICENSE" `
  "/DOUTFILE=$PWD\dist\QCut-Studio-2.3.1-win-x64-setup.exe" `
  "installer\windows.nsi"
```

Bộ runtime tools (`tools/piper/`, `tools/models/`) được lưu trực tiếp trong repo và CI sao chép vào gói build; FFmpeg/FFprobe static được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/`. ONNX Runtime được liên kết tĩnh vào file thực thi; riêng Windows cần sao chép `DirectML.dll` từ `target/release` vào cùng cấp với file thực thi.

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 | `windows-latest` (MSVC) | Bộ cài NSIS tiếng Việt `QCut-Studio-<version>-win-x64-setup.exe` (cài theo người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio`) + bản portable `.zip`, đầy đủ exe + `DirectML.dll` + `assets/` + `public/` + `tools/` (Piper, RapidOCR, VAD, FFmpeg/FFprobe) |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `assets/` + `public/` + `tools/` gồm model Piper/RapidOCR/VAD và `tools/ffmpeg/`; ONNX Runtime liên kết tĩnh) |
| macOS | `macos-latest` | Một file nén duy nhất `QCut-Studio-<version>-macos-<arch>.zip` (nhị phân + `assets/` + `public/` + `tools/` gồm model Piper/RapidOCR/VAD và `tools/ffmpeg/`; ONNX Runtime liên kết tĩnh) |

- Mọi lần push/PR hoặc chạy tay đều upload artifact build.
- Khi push tag dạng `v*`, job `release` tạo GitHub Release và đính kèm toàn bộ gói của các nền tảng.
- Bộ Piper binary đóng gói sẵn trong repo là bản Windows x64 (`tools/piper/piper.exe`). Trên Linux/macOS, bản build kèm sẵn model Piper/RapidOCR/VAD, RapidOCR và VAD chạy native; Piper có thể dùng binary cài trên hệ thống (`PATH` hoặc cấu hình trong Cài đặt).
