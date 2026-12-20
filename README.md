# QCut Studio 1.0.0 (Rust)

Ứng dụng dựng video, phụ đề, dịch, lồng tiếng và xuất bản viết hoàn toàn bằng **Rust + egui/eframe**, hỗ trợ Windows, Linux và macOS (Apple Silicon & Intel x86_64). Quét phụ đề cứng dùng **RapidOCR + ONNX Runtime** native. Nhận dạng giọng nói dùng **Python + faster-whisper (CTranslate2)**: bộ cài đóng gói sẵn `python-build-standalone` và `faster-whisper` trong `tools/python/`, không còn `whisper-rs` / `whisper.cpp` / `ggml` / LLVM.

## Tính năng

- Nhận dạng lời thoại bằng **faster-whisper (CTranslate2)** qua worker Python `tools/whisper/whisper_worker.py`: CPU dùng `int8` (chạy trên mọi CPU, kể cả CPU đời cũ không có AVX2); GPU CUDA dùng `float16` và tự quay về CPU `int8` khi không có CUDA; bật/tắt VAD tích hợp của faster-whisper
- Model faster-whisper chuẩn: `tiny`, `base`, `small`, `medium`, `large-v3-turbo` (tải trong ứng dụng, lưu tại `<data_dir>/models/faster-whisper/<id>/`)
- Quét phụ đề cứng bằng **RapidOCR + ONNX Runtime** native, mặc định CPU-only, có thể chuyển sang GPU nếu có thư viện/phần cứng hỗ trợ
- Dịch phụ đề bằng AI theo bộ 10 prompt thể loại + prompt tùy chỉnh, có cửa sổ ngữ cảnh
- **Ngữ cảnh dịch AI thông minh:** tùy chỉnh giới hạn ngữ cảnh đầu vào/đầu ra trong Cài đặt, tự động nén bộ nhớ ngữ cảnh khi đầy, chia nhỏ lô theo ngân sách token và hiển thị mức sử dụng ngữ cảnh
- **Reasoning levels:** bật/tắt và tùy biến danh sách mức suy nghĩ (Level + API value) trong Cài đặt; tab Dịch có dropdown chọn mức suy nghĩ gửi tới provider
- **Kiểm tra cập nhật:** tự động kiểm tra máy chủ cập nhật khi khởi động, hiện hộp thoại căn giữa màn hình với nút Tải xuống / Cập nhật (tải, kiểm tra SHA-256 và mở bộ cài đặt)
- Quản lý phân đoạn, phụ đề, lồng tiếng (Piper), nhạc nền, overlay
- Thiết kế layer trên preview, timeline nhiều track
- Xuất video hoàn chỉnh bằng FFmpeg
- Giao diện sáng/tối, cửa sổ tùy biến không viền

## Yêu cầu build

