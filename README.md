# QCut Studio 2.0 (Rust)

Ứng dụng dựng video, phụ đề, dịch, lồng tiếng và xuất bản viết hoàn toàn bằng **Rust + egui/eframe**, hỗ trợ Windows, Linux và macOS.

## Tính năng

- Nhận dạng lời thoại (Whisper) / quét phụ đề cứng (RapidOCR)
- Dịch phụ đề bằng AI theo bộ 10 prompt thể loại + prompt tùy chỉnh, có cửa sổ ngữ cảnh
- Quản lý phân đoạn, phụ đề, lồng tiếng (Piper), nhạc nền, overlay
- Thiết kế layer trên preview, timeline nhiều track
- Xuất video hoàn chỉnh bằng FFmpeg
- Giao diện sáng/tối, cửa sổ tùy biến không viền

## Yêu cầu build

- [Rust](https://rustup.rs/) (stable). Trên Windows nên dùng toolchain MSVC (`x86_64-pc-windows-msvc`).
- Linux cần thêm thư viện hệ thống (X11/Wayland/OpenGL/ALSA) — xem bước cài đặt trong workflow CI.

```powershell
cargo build --release
```

File exe nằm tại `target\release\qcut-studio.exe`.

- Bản Windows được build với subsystem `windows`: **không mở cửa sổ console/PowerShell** khi chạy.
- Icon và thông tin phiên bản được nhúng vào exe qua `build.rs` (`public/logo.ico`).
- Ứng dụng cũng đặt icon cửa sổ/taskbar từ `public/logo.png`.

## Chạy thử

```powershell
cargo run --release
```

Ứng dụng cần toàn bộ thư viện và công cụ đặt **cùng cấp với file thực thi**:

```
qcut-studio.exe
assets/                 # font Be Vietnam Pro
public/                 # logo, nhạc mẫu (public/music)
scripts/                # transcribe.py, ocr-subtitles.py, ocr_support.py, vad_clips.py
tools/
  ffmpeg/               # ffmpeg, ffprobe (bản static)
  python312/            # Python 3.12 + thư viện (faster-whisper, RapidOCR, OpenCV, av...)
  piper/                # Piper TTS
  models/
    piper/              # giọng Piper tiếng Việt (.onnx + .onnx.json)
    rapidocr/           # model RapidOCR (.onnx)
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ.

> Toàn bộ `scripts/` và `tools/` (`python312/`, `piper/`, `models/piper/`, `models/rapidocr/`) được lưu trực tiếp trong git; chỉ model Whisper được tải trong ứng dụng.

## Dữ liệu & công cụ

- **Đã tích hợp sẵn** trong bộ cài/bản portable Windows: FFmpeg/FFprobe, Python 3.12 cùng thư viện (faster-whisper, RapidOCR/ONNX Runtime, OpenCV, `av`, NumPy...), Piper cùng giọng tiếng Việt, model RapidOCR và các script trong `scripts/`.
- **Chỉ model Whisper** được tải trong ứng dụng (mục Cài đặt → Model Whisper) và lưu ở `<dữ liệu>/models/whisper`.
- Vị trí dữ liệu người dùng (SQLite, project, asset, model Whisper...):
  - Bản cài đặt Windows mặc định (`%LOCALAPPDATA%\Programs\QCut Studio`): thư mục `data\` cạnh file exe.
  - Nếu cài vào thư mục chỉ đọc (ví dụ `C:\Program Files`): `%LOCALAPPDATA%\QCut Studio\data`.
  - Bản portable/chạy từ repo: thư mục `data/` cạnh file exe (hoặc thư mục gốc dự án) nếu ghi được.
  - Có thể ghi đè bằng biến môi trường `STUDIO_DATA_DIR`.
- Thư viện nhạc mẫu lấy từ `public/music` cạnh file exe (hoặc `LIBRARY_DIR`).
- Có thể ghi đè thư mục công cụ bằng `TOOLS_DIR`; từng công cụ (Python, Piper, FFmpeg, FFprobe) có thể đổi trong Cài đặt.
- Nhà cung cấp AI (OpenAI/Anthropic/Gemini/Ollama...) cấu hình trong Cài đặt → Nhà cung cấp AI.

## Đóng gói Windows (NSIS tiếng Việt)

Workflow dùng `installer/windows.nsi` để tạo bộ cài NSIS Unicode giao diện tiếng Việt. Bộ cài:

- Cài **theo từng người dùng** (không cần quyền quản trị viên) vào `%LOCALAPPDATA%\Programs\QCut Studio`.
- Đặt `qcut-studio.exe`, `assets\`, `public\`, `scripts\` và `tools\` (Python, Piper, RapidOCR, FFmpeg/FFprobe) **cùng cấp** trong thư mục cài đặt.
- Tạo lối tắt Desktop / Start Menu cho người dùng hiện tại (có thể bỏ chọn), mục Uninstall trong Windows và **giữ lại** dữ liệu người dùng trong `data\` khi gỡ cài đặt.
- Bản portable `.zip` giữ nguyên cấu trúc thư mục trên và lưu dữ liệu trong `data\` cạnh exe.

Build thủ công trên Windows (sau khi đã `cargo build --release`, có `scripts\` và `tools\` đầy đủ):

```powershell
$stage = "dist\QCut-Studio"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\qcut-studio.exe" "$stage\qcut-studio.exe" -Force
Copy-Item "assets", "public", "scripts", "tools" $stage -Recurse -Force
Copy-Item "README.md", "LICENSE" "$stage\" -Force
& "C:\Program Files (x86)\NSIS\makensis.exe" `
  /DVERSION=2.3.1 /DVERSION4=2.3.1.0 `
  "/DSTAGE_DIR=$PWD\$stage" "/DICON_FILE=$PWD\public\logo.ico" `
  "/DLICENSE_FILE=$PWD\LICENSE" `
  "/DOUTFILE=$PWD\dist\QCut-Studio-2.3.1-win-x64-setup.exe" `
  "installer\windows.nsi"
```

Bộ runtime tools Windows (`tools/python312/`, `tools/piper/`, `tools/models/`) và `scripts/` được lưu trực tiếp trong repo và CI sao chép vào gói build; FFmpeg/FFprobe static được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/`.

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 | `windows-latest` (MSVC) | Bộ cài NSIS tiếng Việt `QCut-Studio-<version>-win-x64-setup.exe` (cài theo người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio`) + bản portable `.zip`, đầy đủ exe + `assets/` + `public/` + `scripts/` + `tools/` (Python, Piper, RapidOCR, FFmpeg/FFprobe) |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `assets/` + `public/` + `scripts/` + `tools/ffmpeg/`) |
| macOS | `macos-latest` | Một file nén duy nhất `QCut-Studio-<version>-macos-<arch>.zip` (nhị phân + `assets/` + `public/` + `scripts/` + `tools/ffmpeg/`) |

- Mọi lần push/PR hoặc chạy tay đều upload artifact build.
- Khi push tag dạng `v*`, job `release` tạo GitHub Release và đính kèm toàn bộ gói của các nền tảng.
- Hiện bộ Python/Piper/RapidOCR đóng gói sẵn là bản Windows x64; bản Linux/macOS chỉ kèm FFmpeg/FFprobe + script và dùng Python/Piper cài trên hệ thống nếu có (`PATH` hoặc cấu hình trong Cài đặt).
