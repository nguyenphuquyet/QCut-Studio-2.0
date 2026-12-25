# HARDWARE COMPATIBILITY - QCut Studio 1.0.10

> **Trạng thái xác minh (cập nhật theo mã nguồn 1.0.10):** Máy phát triển hiện có Rust toolchain, FFmpeg 6.1.1 (`ffmpeg 6.1.1-essentials_build-www.gyan.dev`) và GPU NVIDIA Quadro K600 (driver 472.12 — NVENC API 11.1) nên **một phần** phần cứng đã được test vật lý; xem mục 0 và mục 3. Các GPU/thiết bị khác trong ma trận mục 3 vẫn **Chưa test vật lý** ("Untested"). Không có tuyên bố "đã chạy được" cho thiết bị chưa test.
>
> **Lưu ý về binary đóng gói:** CI build/chạy self-test trên gói **Standard** (`eugeneware/ffmpeg-static b6.1.1`) và **Legacy GPU** (FFmpeg 6.1.1 tự build với `nv-codec-headers sdk/11.1`), nhưng runner GitHub không có GPU nên không test encode NVENC thật trên runner. **Đã kiểm chứng lại trên Quadro K600:** tải artifact `ffmpeg-legacy-win64` từ CI run `51570098038` (đúng binary Legacy GPU 6.1.1 + `sdk/11.1` đóng gói; `ffmpeg version 6.1.1`, built gcc 16.2.0 MSYS2) và chạy trên máy phát triển: probe trực tiếp `h264_nvenc` 5 frame **exit 0**; `hevc_nvenc` lỗi `No capable devices found` (Kepler không hỗ trợ); `av1_nvenc` không có trong build; self-test `export_hardware_probe` báo `hwaccels=[cuda]`, encoder khả dụng `[h264_nvenc]`, `hardware_export_optional` pass (`h264_nvenc`), `gpu_compositor_hardware_optional` pass (`compositor=wgpu`, `encoder=h264_nvenc`, `decoder=cuda`, 1.00s video+audio); benchmark 640×360/25fps/0.8s: `h264_hardware_optional` ok (wall 669ms, elapsed 645ms, avg 31.0 fps), `h264_hw_decode_optional` ok (633ms/606ms, 32.99 fps, `h264_nvenc`+`cuda`), `gpu_compositor_hardware_optional` ok (1085ms/569ms, 35.14 fps, `compositor=wgpu`). Trước đó các số đo hardware K600 khác dùng FFmpeg 5.1.2 NVENC API 11.1; sau khi đo đã khôi phục FFmpeg 6.1.1 local (`gyan.dev`). Binary Standard `eugeneware/ffmpeg-static b6.1.1` vẫn chưa được test NVENC thật trên K600 (FFmpeg 6.1.1 local gyan probe NVENC thất bại vì cần API 12.1, máy có 11.1) — ghi nhận là **chưa xác minh** cho binary Standard đóng gói.

## 0. Chọn bản cài đặt Windows: Standard vs Legacy GPU