- [Rust](https://rustup.rs/) **stable >= 1.92** (do `rapidocr-core`/`ort-sys` yêu cầu). Trên Windows nên dùng toolchain MSVC (`x86_64-pc-windows-msvc`).
- Không cần CMake, LLVM/libclang, Python hệ thống hay biên dịch whisper.cpp. Python + faster-whisper được CI tải và đóng gói sẵn vào `tools/python/`.
- Trên Linux cần các thư viện hệ thống (X11/Wayland/OpenGL/ALSA/fontconfig) — xem bước cài đặt trong `.github/workflows/build.yml`.

```powershell
cargo build --release
```

File exe nằm tại `target\release\qcut-studio.exe`.

- Bản Windows được build với subsystem `windows`: **không mở cửa sổ console/PowerShell** khi chạy.
- Icon và thông tin phiên bản được nhúng vào exe qua `build.rs` (`public/logo.ico`).
- Ứng dụng cũng đặt icon cửa sổ/taskbar từ `public/logo.png`.
- ONNX Runtime được **nạp động lúc chạy** (`ort` dùng feature `load-dynamic`), không liên kết tĩnh và không biên dịch ONNX Runtime từ mã nguồn. Bước build không cần tải hay liên kết ONNX Runtime; thư viện động chính thức của Microsoft được CI đóng gói cạnh file thực thi.
- Mặc định dùng gói **CPU-only chính thức ONNX Runtime v1.23.2** để tương thích mọi phần cứng, kể cả CPU đời cũ thiếu AVX2/BMI2/FMA (như Xeon E3-1220 V2 Ivy Bridge) và VM không GPU. Đây là bản ONNX Runtime cuối cùng còn phát hành gói chính thức cho macOS Intel x86_64 (các bản 1.24+ chỉ còn macOS arm64). Giao diện vẫn cho chọn CPU / Tự động / GPU (CUDA, DirectML, CoreML, ROCm, TensorRT); nếu thiếu thư viện GPU hoặc EP không khả dụng, ứng dụng tự quay về CPU thay vì lỗi.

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
assets/                  # font Be Vietnam Pro
public/                  # logo, nhạc mẫu (public/music)
licenses/                # giấy phép ONNX Runtime / VC++ runtime
tools/
  ffmpeg/                # ffmpeg, ffprobe (bản static)
  piper/                 # Piper TTS
  python/                # python-build-standalone + faster-whisper (bản install_only_stripped)
                         # Windows: tools/python/python.exe · Linux/macOS: tools/python/bin/python3
  whisper/
    whisper_worker.py    # worker Python nhận dạng giọng nói (faster-whisper)
  models/
    piper/               # giọng Piper tiếng Việt (.onnx + .onnx.json)
    rapidocr/            # model RapidOCR (.onnx) + từ điển (.txt)
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ.

> `tools/python/` (Python + faster-whisper) được tạo trong bước đóng gói CI, không lưu trong git. Khi chạy dev từ repo chưa có `tools/python/`, ứng dụng có thể tải Python runtime + cài `faster-whisper` trong ứng dụng vào `<data_dir>/tools/python/`; bản cài đặt/portable luôn đi kèm sẵn `tools/python/`. Chỉ model Whisper mới được tải trong ứng dụng.

## Dữ liệu & công cụ

- **Đã tích hợp sẵn** trong bộ cài/bản portable: FFmpeg/FFprobe, Piper cùng giọng tiếng Việt, model RapidOCR + từ điển, worker `tools/whisper/whisper_worker.py`, Python runtime độc lập (`python-build-standalone`, CPython 3.12) kèm `faster-whisper`/`CTranslate2` (chỉ CPU/CTranslate2, không cài `torch`), cùng thư viện ONNX Runtime động chính thức bản CPU-only (Windows kèm VC++ runtime app-local; Linux/macOS kèm `.so`/`.dylib`). Bước đóng gói xóa `pip`, `setuptools`, `wheel`, `ensurepip`, `__pycache__`, `*.pyc`/`*.pyo` và các thư mục `tests` trong `site-packages` để giảm dung lượng bộ cài.
- **Chỉ model Whisper (faster-whisper)** được tải trong ứng dụng (mục Cài đặt → Model Whisper) và lưu ở `<dữ liệu>/models/faster-whisper/<id>/` (gồm `config.json`, `model.bin`, tokenizer/vocabulary). Các model có sẵn: `tiny`, `base`, `small`, `medium`, `large-v3-turbo` (tải từ repo Hugging Face faster-whisper tương ứng).
- **Nhận dạng lời thoại** chạy worker Python ngoài (`tools/whisper/whisper_worker.py`) dùng `faster_whisper.WhisperModel`: CPU `device="cpu", compute_type="int8"`; GPU `device="cuda", compute_type="float16"` (tự fallback CPU `int8` khi không có CUDA); hỗ trợ bật/tắt VAD tích hợp (`vad_filter=True/False`). Audio được giải mã bằng FFmpeg sang 16 kHz mono float32 và truyền qua stdin; worker xuất sự kiện JSON từng dòng (`lang`, `prog`, `seg`, `done`, `err`) để UI cập nhật `%` và phụ đề theo thời gian thực.
- **Cài lại / sửa lỗi môi trường Whisper:** mục Cài đặt → Model Whisper hiển thị trạng thái môi trường Python + faster-whisper và có nút **Cài lại / Sửa lỗi môi trường Whisper** (cài bản dự phòng vào `<dữ liệu>/tools/python/`) để khôi phục khi bản đóng gói bị thiếu/hỏng hoặc khi chạy dev.
- **Quét phụ đề cứng** dùng RapidOCR 0.3 + ONNX Runtime động; hỗ trợ zh/ja (ch), en, ko, vi/fr/de/es (latin), lấy mẫu khung hình qua FFmpeg. Mặc định chạy CPU-only; có thể chọn thiết bị OCR theo dự án hoặc mặc định toàn cục (xem mục bên dưới).
- **Chọn thiết bị OCR / ONNX Runtime động:**
  - Mặc định `CPU` dùng thư viện chính thức CPU-only đặt cạnh file thực thi: Windows `onnxruntime.dll`, Linux `libonnxruntime.so`, macOS `libonnxruntime.dylib`. Có thể ghi đè bằng `QCUT_ORT_LIB` hoặc `ORT_DYLIB_PATH` (đường dẫn tới file thư viện).
  - Trong tab Nhận dạng → RapidOCR có mục **Thiết bị OCR** theo từng dự án (`Theo cài đặt chung`, `CPU`, `Tự động`, `GPU`, `CUDA`, `DirectML`, `CoreML`, `ROCm`, `TensorRT`); mục **Cài đặt → Công cụ & thư mục → Thiết bị OCR mặc định** đặt giá trị toàn cục.
  - `CPU`: luôn dùng CPU. `auto`: thử các GPU execution provider có sẵn trong thư viện đang nạp, nếu không có thì CPU. `gpu`: ưu tiên GPU theo thứ tự nền tảng (macOS: CoreML; Windows: CUDA → DirectML; Linux: CUDA → ROCm) rồi tự quay về CPU nếu thư viện không hỗ trợ, thiếu driver/phần cứng hoặc khởi tạo session thất bại. Chỉ định tên EP (`cuda`, `directml`/`dml`, `coreml`/`metal`, `rocm`, `tensorrt`/`trt`) để ép một EP cụ thể, vẫn tự fallback CPU khi không khả dụng.
  - Muốn thử GPU: đặt thư viện ONNX Runtime GPU tương thích vào thư mục `onnxruntime-gpu/` cạnh file thực thi (có thể để file trực tiếp hoặc trong `onnxruntime-gpu/lib/`), hoặc chỉ định `QCUT_ORT_GPU_DIR` (thư mục) / `QCUT_ORT_GPU_LIB` (file thư viện). Runtime GPU tương thích có thể tải từ gói official `gpu_cuda12`/`gpu_cuda13` của Microsoft (Windows/Linux) hoặc gói DirectML/CoreML phù hợp; bản CPU-only mặc định không chứa GPU EP nên khi chọn GPU sẽ tự dùng CPU.
  - Nếu có thư viện GPU, ứng dụng nạp nó trước để một tiến trình có thể chuyển CPU/GPU theo từng job; nếu nạp thất bại sẽ thử thư viện CPU. ONNX Runtime chỉ cho phép một thư viện được nạp trong mỗi tiến trình nên không thể đổi sang thư viện khác giữa chừng nếu chưa khởi động lại ứng dụng.
  - Khi chạy trong repo (`cargo run`), đặt `QCUT_ORT_LIB` trỏ tới thư viện động đã tải (ví dụ file trong `.tmp/ort-official/.../lib/`) hoặc chép thư viện cạnh exe.
- Vị trí dữ liệu người dùng (SQLite, project, asset, model Whisper, log...):
  - Bản cài đặt Windows mặc định (`%LOCALAPPDATA%\Programs\QCut Studio`): thư mục `data\` cạnh file exe.
  - Nếu cài vào thư mục chỉ đọc (ví dụ `C:\Program Files`): `%LOCALAPPDATA%\QCut Studio\data`.
  - Bản portable/chạy từ repo: thư mục `data/` cạnh file exe (hoặc thư mục gốc dự án) nếu ghi được.
  - Có thể ghi đè bằng biến môi trường `STUDIO_DATA_DIR`.
- Thư viện nhạc mẫu lấy từ `public/music` cạnh file exe (hoặc `LIBRARY_DIR`).
- Có thể ghi đè thư mục công cụ bằng `TOOLS_DIR`; từng công cụ (Whisper model, Piper, FFmpeg, FFprobe) có thể đổi trong Cài đặt.
- Nhà cung cấp AI (OpenAI/Anthropic/Gemini/Ollama...) cấu hình trong Cài đặt → Nhà cung cấp AI.

## Đóng gói Windows (MSI)

Workflow dùng `installer/windows.wxs` + `installer/build_msi.ps1` với **WiX Toolset v3** để tạo bộ cài MSI (ngôn ngữ en-US, cài theo người dùng). Bộ cài MSI:

- Cài **theo từng người dùng** (không cần quyền quản trị viên) vào `%LOCALAPPDATA%\Programs\QCut Studio`, tạo lối tắt Desktop / Start Menu cho người dùng hiện tại, đăng ký mục Uninstall trong Windows và **giữ lại** dữ liệu người dùng trong `data\` khi gỡ cài đặt.
- Đặt `qcut-studio.exe`, thư viện ONNX Runtime động chính thức (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`, VC++ runtime app-local), `assets\`, `public\`, `licenses\` và `tools\` (Piper + giọng, RapidOCR + từ điển, FFmpeg/FFprobe, `python\` gồm python-build-standalone + faster-whisper, `whisper\whisper_worker.py`) **cùng cấp** trong thư mục cài đặt.
- Dùng chung `UpgradeCode` cố định và `MajorUpgrade` để nâng cấp sạch giữa các phiên bản (hỗ trợ cài đè cùng phiên bản).
- Bản portable `.zip` giữ nguyên cấu trúc thư mục trên và lưu dữ liệu trong `data\` cạnh exe.

Build thủ công trên Windows (sau khi đã chuẩn bị `dist\QCut-Studio` như trong workflow, gồm `tools\python\` + `tools\whisper\` và đã `cargo build --release`):

```powershell
# Cài WiX Toolset v3 nếu chưa có (cần candle.exe & light.exe):
choco install wixtoolset -y --no-progress

