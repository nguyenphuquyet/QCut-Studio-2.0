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

Ứng dụng cần `assets/` (font Be Vietnam Pro) và `public/` (logo, nhạc mẫu `public/music`) đặt **cùng cấp với file thực thi**:

```
qcut-studio.exe
assets/
public/
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ.

## Dữ liệu & công cụ ngoài

- Dữ liệu người dùng (SQLite, project, asset, model...) mặc định nằm ở `data/` cạnh file exe; có thể đổi bằng biến môi trường `STUDIO_DATA_DIR`.
- Thư viện nhạc mẫu lấy từ `public/music` cạnh file exe (hoặc `LIBRARY_DIR`).
- Các công cụ ngoài (FFmpeg/FFprobe, Python + Whisper/RapidOCR, Piper) được đặt trong `tools/` cạnh file exe (hoặc `TOOLS_DIR`) và **không** được đưa lên git do dung lượng lớn; ứng dụng có thể tự tìm trong `PATH` hoặc tải model Whisper khi cần.
- Nhà cung cấp AI (OpenAI/Anthropic/Gemini/Ollama...) cấu hình trong Cài đặt → Nhà cung cấp AI.

## Đóng gói Windows (NSIS tiếng Việt)

Workflow dùng `installer/windows.nsi` để tạo bộ cài NSIS Unicode giao diện tiếng Việt. Bộ cài:

- Cài theo từng người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio` (không cần quyền admin).
- Đặt `qcut-studio.exe`, `assets\` và `public\` **cùng cấp** trong thư mục cài đặt.
- Tạo lối tắt Desktop / Start Menu (có thể bỏ chọn), mục Uninstall trong Windows và giữ lại thư mục `data\` khi gỡ cài đặt.

Build thủ công trên Windows (sau khi đã `cargo build --release`):

```powershell
$stage = "dist\QCut-Studio"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\qcut-studio.exe" "$stage\qcut-studio.exe" -Force
Copy-Item "assets" "$stage\assets" -Recurse -Force
Copy-Item "public" "$stage\public" -Recurse -Force
Copy-Item "README.md", "LICENSE" "$stage\" -Force
& "C:\Program Files (x86)\NSIS\makensis.exe" `
  /DVERSION=2.3.1 /DVERSION4=2.3.1.0 `
  "/DSTAGE_DIR=$PWD\$stage" "/DICON_FILE=$PWD\public\logo.ico" `
  "/DOUTFILE=$PWD\dist\QCut-Studio-2.3.1-win-x64-setup.exe" `
  "installer\windows.nsi"
```

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 | `windows-latest` (MSVC) | Bộ cài NSIS tiếng Việt `QCut-Studio-<version>-win-x64-setup.exe` + bản portable `.zip` (exe + `assets/` + `public/` cùng cấp) |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `assets/` + `public/`) |
| macOS | `macos-latest` | Một file nén duy nhất `QCut-Studio-<version>-macos-<arch>.zip` (nhị phân + `assets/` + `public/`) |

- Mọi lần push/PR hoặc chạy tay đều upload artifact build.
- Khi push tag dạng `v*`, job `release` tạo GitHub Release và đính kèm toàn bộ gói của các nền tảng.