| Dòng GPU / tình huống | Bản cài đặt nên dùng | FFmpeg bundled / NVENC SDK | Encoder phần cứng khả dụng | File tải về |
| --- | --- | --- | --- | --- |
| NVIDIA RTX 20/30/40/50, GTX 16 series, GTX 10 series dùng driver mới | **Standard** | FFmpeg 6.1.1 static chuẩn (`eugeneware/ffmpeg-static b6.1.1`), NVENC SDK 12.1+ | `h264_nvenc`, `hevc_nvenc` (tùy GPU/driver); `av1_nvenc` chỉ RTX 40/50 (tùy GPU/driver) | `QCut-Studio-<version>-win64-setup.exe` / `-win64-portable.zip` |
| NVIDIA GTX 10/16, RTX, Intel Gen 11+/Arc, AMD RX | **Standard** | FFmpeg 6.1.1 static chuẩn | `h264_nvenc`/`hevc_nvenc`/`av1_nvenc` (tùy đời GPU/driver) hoặc QSV/AMF tùy máy | như trên |
| NVIDIA Kepler (Quadro K600/K2000, GTX 6xx/7xx trừ GTX 750/750 Ti) với driver cũ R470+ | **Legacy GPU** | FFmpeg 6.1.1 static tự build + `nv-codec-headers` `sdk/11.1` (NVENC API 11.1) | `h264_nvenc`; **không có** `hevc_nvenc`/`av1_nvenc` (Kepler không hỗ trợ HEVC/AV1 encode) | `QCut-Studio-<version>-win64-legacy-gpu-setup.exe` / `-win64-legacy-gpu-portable.zip` |
| NVIDIA Maxwell thế hệ 1 (GTX 750 Ti, GM107) với driver cũ R470+ | **Legacy GPU** | như trên | `h264_nvenc`; **không có** `hevc_nvenc` (GTX 750 Ti là Maxwell 1st gen, chỉ encode H.264, không HEVC) | như trên |
| NVIDIA Maxwell thế hệ 2 / Pascal (GTX 9xx 2nd gen, GTX 10xx) với driver cũ R470+ | **Legacy GPU** (hoặc Standard nếu driver hỗ trợ NVENC SDK 12.1+) | như trên | `h264_nvenc`, `hevc_nvenc` (tùy GPU/driver); không có `av1_nvenc` | như trên |
| Không có GPU NVIDIA / GPU không hỗ trợ NVENC / driver quá cũ | Bản nào cũng được | — | Không có encoder phần cứng → tự fallback CPU `libx264`/`libx265` | — |
| macOS / Linux | **Không có artifact CI hiện tại** (workflow `.github/workflows/build.yml` chỉ build Windows x64 Standard + Legacy GPU); mã nguồn vẫn có nhánh backend theo nền tảng | — | Chưa test lại trong pipeline hiện tại | — |