pwsh -NoProfile -File installer\build_msi.ps1 `
  -Version 1.0.0 `
  -StageDir "dist\QCut-Studio" `
  -IconFile "public\logo.ico" `
  -LicenseFile "LICENSE" `
  -Output "dist\QCut-Studio-1.0.0-win-x64.msi"
```

Script tự sinh `AppFiles.wxs` từ cây `dist\QCut-Studio` (mỗi thư mục một component với GUID ổn định theo đường dẫn), tạo file RTF cho trang giấy phép từ `LICENSE`, rồi gọi `candle` + `light` (extension `WixUIExtension`). Bộ cài dùng `WixUI_InstallDir` với `WIXUI_INSTALLDIR=INSTALLDIR` để người dùng có thể đổi thư mục cài đặt.

Bộ runtime tools (`tools/piper/`, `tools/models/`, `tools/whisper/`) được lưu trực tiếp trong repo và CI sao chép vào gói build; FFmpeg/FFprobe static được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/`. Python runtime được CI tải từ `astral-sh/python-build-standalone` (CPython 3.12, bản `install_only_stripped`) giải nén vào `tools/python/`, sau đó chạy `<python> -m pip install --no-cache-dir faster-whisper` (không cài `torch`) và tối ưu dung lượng trước khi đóng gói. ONNX Runtime là thư viện động chính thức của Microsoft (`v1.23.2`, bản CPU-only cho Windows x64/Linux x64/macOS arm64 và macOS x86_64, có kiểm tra SHA256) được CI tải và đặt cạnh file thực thi; không còn liên kết tĩnh hay biên dịch ONNX Runtime từ mã nguồn.

## Máy chủ cập nhật (Next.js + Vercel)

Thư mục [`update-server/`](update-server/) chứa máy chủ Next.js để phát hành cập nhật:

- `GET /api/latest` trả về phiên bản mới nhất, mô tả thay đổi, URL tải xuống, tên file, SHA-256 tùy chọn.
- Trang `/admin` (đăng nhập bằng biến môi trường `ADMIN_USERNAME` / `ADMIN_PASSWORD`, không lưu mật khẩu trong mã nguồn) cho phép upload file cài đặt lên Vercel Blob hoặc dán URL tải xuống, rồi phát hành bản mới.

Xem chi tiết cài đặt, biến môi trường và lệnh deploy tại [`update-server/README.md`](update-server/README.md). Trong ứng dụng, địa chỉ máy chủ kiểm tra cập nhật có thể đổi ở **Cài đặt → Giao diện → URL máy chủ cập nhật**, hoặc build với biến `QCUT_UPDATE_URL`.

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 | `windows-latest` (MSVC) | Bộ cài MSI `QCut-Studio-<version>-win-x64.msi` (WiX v3, cài theo người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio`) + bản portable `.zip`; đầy đủ exe + ONNX Runtime động CPU-only (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`) + VC++ runtime + `assets/` + `public/` + `licenses/` + `tools/` (Piper, RapidOCR, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper, `whisper/whisper_worker.py`) |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `libonnxruntime.so` + `libonnxruntime_providers_shared.so` + `assets/` + `public/` + `licenses/` + `tools/` gồm model Piper/RapidOCR, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper và `whisper/whisper_worker.py`) |
| macOS arm64 | `macos-latest` | Một file nén duy nhất `QCut-Studio-<version>-macos-arm64.zip` (nhị phân + `libonnxruntime.dylib` + `assets/` + `public/` + `licenses/` + `tools/` gồm model Piper/RapidOCR, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper và `whisper/whisper_worker.py`; ONNX Runtime 1.23.2 chính thức cho macOS arm64) |
| macOS x86_64 (Intel) | `macos-15-intel` | Một file nén duy nhất `QCut-Studio-<version>-macos-x86_64.zip` (cấu trúc giống bản macOS arm64, dùng `libonnxruntime.dylib`, FFmpeg/FFprobe `darwin-x64`, Python `x86_64-apple-darwin` và `onnxruntime==1.23.2` cho faster-whisper; ONNX Runtime 1.23.2 là bản chính thức cuối cùng còn hỗ trợ macOS x86_64) |

- Mọi lần push/PR hoặc chạy tay đều upload artifact build.
- Khi push tag dạng `v*`, job `release` tạo GitHub Release và đính kèm toàn bộ gói của các nền tảng.
- Không còn bước cài LLVM/CMake/clang-cl hay đóng gói `whisper.dll`/`ggml*.dll`/model VAD Silero. Model Whisper (faster-whisper) được tải trong ứng dụng vào `<data_dir>/models/faster-whisper/`.
- Bộ Piper binary đóng gói sẵn trong repo là bản Windows x64 (`tools/piper/piper.exe`). Trên Linux/macOS, bản build kèm sẵn model Piper/RapidOCR; Piper có thể dùng binary cài trên hệ thống (`PATH` hoặc cấu hình trong Cài đặt).
