# QCut Studio 1.0.7 (Rust)

Ứng dụng dựng video, phụ đề, dịch, lồng tiếng và xuất bản viết hoàn toàn bằng **Rust + egui/eframe**, hỗ trợ Windows, Linux và macOS (Apple Silicon & Intel x86_64). Quét phụ đề cứng dùng **RapidOCR + ONNX Runtime** native. Nhận dạng giọng nói dùng **Python + faster-whisper (CTranslate2)**: bộ cài đóng gói sẵn `python-build-standalone` và `faster-whisper` trong `tools/python/`, không còn `whisper-rs` / `whisper.cpp` / `ggml` / LLVM.

## Tính năng

- Nhận dạng lời thoại bằng **faster-whisper (CTranslate2)** qua worker Python `tools/whisper/whisper_worker.py`: CPU dùng `int8` (chạy trên mọi CPU, kể cả CPU đời cũ không có AVX2); GPU CUDA dùng `float16` và tự quay về CPU `int8` khi không có CUDA; bật/tắt VAD tích hợp của faster-whisper
- Model faster-whisper chuẩn: `tiny`, `base`, `small`, `medium`, `large-v3-turbo` (tải trong ứng dụng, lưu tại `<data_dir>/models/faster-whisper/<id>/`)
- Quét phụ đề cứng bằng **RapidOCR + ONNX Runtime** native, mặc định CPU-only, có thể chuyển sang GPU nếu có thư viện/phần cứng hỗ trợ
- Dịch phụ đề bằng AI theo bộ 10 prompt thể loại + prompt tùy chỉnh, có cửa sổ ngữ cảnh
- **QCut AI (đăng ký/đăng nhập + token):** tài khoản QCut AI ngay trong app (Cài đặt → Tài khoản & Token), nhận token miễn phí khi đăng ký, mua thêm token qua SePay/GPMPay/PayOS/TinoPay, xem mức sử dụng (% token), số token còn lại/đã dùng và giá token đầu vào/đầu ra. Tab Dịch có tùy chọn dùng **model AI của nền tảng** (app gọi proxy `/api/ai/chat/completions` của máy chủ; server chuyển tiếp sang API AI bên thứ ba và trừ token theo input/output) hoặc dùng nhà cung cấp AI riêng như trước
- **Chạy tự động từ đầu đến cuối:** nút "Tự động toàn bộ" trên header timeline lần lượt chạy Nhận dạng → Dịch → Lồng tiếng → Xuất video; thanh tiến trình hiển thị trên header timeline và trong cột trái, kèm nút ghim hành động chính theo tab ở cuối cột trái (ví dụ "Bắt đầu nhận dạng Whisper")
- **Dịch toàn bộ file SRT:** QCut Studio gửi toàn bộ file SRT (đủ số thứ tự + mốc thời gian) cùng prompt dịch, ghi chú ngữ cảnh cho AI đọc và dịch trong một lượt; chỉ tự chia nhỏ khi provider báo vượt context window. Không còn cấu hình Batch size / Temperature; có thể tùy chỉnh giới hạn ngữ cảnh đầu vào/đầu ra và xem mức sử dụng ngữ cảnh trong Cài đặt
- **Reasoning levels:** bật/tắt và tùy biến danh sách mức suy nghĩ (Level + API value) trong Cài đặt; tab Dịch có dropdown chọn mức suy nghĩ gửi tới provider
- **Kiểm tra cập nhật:** tự động kiểm tra máy chủ cập nhật khi khởi động, hiện hộp thoại căn giữa màn hình với nút Tải xuống / Cập nhật (tải, kiểm tra SHA-256 và mở bộ cài đặt)
- Quản lý phân đoạn, phụ đề, lồng tiếng (Piper), nhạc nền, overlay
- Thiết kế layer trên preview, timeline nhiều track
- **Cắt / xoá đoạn video ngay trên timeline:** track **Video** hiển thị từng clip (kèm filmstrip), bấm vào clip để chọn (bảng phải hiện "Clip video" với thời gian timeline/nguồn). Thao tác: `S` hoặc nút kéo (Scissors) cắt clip tại đầu phát; `Delete`/`Backspace` xoá clip đang chọn; nút **Xoá đầu→phát** / **Xoá phát→cuối** cắt bỏ phần đầu/cuối clip; **chuột phải clip** mở menu tại chỗ (cắt tại vị trí, xoá đoạn này, xoá từ đầu clip đến đây, xoá từ đây đến cuối clip, nhân bản clip); `Ctrl+D` nhân bản, `Ctrl+Z` hoàn tác. Mọi thao tác là **ripple** (dồn timeline, giữ đồng bộ phụ đề/lớp phủ/nhạc nền), preview + audio preview + xuất video dùng đúng các đoạn còn lại; Smart Render stream-copy tự động tắt khi video đã bị cắt/xoá đoạn
- **Engine xuất video (FFmpeg CLI + control plane `src/export/`):** dò năng lực phần cứng thật lúc chạy (encode thử từng encoder NVENC/QSV/AMF/VideoToolbox/VAAPI vào `null`, decode thử `-hwaccel` trên chính media nguồn), chọn encoder phần cứng khả dụng hoặc tự fallback CPU có ghi lý do; tuỳ chọn preset/profile/GOP/B-frame/số luồng CPU và 5 preset nhanh; báo fps/ETA/frame theo thời gian thực; `metrics` trong kết quả job (encoder, decoder, phần cứng/CPU, thời gian, avg fps, Smart Render, lý do fallback). Smart Render: stream-copy video khi không cần biến đổi hình ảnh, và **direct remux** copy luôn audio AAC khi không mix/đổi volume/nhạc/lồng tiếng (`directRemux=true`, `audioMode=copy`). Hỗ trợ thêm **AV1** (khi probe được `libsvtav1`/`libaom-av1` hoặc encoder AV1 phần cứng khả dụng) và **H.265 10-bit (main10, libx265 phần mềm)**; metrics job có thêm `resources` (CPU%/RAM/RSS thật trên Linux/Windows, RSS trên macOS, GPU/VRAM khi có `nvidia-smi`); **GPU compositor wgpu 0.19 + WGSL** (`src/export/gpu_compositor.rs`, parity GPU/CPU trong self-test/benchmark — chưa nối vào đường export mặc định). Chi tiết kiến trúc/giới hạn (chưa có GPU compositing wgpu, zero-copy native hay hybrid Smart Render theo đoạn): [`docs/export/`](docs/export/)
- Xuất video hoàn chỉnh bằng FFmpeg
- Giao diện sáng/tối; trên Windows/Linux dùng cửa sổ tùy biến không viền với nút điều khiển riêng, còn trên macOS dùng thanh tiêu đề trong suốt kiểu macOS bản địa gộp với header ứng dụng (traffic lights native, góc bo tròn, bóng đổ, không có thanh xám thứ hai hay khung vuông bao ngoài), cửa sổ mặc định 1280×800 vừa màn hình MacBook và đóng gói thành `QCut Studio.app` (mở từ Finder/Launchpad, không mở kèm Terminal)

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
  piper/                 # Piper TTS: Windows dùng piper.exe; Linux/macOS dùng wrapper
                         # `piper` (shell) + `piper_cli.py` gọi piper-tts trong tools/python/
  python/                # python-build-standalone + faster-whisper + piper-tts (bản install_only_stripped)
                         # Windows: tools/python/python.exe · Linux/macOS: tools/python/bin/python3
  whisper/
    whisper_worker.py    # worker Python nhận dạng giọng nói (faster-whisper)
  models/
    piper/               # giọng Piper tiếng Việt (.onnx + .onnx.json)
    rapidocr/            # model RapidOCR (.onnx) + từ điển (.txt)