Kiểm chứng vật lý trên máy phát triển (NVIDIA Quadro K600, driver 472.12 — NVENC API 11.1, Xeon E3-1220 V2, Windows 11; binary FFmpeg local: `ffmpeg version 6.1.1-essentials_build-www.gyan.dev`):
- FFmpeg 6.1.1 local (cùng dòng 6.1.1; **chưa đối chiếu byte-for-byte với binary `eugeneware/ffmpeg-static b6.1.1` mà CI Standard đóng gói**): probe `h264_nvenc`/`hevc_nvenc`/`av1_nvenc` **thất bại** (`Required: 12.1 Found: 11.1`) → app tự fallback CPU; decode phần cứng `d3d11va`/`cuda`/`dxva2` **hoạt động** (benchmark 4.3 `h264_hw_decode_optional`: `decoder=d3d11va`, `encoder=libx264`, xuất MP4 thành công).
- FFmpeg 5.1.2 (NVENC khả dụng với driver API 11.1; các số đo kiểu này khác với bước kiểm chứng binary Legacy 6.1.1 đóng gói ở lưu ý đầu file và `BENCHMARK.md` 4.3): `h264_nvenc` **encode thật thành công** — benchmark `h264_hardware_optional` và `h264_hw_decode_optional` đều cho `encoder=h264_nvenc`, `encoderHardware=true`, `decoder=cuda`; `hevc_nvenc` thất bại do Kepler không hỗ trợ HEVC encode (đúng phần cứng). Khi encode NVENC + decode phần cứng, engine ưu tiên `cuda` thay vì `d3d11va` để tránh lỗi tương tác D3D11VA→NVENC trên driver cũ (`CreateInputBuffer failed: invalid param (8)`).
- Workflow `build-ffmpeg.yml` build FFmpeg 6.1.1 + `nv-codec-headers` `sdk/11.1` (configure của FFmpeg 6.1.1 chấp nhận dải `ffnvcodec >= 11.1.5.3, < 12.0`). CI run `51570098038` (commit `3645025`) đã build + verify thành công (`h264_nvenc`, `hevc_nvenc`, `libx264`, `libx265`, `libaom-av1`, hwaccel `cuda`/`d3d11va`) và self-test cả 2 gói Windows đều pass. **Đã kiểm chứng encode NVENC thật với chính binary Legacy 6.1.1 đóng gói** (artifact `ffmpeg-legacy-win64` của run `51570098038`) trên Quadro K600: `h264_nvenc` 5 frame exit 0 + self-test/benchmark hardware pass (số cụ thể ở đầu file và `BENCHMARK.md` mục 4.3).
- **GPU compositor (wgpu 0.19 + WGSL):** chạy thật trên Quadro K600 qua **Vulkan**, `deviceType=discrete-gpu`, `hardware=true`; parity GPU vs CPU `maxDiff=1, avgDiff=0.02` (64×48, xoay 27°, lật, opacity 0.65, brightness/contrast/saturation). Self-test `gpu_compositor_parity` pass; báo cáo benchmark có mục `gpuCompositor`.
- **GPU compositor pipeline end-to-end (`gpuCompositor=true`):** self-test `gpu_compositor_pipeline` pass trên Quadro K600 — FFmpeg decode → hàng đợi 4 frame → wgpu compose video nền + phụ đề raster (resvg) → hàng đợi 4 frame → FFmpeg encode `libx264` + audio gốc, file 1.00s có đủ video+audio. Self-test `gpu_compositor_timeline_clips` pass với timeline cắt 2 clip (0→0.36s, 0.56→1.00s → 0.80s, video+audio). Benchmark `gpu_compositor_pipeline` (640×360, 25fps, 0.8s) cho `status=ok`, `metrics.compositor=wgpu`, `gpuAdapter.adapter=Quadro K600`, `encoder=libx264`. Đây vẫn là Level 3/4 (frame qua pipe CPU, không zero-copy); cấu hình ngoài phạm vi v1 (nhiều video layer, video layer có biến đổi, glass/overlay, AV1/10-bit, FPS khác gốc, phụ đề mềm, không có adapter) tự fallback filter CPU và ghi `gpuCompositorFallback`. Timeline đã cắt EDL được hỗ trợ bằng decode từng clip `-ss/-t` + concat filter (nhiều clip dùng decode CPU). Audio gốc/lồng tiếng/nhạc nền (mix/voiceover/dub, ducking, fade/loop) được trộn bằng FFmpeg filter_complex trong pipeline; self-test `gpu_compositor_audio_mix` pass (1.00s video+audio).
- **GPU compositor pipeline + encoder phần cứng (FFmpeg 5.1.2 NVENC API 11.1; binary Legacy 6.1.1 đóng gói cũng đã pass selftest + benchmark 0.8s, xem lưu ý đầu file/BENCHMARK 4.3):** self-test `gpu_compositor_hardware_optional` pass — `compositor=wgpu`, `encoder=h264_nvenc`, `decoder=cuda`, file 1.00s video+audio. Benchmark `gpu_compositor_hardware_optional` (640×360/25fps/0.8s): `ok`, wall 1572ms, avg 25.21 fps, `encoder=h264_nvenc`, `encoderHardware=true`, `decoder=cuda`. Nếu GPU pipeline lỗi lúc chạy (driver/VRAM/encoder), `render()` tự fallback về filter graph CPU (có retry hardware → CPU) và ghi `gpuCompositorFallback`.
- **Tài nguyên Windows:** `resources` trong metrics đo thật CPU% (`GetSystemTimes`), RAM (`GlobalMemoryStatusEx`), RSS tiến trình (`K32GetProcessMemoryInfo`), GPU%/VRAM qua `nvidia-smi`; xem số đo chi tiết trong `BENCHMARK.md` mục 4.3 (mẫu 0.8s) và 4.4 (trung vị 5 lần 30s). Chỉ số không có (ví dụ không có `nvidia-smi`) được ghi trong `notes`, không bịa số.

