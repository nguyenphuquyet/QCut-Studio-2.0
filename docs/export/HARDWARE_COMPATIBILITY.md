# HARDWARE COMPATIBILITY — QCut Studio 1.0.7

> **Trạng thái xác minh:** Môi trường phát triển hiện tại không có GPU/NVENC/QSV/AMF/VideoToolbox/VAAPI để test vật lý và không có Rust/FFmpeg cục bộ. Vì vậy **mọi thiết bị trong bảng dưới đây đều được đánh dấu "Chưa test vật lý"**. Những gì đã được triển khai là **cơ chế dò runtime thật** và fallback; không có tuyên bố "đã chạy được" cho bất kỳ GPU cụ thể nào.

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