```

Khi chạy từ repo (`cargo run`), các thư mục được tìm ở thư mục gốc dự án. Với bản cài đặt/portable, ứng dụng tự tìm cạnh file exe nên chạy được từ lối tắt hoặc thư mục làm việc bất kỳ. Trên macOS, bên trong `QCut Studio.app`, file thực thi và `libonnxruntime.dylib` nằm ở `Contents/MacOS/`, còn `assets/`, `public/`, `tools/`, `licenses/` nằm ở `Contents/Resources/`; dữ liệu người dùng được lưu tại `~/Library/Application Support/QCut Studio/data` (không ghi vào trong bundle `.app`).

> Mở ứng dụng không kèm cửa sổ terminal: Windows build với subsystem `windows` (mọi tiến trình con như FFmpeg/Python/Piper đều chạy ẩn console), macOS đóng gói dạng `QCut Studio.app` (mở bằng Finder/Launchpad/Installer), Linux chạy trực tiếp file nhị phân.

> `tools/python/` (Python + faster-whisper) được tạo trong bước đóng gói CI, không lưu trong git. Khi chạy dev từ repo chưa có `tools/python/`, ứng dụng có thể tải Python runtime + cài `faster-whisper` trong ứng dụng vào `<data_dir>/tools/python/`; bản cài đặt/portable luôn đi kèm sẵn `tools/python/`. Chỉ model Whisper mới được tải trong ứng dụng.

## Dữ liệu & công cụ

- **Đã tích hợp sẵn** trong bộ cài/bản portable: FFmpeg/FFprobe, Piper cùng giọng tiếng Việt, model RapidOCR + từ điển, worker `tools/whisper/whisper_worker.py`, Python runtime độc lập (`python-build-standalone`, CPython 3.12) kèm `faster-whisper`/`CTranslate2` (chỉ CPU/CTranslate2, không cài `torch`), cùng thư viện ONNX Runtime động chính thức bản CPU-only (Windows kèm VC++ runtime app-local; Linux/macOS kèm `.so`/`.dylib`). Bước đóng gói xóa `pip`, `setuptools`, `wheel`, `ensurepip`, `__pycache__`, `*.pyc`/`*.pyo` và các thư mục `tests` trong `site-packages` để giảm dung lượng bộ cài.
- **Piper đa nền tảng:** Windows dùng binary native `tools/piper/piper.exe` (bản Windows x64 lưu trong repo). Linux/macOS dùng gói `piper-tts==1.9.2` (wheel chính thức cho Linux x64, macOS arm64 và macOS x86_64) cài trong `tools/python/`, gọi qua wrapper `tools/piper/piper` + `tools/piper/piper_cli.py` với cùng giao diện dòng lệnh (`--model`, `--output_file`, `--length_scale`, text qua stdin) nên ứng dụng gọi Piper giống nhau trên mọi nền tảng. CI chạy thử tổng hợp giọng tiếng Việt thật trên cả Linux và macOS để xác nhận Piper hoạt động trước khi đóng gói.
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

## Đóng gói Windows (MSI / NSIS / Portable — Standard & Legacy GPU)

Workflow dùng `installer/windows.wxs` + `installer/build_msi.ps1` với **WiX Toolset v3** để tạo bộ cài MSI (ngôn ngữ en-US, cài theo người dùng) và `installer/build_nsis.ps1` + `installer/installer.nsi` (NSIS, tiếng Việt) cho **2 nhánh FFmpeg** từ cùng một binary Rust:

| Nhánh | FFmpeg bundled | Dành cho | File tải về |
| --- | --- | --- | --- |
| **Standard** (mặc định) | FFmpeg 6.1.1 static chuẩn, NVENC SDK 12.1+ (`av1_nvenc`, `hevc_nvenc`, `h264_nvenc`) | NVIDIA GTX 10/16 series, RTX 20/30/40/50; Intel Gen 11+ / Arc; AMD RX | `QCut-Studio-<version>-win64-setup.exe`, `QCut-Studio-<version>-win64-portable.zip`, `QCut-Studio-<version>-win64.msi` |
| **Legacy GPU** | FFmpeg 6.1.1 static tự biên dịch với `nv-codec-headers` nhánh `sdk/11.1` (NVENC API 11.1) | NVIDIA Kepler / Maxwell / Pascal, driver cũ từ nhánh R470+ (ví dụ Quadro K600, GTX 750 Ti, GTX 900/10 series dùng driver cũ); `h264_nvenc` mọi card hỗ trợ, `hevc_nvenc` trên Maxwell 2nd gen/Pascal | `QCut-Studio-<version>-win64-legacy-gpu-setup.exe`, `QCut-Studio-<version>-win64-legacy-gpu-portable.zip` |

> Nếu không chắc máy dùng bản nào: chọn **Standard** cho GPU đời mới; nếu app báo không có encoder phần cứng hoặc bạn dùng GPU NVIDIA đời cũ/driver R470–R5xx (ví dụ Quadro K600), chọn **Legacy GPU**. Cả hai bản đều tự fallback CPU `libx264/libx265` nếu không có GPU.

Bộ cài MSI Standard:

- Cài **theo từng người dùng** (không cần quyền quản trị viên) vào `%LOCALAPPDATA%\Programs\QCut Studio`, tạo lối tắt Desktop / Start Menu cho người dùng hiện tại, đăng ký mục Uninstall trong Windows và **giữ lại** dữ liệu người dùng trong `data\` khi gỡ cài đặt.
- Đặt `qcut-studio.exe`, thư viện ONNX Runtime động chính thức (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`, VC++ runtime app-local), `assets\`, `public\`, `licenses\` và `tools\` (Piper + giọng, RapidOCR + từ điển, FFmpeg/FFprobe, `python\` gồm python-build-standalone + faster-whisper, `whisper\whisper_worker.py`) **cùng cấp** trong thư mục cài đặt.
- Dùng chung `UpgradeCode` cố định và `MajorUpgrade` để nâng cấp sạch giữa các phiên bản (hỗ trợ cài đè cùng phiên bản).
- Bản portable `.zip` giữ nguyên cấu trúc thư mục trên và lưu dữ liệu trong `data\` cạnh exe.

Build thủ công trên Windows (sau khi đã chuẩn bị `dist\QCut-Studio` như trong workflow, gồm `tools\python\` + `tools\whisper\` và đã `cargo build --release`):

```powershell
# Cài WiX Toolset v3 nếu chưa có (cần candle.exe & light.exe):
choco install wixtoolset -y --no-progress