## 1. Cách dò năng lực (không đoán theo tên GPU/CPU)

1. `ffmpeg -hide_banner -hwaccels` → danh sách phương thức tăng tốc mà **bản build FFmpeg** hỗ trợ (chưa xác nhận thiết bị).
2. `ffmpeg -hide_banner -encoders` → lọc các encoder có trong bản build.
3. Với từng encoder phần cứng ứng viên có trong bản build: chạy encode thử thật
   `ffmpeg -v error -f lavfi -i color=c=black:s=256x144:r=30:d=0.4 -frames:v 5 -c:v <encoder> -f null -`
   (VAAPI kèm `-vaapi_device <dev> -vf format=nv12,hwupload`). Chỉ khi process trả mã 0 thì `available = true`; lỗi được lưu vào `detail` và hiển thị trong UI.
4. Decoder phần cứng: mỗi lần xuất (có cache theo `ffmpeg|đường dẫn media|ưu tiên`), chạy thử
   `ffmpeg -v error [-vaapi_device dev] -hwaccel <hwaccel> -i <media> -frames:v 1 -an -f null -`.
   Chỉ dùng `-hwaccel` nếu probe thành công; nếu không → decode CPU. Với encoder NVENC, `probe_decode_for_encoder()` ưu tiên thử `cuda` trước `d3d11va`/`qsv`/`dxva2` trên Windows (lý do ở mục 0).
5. Kết quả encoder được cache theo đường dẫn FFmpeg trong tiến trình (UI dò ở thread nền; worker dò riêng khi cần).
6. Nếu encoder phần cứng đã probe OK nhưng lỗi lúc encode thật → fallback CPU một lần, ghi `fallbackReason` vào metrics job. Với GPU pipeline (`gpuCompositor=true`), lỗi lúc chạy cũng fallback về filter graph CPU và ghi `gpuCompositorFallback`.

## 2. Bảng backend theo nền tảng

| Nền tảng | Decode hwaccel được thử | Encoder ứng viên (codec) | Ghi chú |
| --- | --- | --- | --- |
| Windows NVIDIA | `d3d11va`, `cuda`, `qsv`, `dxva2` (theo thứ tự ưu tiên; NVENC ưu tiên `cuda` trước) | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` (AV1 tùy GPU/driver; hardware AV1 chưa test vật lý) | Cần FFmpeg build có NVENC + driver NVIDIA hỗ trợ |
| Windows Intel | `qsv`, `d3d11va`, ... | `h264_qsv`, `hevc_qsv`, `av1_qsv` | Cần driver Intel + FFmpeg có libmfx/oneVPL |
| Windows AMD | `d3d11va`, ... | `h264_amf`, `hevc_amf`, `av1_amf` | Cần driver AMD + FFmpeg có AMF |
| Linux NVIDIA | `cuda`, `qsv`, `vaapi` | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` | Mã nguồn hỗ trợ; workflow hiện tại không build Linux |
| Linux Intel/AMD | `vaapi` (cần `/dev/dri/renderD128`/`renderD129`) | `h264_vaapi`, `hevc_vaapi` (kèm `hwupload`) | Cần FFmpeg có VAAPI và quyền truy cập thiết bị render; chưa test trong pipeline hiện tại |
| macOS (Intel & Apple Silicon) | `videotoolbox` | `h264_videotoolbox`, `hevc_videotoolbox` | Cần FFmpeg build có VideoToolbox; workflow hiện tại không build macOS |
| Fallback mọi nền tảng | CPU | `libx264`, `libx265` (+ AV1 `libsvtav1`/`libaom-av1` nếu có) | Luôn khả dụng nếu FFmpeg có các encoder tương ứng |

