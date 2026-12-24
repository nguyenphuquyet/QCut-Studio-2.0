# HARDWARE COMPATIBILITY — QCut Studio 1.0.7

> **Trạng thái xác minh:** Môi trường phát triển hiện tại không có GPU/NVENC/QSV/AMF/VideoToolbox/VAAPI để test vật lý và không có Rust/FFmpeg cục bộ. Vì vậy **mọi thiết bị trong bảng dưới đây đều được đánh dấu "Chưa test vật lý"**. Những gì đã được triển khai là **cơ chế dò runtime thật** và fallback; không có tuyên bố "đã chạy được" cho bất kỳ GPU cụ thể nào.

## 0. Chọn bản cài đặt Windows: Standard vs Legacy GPU

| Dòng GPU / tình huống | Bản cài đặt nên dùng | FFmpeg bundled / NVENC SDK | Encoder phần cứng khả dụng | File tải về |
| --- | --- | --- | --- | --- |
| NVIDIA RTX 20/30/40/50, GTX 16 series, GTX 10 series dùng driver mới | **Standard** | FFmpeg 6.1.1 static chuẩn, NVENC SDK 12.1+ | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` (tùy GPU) | `QCut-Studio-<version>-win64-setup.exe` / `-win64-portable.zip` |
| NVIDIA GTX 10/16, RTX, Intel Gen 11+/Arc, AMD RX | **Standard** | FFmpeg 6.1.1 static chuẩn | `h264_nvenc`/`hevc_nvenc`/`av1_nvenc` hoặc QSV/AMF tùy máy | như trên |
| NVIDIA Kepler (Quadro K600/K2000, GTX 750 Ti), Maxwell, Pascal với driver cũ R470+ | **Legacy GPU** | FFmpeg 6.1.1 static tự build + `nv-codec-headers` `sdk/11.1` (NVENC API 11.1) | `h264_nvenc` (Kepler/Maxwell/Pascal); `hevc_nvenc` chỉ trên Maxwell 2nd gen/Pascal (Kepler không có HEVC encode) | `QCut-Studio-<version>-win64-legacy-gpu-setup.exe` / `-win64-legacy-gpu-portable.zip` |
| Không có GPU NVIDIA / GPU không hỗ trợ NVENC / driver quá cũ | Bản nào cũng được | — | Không có encoder phần cứng → tự fallback CPU `libx264`/`libx265` | — |
| macOS / Linux | Bản macOS/Linux tương ứng | FFmpeg static theo nền tảng (VideoToolbox/VAAPI/software tùy bản build) | Xem probe thực tế trong app | artifact theo nền tảng |

Kiểm chứng vật lý trên máy phát triển (NVIDIA Quadro K600, driver 472.12 — NVENC API 11.1, Xeon E3-1220 V2, Windows 11):
- FFmpeg 6.1.1 chuẩn (Standard): probe `h264_nvenc`/`hevc_nvenc`/`av1_nvenc` **thất bại** (`Required: 12.1 Found: 11.1`) → app tự fallback CPU; decode phần cứng `d3d11va`/`cuda`/`dxva2` **hoạt động** (benchmark `h264_hw_decode_optional`: `decoder=d3d11va`, `encoder=libx264`, xuất MP4 thành công).
- FFmpeg build với NVENC SDK 11.1 (nhánh Legacy GPU; kiểm chứng bằng FFmpeg 5.1.2 + cùng bộ header sdk/11.1): `h264_nvenc` **encode thật thành công** — benchmark `h264_hardware_optional` và `h264_hw_decode_optional` đều cho `encoder=h264_nvenc`, `encoderHardware=true`, `decoder=cuda`, ~31–34 fps ở 640×360/25fps; `hevc_nvenc` thất bại do Kepler không hỗ trợ HEVC encode (đúng phần cứng). Khi encode NVENC + decode phần cứng, engine ưu tiên `cuda` thay vì `d3d11va` để tránh lỗi tương tác D3D11VA→NVENC trên driver cũ (`CreateInputBuffer failed: invalid param (8)`).
- Workflow `build-ffmpeg.yml` build FFmpeg 6.1.1 + `nv-codec-headers` `sdk/11.1` (configure của FFmpeg 6.1.1 chấp nhận dải `ffnvcodec >= 11.1.5.3, < 12.0`).
- **GPU compositor (wgpu 0.19 + WGSL):** chạy thật trên Quadro K600 qua **Vulkan**, `deviceType=discrete-gpu`, `hardware=true`; parity GPU vs CPU `maxDiff=1, avgDiff=0.02` (64×48, xoay 27°, lật, opacity 0.65, brightness/contrast/saturation). Self-test `gpu_compositor_parity` pass; benchmark in `gpuCompositor`.
- **GPU compositor pipeline end-to-end (`gpuCompositor=true`):** self-test `gpu_compositor_pipeline` pass trên Quadro K600 — FFmpeg decode → hàng đợi 4 frame → wgpu compose video nền + phụ đề raster (resvg) → hàng đợi 4 frame → FFmpeg encode `libx264` + audio gốc, file 1.00s có đủ video+audio. Self-test `gpu_compositor_timeline_clips` pass với timeline cắt 2 clip (0→0.36s, 0.56→1.00s → 0.80s, video+audio). Benchmark `gpu_compositor_pipeline` (640×360, 25fps, 0.8s) cho `status=ok`, `metrics.compositor=wgpu`, `gpuAdapter.adapter=Quadro K600`, `encoder=libx264`. Đây vẫn là Level 3/4 (frame qua pipe CPU, không zero-copy); cấu hình ngoài phạm vi v1 (nhiều video layer, glass/overlay, nhạc/lồng tiếng, AV1/10-bit, FPS đổi, không có adapter) tự fallback filter CPU và ghi `gpuCompositorFallback`. Timeline đã cắt EDL được hỗ trợ bằng decode từng clip `-ss/-t` + concat filter (nhiều clip dùng decode CPU).
- **Tài nguyên Windows:** `resources` trong metrics đo thật CPU% (`GetSystemTimes`), RAM (`GlobalMemoryStatusEx`), RSS tiến trình (`K32GetProcessMemoryInfo`), GPU%/VRAM qua `nvidia-smi` (Quadro K600 ~20–41% GPU, ~427–470 MB VRAM khi encode).

## 1. Cách dò năng lực (không đoán theo tên GPU/CPU)

1. `ffmpeg -hide_banner -hwaccels` → danh sách phương thức tăng tốc mà **bản build FFmpeg** hỗ trợ (chưa xác nhận thiết bị).
2. `ffmpeg -hide_banner -encoders` → lọc các encoder có trong bản build.
3. Với từng encoder phần cứng ứng viên có trong bản build: chạy encode thử thật
   `ffmpeg -v error -f lavfi -i color=c=black:s=256x144:r=30:d=0.4 -frames:v 5 -c:v <encoder> -f null -`
   (VAAPI kèm `-vaapi_device <dev> -vf format=nv12,hwupload`). Chỉ khi process trả mã 0 thì `available = true`; lỗi được lưu vào `detail` và hiển thị trong UI.
4. Decoder phần cứng: mỗi lần xuất (có cache theo `ffmpeg|đường dẫn media`), chạy thử
   `ffmpeg -v error [-vaapi_device dev] -hwaccel <hwaccel> -i <media> -frames:v 1 -an -f null -`.
   Chỉ dùng `-hwaccel` nếu probe thành công; nếu không → decode CPU.
5. Kết quả encoder được cache theo đường dẫn FFmpeg trong tiến trình (UI dò ở thread nền; worker dò riêng khi cần).
6. Nếu encoder phần cứng đã probe OK nhưng lỗi lúc encode thật → fallback CPU một lần, ghi `fallbackReason` vào metrics job.

## 2. Bảng backend theo nền tảng

| Nền tảng | Decode hwaccel được thử | Encoder ứng viên (codec) | Ghi chú |
| --- | --- | --- | --- |
| Windows NVIDIA | `d3d11va`, `cuda`, `qsv`, `dxva2` (theo thứ tự ưu tiên) | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` (AV1 chỉ nhận diện, UI chưa xuất AV1) | Cần FFmpeg build có NVENC + driver NVIDIA hỗ trợ |
| Windows Intel | `qsv`, `d3d11va`, ... | `h264_qsv`, `hevc_qsv`, `av1_qsv` | Cần driver Intel + FFmpeg có libmfx/oneVPL |
| Windows AMD | `d3d11va`, ... | `h264_amf`, `hevc_amf`, `av1_amf` | Cần driver AMD + FFmpeg có AMF |
| Linux NVIDIA | `cuda`, `qsv`, `vaapi` | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` | |
| Linux Intel/AMD | `vaapi` (cần `/dev/dri/renderD128`/`renderD129`) | `h264_vaapi`, `hevc_vaapi` (kèm `hwupload`) | Cần FFmpeg có VAAPI và quyền truy cập thiết bị render |
| macOS (Intel & Apple Silicon) | `videotoolbox` | `h264_videotoolbox`, `hevc_videotoolbox` | Cần FFmpeg build có VideoToolbox |
| Fallback mọi nền tảng | CPU | `libx264`, `libx265` | Luôn khả dụng nếu FFmpeg có libx264/libx265 (bản `ffmpeg-static` trong CI có) |

Lưu ý: FFmpeg static `eugeneware/ffmpeg-static b6.1.1` được CI đóng gói có thể **không** biên kèm hardware encoder/decoder. Khi đó probe trả `encoders = []` hoặc toàn `available=false` và ứng dụng dùng CPU — đây là hành vi đúng, không phải lỗi. Người dùng có thể trỏ tới FFmpeg bản đầy đủ trong Cài đặt → Công cụ.

## 3. Ma trận thiết bị yêu cầu trong prompt

| Thiết bị | Decode HW | Encode HW | GPU compute | GPU compositing | Native interop | Codec | Driver | Trạng thái |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| NVIDIA Quadro K600 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| NVIDIA GTX 750 Ti | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| NVIDIA GTX 1060 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| NVIDIA RTX 2060 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| NVIDIA RTX 3060 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| NVIDIA RTX 4060 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel HD Graphics 2500 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel HD Graphics 4000 | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel UHD Graphics | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel Iris Xe | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel Arc | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| AMD AMF/VAAPI đại diện | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Intel Mac | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |
| Apple Silicon | Chưa test vật lý | Chưa test vật lý | Không hỗ trợ trong bản này | Không hỗ trợ | Không hỗ trợ | Chưa test | Chưa test | Untested |

Phân loại bằng chứng:
- **Đã triển khai & kiểm chứng bằng code/unit test:** logic parse `-hwaccels`/`-encoders`, probe encoder/decoder (chỉ dùng khi process thành công), chọn encoder & fallback, thread plan, progress parser, smart-render decision.
- **Đã triển khai nhưng chưa test trên phần cứng vật lý:** các nhánh encoder/decoder NVENC, QSV, AMF, VAAPI, VideoToolbox.
- **Kiểm thử tự động:** `selftest` chạy `export_hardware_probe` (không fail nếu máy không có GPU) và `hardware_export_optional` (chỉ chạy nếu probe tìm thấy encoder phần cứng thật, và khi đó bắt buộc verify encoder được dùng + file hợp lệ; nếu không có thì ghi rõ bỏ qua).
- **Chưa triển khai:** GPU compositing, GPU compute, native interoperability, zero-copy Level 1/2, AV1 UI/encode path, 10-bit pipeline.

## 3b. Encoder phần mềm AV1 / H.265 10-bit

- **AV1 phần mềm:** probe thật `libsvtav1` (ưu tiên, `-preset 10` khi probe/`8` khi xuất) rồi `libaom-av1` bằng 2–3 frame lavfi vào `null`; chỉ đặt `caps.av1_encoder` khi probe thành công. Nếu không có encoder AV1 khả dụng (phần mềm lẫn phần cứng), `render` trả lỗi rõ ràng thay vì chạy FFmpeg lỗi mơ hồ. Chưa test vật lý AV1 hardware (theo yêu cầu bỏ qua).
- **H.265 10-bit (main10):** probe `libx265 -profile:v main10 -pix_fmt yuv420p10le` 5 frame vào `null`; chỉ bật `caps.h265_10bit` khi thành công. 10-bit chỉ dùng libx265 phần mềm (không dùng hardware encoder), filter cuối `format=yuv420p10le`; self-test optional `export_av1_10bit_optional` kiểm tra `pix_fmt` chứa `10` nếu máy hỗ trợ.
- **Tài nguyên khi xuất (`src/export/sysinfo.rs`):** Linux lấy CPU% (`/proc/stat`), RAM hệ thống (`/proc/meminfo`), RSS tiến trình (`/proc/self/status`); macOS lấy RSS tiến trình qua `ps`; GPU/VRAM chỉ lấy khi `nvidia-smi` trả dữ liệu thật; Windows báo không khả dụng. Không có số ước đoán.

## 4. Rủi ro & fallback đã xử lý

- Khởi tạo encoder phần cứng thất bại → probe không chọn; nếu lỗi giữa chừng khi encode → retry CPU một lần, ghi lý do; file `.part.mp4` dở bị xóa.
- Decoder phần cứng không giải mã được codec/profile/bit-depth của nguồn → probe `-frames:v 1` thất bại → dùng CPU.
- VAAPI thiếu thiết bị `/dev/dri/renderD*` → không chọn cả encode lẫn decode VAAPI.
- Codec nguồn không tương thích MP4/stream-copy → Smart Render từ chối, render lại bình thường.
- Hủy job → `process::guard()` kill FFmpeg, không retry CPU khi job đã bị hủy.