pwsh -NoProfile -File installer\build_msi.ps1 `
  -Version 1.0.7 `
  -StageDir "dist\QCut-Studio" `
  -IconFile "public\logo.ico" `
  -LicenseFile "LICENSE" `
  -Output "dist\QCut-Studio-1.0.7-win64.msi"
```

Script tự sinh `AppFiles.wxs` từ cây `dist\QCut-Studio` (mỗi thư mục một component với GUID ổn định theo đường dẫn), tạo file RTF cho trang giấy phép từ `LICENSE`, rồi gọi `candle` + `light` (extension `WixUIExtension`). Bộ cài dùng `WixUI_InstallDir` với `WIXUI_INSTALLDIR=INSTALLDIR` để người dùng có thể đổi thư mục cài đặt.

Bộ runtime tools (`tools/piper/`, `tools/models/`, `tools/whisper/`) được lưu trực tiếp trong repo và CI sao chép vào gói build; FFmpeg/FFprobe **Standard** được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/`. FFmpeg/FFprobe **Legacy GPU** được job `ffmpeg_legacy` (workflow tái sử dụng `.github/workflows/build-ffmpeg.yml`) tự biên dịch static từ FFmpeg `6.1.1` + `nv-codec-headers` nhánh `sdk/11.1` trên MSYS2 MINGW64, cache theo `hashFiles('.github/ffmpeg-legacy-version.txt')` (phiên bản FFmpeg + nhánh SDK + revision recipe) và upload artifact `ffmpeg-legacy-win64`; job Windows chỉ thay `tools\ffmpeg\ffmpeg.exe`/`ffprobe.exe` để tạo gói Legacy. Python runtime được CI tải từ `astral-sh/python-build-standalone` (CPython 3.12, bản `install_only_stripped`) giải nén vào `tools/python/`, sau đó chạy `<python> -m pip install --no-cache-dir faster-whisper` (không cài `torch`) và tối ưu dung lượng trước khi đóng gói. ONNX Runtime là thư viện động chính thức của Microsoft (`v1.23.2`, bản CPU-only cho Windows x64/Linux x64/macOS arm64 và macOS x86_64, có kiểm tra SHA256) được CI tải và đặt cạnh file thực thi; không còn liên kết tĩnh hay biên dịch ONNX Runtime từ mã nguồn.

## Máy chủ cập nhật (Next.js + Vercel)

Thư mục [`update-server/`](update-server/) chứa máy chủ Next.js để phát hành cập nhật:

- `GET /api/latest` trả về phiên bản mới nhất, mô tả thay đổi, URL tải xuống, tên file, SHA-256 tùy chọn.
- Trang `/admin` (đăng nhập bằng biến môi trường `ADMIN_USERNAME` / `ADMIN_PASSWORD`, không lưu mật khẩu trong mã nguồn) cho phép upload file cài đặt lên Vercel Blob hoặc dán URL tải xuống, rồi phát hành bản mới.

Xem chi tiết cài đặt, biến môi trường và lệnh deploy tại [`update-server/README.md`](update-server/README.md). Trong ứng dụng, địa chỉ máy chủ kiểm tra cập nhật có thể đổi ở **Cài đặt → Giao diện → URL máy chủ cập nhật**, hoặc build với biến `QCUT_UPDATE_URL`.

## CI / GitHub Actions

Workflow `.github/workflows/build.yml` tự động build đa nền tảng:

| Nền tảng | Runner | Đóng gói |
| --- | --- | --- |
| Windows x64 — **Standard** | `windows-latest` (MSVC) + job `ffmpeg_legacy` | Bộ cài NSIS `QCut-Studio-<version>-win64-setup.exe` + MSI `QCut-Studio-<version>-win64.msi` (WiX v3, cài theo người dùng vào `%LOCALAPPDATA%\Programs\QCut Studio`) + portable `QCut-Studio-<version>-win64-portable.zip`; FFmpeg 6.1.1 static chuẩn (NVENC SDK 12.1+); đầy đủ exe + ONNX Runtime động CPU-only (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`) + VC++ runtime + `assets/` + `public/` + `licenses/` + `tools/` (Piper, RapidOCR, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper, `whisper/whisper_worker.py`) |
| Windows x64 — **Legacy GPU** | dùng chung job Windows ở trên (cùng binary Rust) | Bộ cài NSIS `QCut-Studio-<version>-win64-legacy-gpu-setup.exe` + portable `QCut-Studio-<version>-win64-legacy-gpu-portable.zip`; chỉ khác `tools/ffmpeg/` là FFmpeg 6.1.1 static build với `nv-codec-headers` `sdk/11.1` (NVENC API 11.1, cho driver R470+/Kepler/Maxwell/Pascal); có self-test riêng trên gói Legacy |
| Linux x64 | `ubuntu-latest` | Một file nén duy nhất `QCut-Studio-<version>-linux-x64.tar.gz` (nhị phân + `libonnxruntime.so` + `libonnxruntime_providers_shared.so` + `assets/` + `public/` + `licenses/` + `tools/` gồm model Piper/RapidOCR, Piper wrapper + `piper-tts` trong `python/`, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper và `whisper/whisper_worker.py`) |
| macOS arm64 | `macos-latest` | `QCut Studio.app` đóng gói trong 4 định dạng: `QCut-Studio-<version>-macos-arm64.dmg` (kéo thả vào Applications), bộ cài `QCut-Studio-<version>-macos-arm64.pkg`, bộ gỡ cài đặt `QCut-Studio-<version>-macos-arm64-uninstall.pkg` và bản portable `QCut-Studio-<version>-macos-arm64.zip`; bên trong gồm nhị phân + `libonnxruntime.dylib` (trong `Contents/MacOS`) và `assets/`, `public/`, `licenses/`, `tools/` (Piper wrapper + `piper-tts`, model Piper/RapidOCR, FFmpeg/FFprobe, `python/` gồm python-build-standalone + faster-whisper, `whisper/whisper_worker.py`) trong `Contents/Resources`; ONNX Runtime 1.23.2 chính thức cho macOS arm64 |
| macOS x86_64 (Intel) | `macos-15-intel` | Cùng 4 định dạng như bản macOS arm64 (`QCut-Studio-<version>-macos-x86_64.dmg/.pkg/-uninstall.pkg/.zip`), dùng `libonnxruntime.dylib`, FFmpeg/FFprobe `darwin-x64`, Python `x86_64-apple-darwin`, `onnxruntime==1.23.2` và `piper-tts==1.9.2` cho macOS x86_64; ONNX Runtime 1.23.2 là bản chính thức cuối cùng còn hỗ trợ macOS x86_64 |