Lưu ý: `eugeneware/ffmpeg-static b6.1.1` (Standard) có thể **không** biên kèm hardware encoder/decoder tùy bản build. Khi đó probe trả `encoders = []` hoặc toàn `available=false` và ứng dụng dùng CPU — đây là hành vi đúng, không phải lỗi. Người dùng có thể trỏ tới FFmpeg bản đầy đủ trong Cài đặt → Công cụ.

## 3. Ma trận thiết bị yêu cầu trong prompt

| Thiết bị | Decode HW | Encode HW | GPU compute | GPU compositing | Native interop | Codec | Driver | Trạng thái |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| NVIDIA Quadro K600 | Đã test: `d3d11va`, `cuda`, `dxva2` hoạt động | Đã test: `h264_nvenc` OK với **binary Legacy GPU 6.1.1 + `sdk/11.1` đóng gói** (artifact CI `51570098038`) và với FFmpeg 5.1.2 NVENC API 11.1; thất bại trên FFmpeg 6.1.1 local gyan (cần 12.1); `hevc_nvenc` không hỗ trợ (Kepler, `No capable devices found`); `av1_nvenc` không có trong build Legacy | Không có compute shader (chỉ render pipeline wgpu) | Đã test: wgpu 0.19 Vulkan `discrete-gpu hardware=true`; parity + pipeline OK | Không có (Level 1/2 chưa triển khai) | H.264 decode/encode OK; HEVC/AV1 hardware encode không khả dụng trên GPU này; software libx264/libx265/libaom-av1 OK | 472.12 (NVENC API 11.1) | Đã test một phần (gồm binary Legacy 6.1.1 đóng gói cho H.264 NVENC) |
| NVIDIA GTX 750 Ti (Maxwell 1st gen) | Chưa test vật lý | Chưa test vật lý (lưu ý: chỉ H.264 encode, không HEVC encode) | Không có compute shader | Chưa test (wgpu có thể dùng nếu adapter/driver hỗ trợ) | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| NVIDIA GTX 1060 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test (wgpu có thể dùng nếu adapter/driver hỗ trợ) | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| NVIDIA RTX 2060 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test (wgpu có thể dùng nếu adapter/driver hỗ trợ) | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| NVIDIA RTX 3060 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test (wgpu có thể dùng nếu adapter/driver hỗ trợ) | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| NVIDIA RTX 4060 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test (wgpu có thể dùng nếu adapter/driver hỗ trợ) | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel HD Graphics 2500 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel HD Graphics 4000 | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel UHD Graphics | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel Iris Xe | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel Arc | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| AMD AMF/VAAPI đại diện | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested |
| Intel Mac | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested (không có artifact CI hiện tại) |
| Apple Silicon | Chưa test vật lý | Chưa test vật lý | Không có compute shader | Chưa test | Không có (Level 1/2) | Chưa test | Chưa test | Untested (không có artifact CI hiện tại) |

Phân loại bằng chứng:
- **Đã triển khai & kiểm chứng bằng code/unit test/self-test phần mềm:** logic parse `-hwaccels`/`-encoders`, probe encoder/decoder (chỉ dùng khi process thành công), chọn encoder & fallback, thread plan, progress parser, smart-render decision + direct remux audio, AV1/10-bit optional, GPU compositor parity/pipeline/EDL/audio mix, đo tài nguyên CPU/RAM/RSS/GPU/VRAM.
- **Đã test trên phần cứng vật lý (chỉ Quadro K600, một phần):** decode `d3d11va`/`cuda`/`dxva2`; encode `h264_nvenc` với binary Legacy GPU 6.1.1 + `sdk/11.1` đóng gói (artifact CI `51570098038`) và FFmpeg 5.1.2 NVENC API 11.1; GPU compositor wgpu Vulkan + pipeline + encoder NVENC. Các nhánh QSV, AMF, VAAPI, VideoToolbox, hardware AV1, hardware HEVC và các GPU khác trong bảng: **chưa test vật lý** ("Untested").
- **Kiểm thử tự động:** `selftest` chạy `export_hardware_probe` (không fail nếu máy không có GPU), `hardware_export_optional` (chỉ chạy nếu probe tìm thấy encoder phần cứng thật), `export_fallback_reason`, `export_av1_10bit_optional`, `gpu_compositor_parity`, `gpu_compositor_pipeline`, `gpu_compositor_timeline_clips`, `gpu_compositor_hardware_optional` (chỉ chạy nếu có encoder phần cứng H.264 + adapter wgpu), `gpu_compositor_audio_mix`.
- **Chưa triển khai:** GPU compute shader, native interoperability/zero-copy Level 1/2, hybrid/keyframe Smart Rendering theo đoạn, GPU text/shader effects native (text/subtitle hiện raster bằng resvg trên CPU rồi composite trên GPU).