- CI build ngay khi push (không còn job test chặn build). Có thể chạy `cargo test --locked` thủ công khi phát triển.
- **Self-test chức năng trên gói thật:** sau khi stage `tools/` (FFmpeg, Piper + `piper-tts`, Python + faster-whisper, ONNX Runtime + RapidOCR, model giọng), CI chạy `qcut-studio --self-test` trên chính gói staged của từng nền tảng (macOS chạy trên `QCut Studio.app` đã ký, trước khi tạo DMG/PKG/ZIP). Self-test không mở cửa sổ, kiểm tra: database/project (lưu, nhân bản, xóa, version, settings + mã hóa API key), xuất SRT (gốc/dịch fallback/song ngữ), FFmpeg encode + FFprobe, dò năng lực phần cứng thật + Smart Render stream-copy (+ hardware encode nếu máy có encoder đã probe thành công, nếu không thì bỏ qua không tính fail), Piper TTS tổng hợp giọng tiếng Việt thật, Python + faster-whisper + protocol worker Whisper, ONNX Runtime + model RapidOCR + chạy OCR thật, raster SVG font, và **render xuất MP4 đầy đủ** (burn-in phụ đề + audio). Chỉ khi tất cả check pass thì artifact mới được tạo/upload.
- Có thể chạy lại self-test thủ công trên bản đã cài: `qcut-studio --self-test report.json` (Windows: `Start-Process .\qcut-studio.exe -ArgumentList '--self-test','report.json' -Wait -PassThru`; macOS: `"/Applications/QCut Studio.app/Contents/MacOS/qcut-studio" --self-test report.json`).
- **Benchmark xuất video tái lập:** `qcut-studio --benchmark report.json` (tuỳ chọn biến môi trường `QCUT_BENCH_WIDTH/HEIGHT/FPS/SECONDS`) chạy các scenario export thật (Smart Render, H.264 auto vs giới hạn 2 luồng, veryfast, H.265, stream-copy + trộn audio, hardware nếu probe được) và ghi metrics thật; xem [`docs/export/BENCHMARK.md`](docs/export/BENCHMARK.md). Có thể chạy trên GitHub Actions qua workflow thủ công **Export Benchmark** (`.github/workflows/benchmark.yml`, `gh workflow run benchmark.yml`).
- Job `ffmpeg_legacy` dùng `.github/workflows/build-ffmpeg.yml` (có thể chạy tay để làm nóng cache) và `actions/cache` khóa theo `hashFiles('.github/ffmpeg-legacy-version.txt')`; các job Linux/macOS không phụ thuộc job này.
- Mọi lần push/PR hoặc chạy tay đều upload artifact build (Windows artifact `QCut-Studio-<version>-win64` gồm cả Standard và Legacy GPU).
- Khi push tag dạng `v*`, chạy tay với `release=true`, hoặc push lên `main` khi cờ `RELEASE_ON_PUSH` trong `env` của workflow là `"true"` (hiện đang bật), job `release` tạo/cập nhật GitHub Release theo tag `v<version>` trong `Cargo.toml` và đính kèm gói của các nền tảng build thành công. Release chỉ yêu cầu Windows + Linux thành công; macOS arm64 bị huỷ do thiếu runner giờ cao điểm không chặn release (có thể bổ sung sau bằng cách chạy lại/tag, `gh release upload --clobber`).
- Phiên bản hiện tại: **1.0.7** (bật cờ release cho bản push này).
- Không còn bước cài LLVM/CMake/clang-cl hay đóng gói `whisper.dll`/`ggml*.dll`/model VAD Silero. Model Whisper (faster-whisper) được tải trong ứng dụng vào `<data_dir>/models/faster-whisper/`.
- Piper trên Linux/macOS được cài bằng `pip install piper-tts==1.9.2` vào `tools/python/` (wheel chính thức cho Linux x64 / macOS arm64 / macOS x86_64) và gọi qua wrapper `tools/piper/piper`; CI kiểm tra tổng hợp giọng tiếng Việt thật bằng chính wrapper này trên cả Linux và macOS. Bản Windows vẫn dùng `tools/piper/piper.exe` trong repo.