## 3b. Encoder phần mềm AV1 / H.265 10-bit

- **AV1 phần mềm:** probe thật `libsvtav1` (ưu tiên, `-preset 10` khi probe/`8` khi xuất) rồi `libaom-av1` bằng 2–3 frame lavfi vào `null`; chỉ đặt `caps.av1_encoder` khi probe thành công. Nếu không có encoder AV1 khả dụng (phần mềm lẫn phần cứng), `render` trả lỗi rõ ràng thay vì chạy FFmpeg lỗi mơ hồ. Hardware AV1 (`av1_nvenc`/`av1_qsv`/`av1_amf`) có trong danh sách ứng viên nhưng **chưa test vật lý** (Quadro K600 không hỗ trợ, probe thất bại).
- **H.265 10-bit (main10):** probe `libx265 -profile:v main10 -pix_fmt yuv420p10le` 5 frame vào `null`; chỉ bật `caps.h265_10bit` khi thành công. 10-bit chỉ dùng libx265 phần mềm (không dùng hardware encoder), filter cuối `format=yuv420p10le`; self-test optional `export_av1_10bit_optional` kiểm tra `pix_fmt` chứa `10` nếu máy hỗ trợ.
- **Tài nguyên khi xuất (`src/export/sysinfo.rs`):** Linux lấy CPU% (`/proc/stat`), RAM hệ thống (`/proc/meminfo`), RSS tiến trình (`/proc/self/status`); Windows lấy CPU% (`GetSystemTimes`), RAM (`GlobalMemoryStatusEx`), RSS tiến trình (`K32GetProcessMemoryInfo`); macOS lấy RSS tiến trình qua `ps`; GPU/VRAM chỉ lấy khi `nvidia-smi` trả dữ liệu thật (thử cả đường dẫn chuẩn trên Windows). Không có số ước đoán; chỉ số không lấy được ghi trong `notes`. Lưu ý: comment đầu `src/export/sysinfo.rs` vẫn ghi "Windows chưa thu thập" là lỗi thời so với code.

## 4. Rủi ro & fallback đã xử lý

- Khởi tạo encoder phần cứng thất bại → probe không chọn; nếu lỗi giữa chừng khi encode → retry CPU một lần, ghi lý do; file `.part.mp4` dở bị xóa.
- GPU pipeline (`gpuCompositor=true`) lỗi lúc chạy hoặc cấu hình ngoài phạm vi v1 → fallback filter graph CPU, ghi `gpuCompositorFallback`.
- Decoder phần cứng không giải mã được codec/profile/bit-depth của nguồn → probe `-frames:v 1` thất bại → dùng CPU.
- VAAPI thiếu thiết bị `/dev/dri/renderD*` → không chọn cả encode lẫn decode VAAPI.
- Codec nguồn không tương thích MP4/stream-copy → Smart Render từ chối, render lại bình thường.
- Hủy job → `process::guard()` kill FFmpeg, không retry CPU khi job đã bị hủy.