### Gói cài đặt & gỡ cài đặt macOS

Script `installer/macos/package.sh` (chạy trong CI trên runner macOS) dựng `QCut Studio.app`, sinh icon `.icns` từ `public/logo.png` theo đúng lưới icon macOS (`installer/macos/make_icon.swift`: bo góc + lề trong suốt chuẩn 824/1024 nên icon Dock không bị to hơn app khác), ký ad-hoc (`codesign --sign -`) và tạo:

- **DMG**: `QCut-Studio-<version>-macos-<arch>.dmg` chứa `QCut Studio.app` + lối tắt `Applications` (kéo thả để cài).
- **PKG cài đặt**: `QCut-Studio-<version>-macos-<arch>.pkg` — cài `QCut Studio.app` vào `/Applications`, script `postinstall` xóa cờ quarantine để ứng dụng mở được ngay.
- **PKG gỡ cài đặt**: `QCut-Studio-<version>-macos-<arch>-uninstall.pkg` — xóa `/Applications/QCut Studio.app`, cache/log và receipt của gói; **giữ lại** dữ liệu dự án trong `~/Library/Application Support/QCut Studio/` (giống bộ gỡ MSI trên Windows giữ `data\`). Muốn xóa sạch dữ liệu, xóa thủ công thư mục đó sau khi gỡ.
- **ZIP portable**: `QCut-Studio-<version>-macos-<arch>.zip` chứa `QCut Studio.app`.

Vì bản build không có Developer ID (chưa notarize), khi tải qua trình duyệt macOS có thể cảnh báo "unidentified developer": bấm chuột phải → **Open** (hoặc `xattr -dr com.apple.quarantine "/Applications/QCut Studio.app"`). Ứng dụng cũng tự xóa cờ quarantine của bundle khi khởi động để các công cụ đi kèm (Python, FFmpeg, Piper) chạy được. Ứng dụng được mở dưới dạng `.app` qua Finder/Launchpad/Installer nên **không mở kèm cửa sổ Terminal**.
