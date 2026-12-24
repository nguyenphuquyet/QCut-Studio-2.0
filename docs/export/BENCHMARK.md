# EXPORT BENCHMARK — hướng dẫn & báo cáo

> **Không có số liệu bịa.** Repo chỉ cung cấp harness đo thật bằng `ExportEngine` + FFmpeg trên máy chạy. Các bảng kết quả bên dưới để trống có chủ đích cho tới khi được chạy trên phần cứng thật.

## 1. Cách chạy

```powershell
# Bản staged / đã cài (Windows):
.\qcut-studio.exe --benchmark bench-report.json

# Linux / macOS:
./qcut-studio --benchmark bench-report.json

# Hoặc từ repo (khi có Rust toolchain):
cargo run --release -- --benchmark bench-report.json
```

- Có thể chạy trên GitHub Actions không cần máy local: workflow **Export Benchmark** (`.github/workflows/benchmark.yml`, `workflow_dispatch`, mặc định 1280×720 · 30fps · 1.5s) tự build bản Linux, cài FFmpeg, chạy `--benchmark`, in JSON vào log + Job Summary và upload artifact `export-benchmark-report`. Lệnh: `gh workflow run benchmark.yml` (hoặc bấm Run workflow trên tab Actions).
- Harness tự tạo video nguồn tổng hợp bằng chính FFmpeg đang cấu hình (`testsrc2` + `sine`), chạy các scenario export thật trong thư mục tạm của hệ điều hành, in JSON ra stdout, ghi file report nếu có tham số, rồi **tự xoá thư mục tạm**.
- Không tải gì từ mạng, không cần GPU; scenario phần cứng chỉ chạy nếu probe encoder thật (encode thử 5 frame vào `null`) thành công, nếu không ghi `skipped` kèm lý do.
- Tham số qua biến môi trường (tuỳ chọn):
  - `QCUT_BENCH_WIDTH` (mặc định `1920`, 160..7680)
  - `QCUT_BENCH_HEIGHT` (mặc định `1080`, 120..4320)
  - `QCUT_BENCH_FPS` (mặc định `30`)
  - `QCUT_BENCH_SECONDS` (mặc định `2.5`)

Ví dụ nhanh: `QCUT_BENCH_WIDTH=1280 QCUT_BENCH_HEIGHT=720 QCUT_BENCH_SECONDS=1.5 qcut-studio --benchmark report.json`

## 2. Scenarios (chế độ đầy đủ)

| Scenario | Nội dung | Ghi chú trung thực |
| --- | --- | --- |
| `smart_render_copy` | Video gốc identity, không phụ đề/overlay, audio gốc volume 1.0, không mix → **direct remux stream-copy cả video lẫn audio AAC** (`-c:v copy -c:a copy`) | Phải có `smartRender = true`, `directRemux = true`, `videoMode = copy`, `audioMode = copy` |
| `h264_software_auto` | H.264 + burn-in phụ đề + audio gốc, `threads = 0` (tự động theo CPU), preset `medium`, CRF 23 | Đường render đầy đủ |
| `h264_threads2_limited` | Cùng cấu hình nhưng `threads = 2` | **Mô phỏng baseline hardcode 2 luồng cũ trên cùng engine hiện tại**, không phải binary phiên bản cũ |
| `h264_veryfast` | H.264 preset `veryfast`, CRF 23, threads tự động | So sánh ảnh hưởng preset |
| `h265_software_auto` | H.265 (HEVC) preset `medium`, CRF 26, threads tự động | `skipped` nếu FFmpeg thiếu `libx265` |
| `smart_copy_with_audio_mix` | Stream-copy video gốc + trộn audio gốc + nhạc nền | Hybrid video copy + audio encode (`audioMode = encode`) |
| `h264_hardware_optional` | H.264 encoder phần cứng đầu tiên đã probe thành công | `skipped` nếu máy/FFmpeg không có encoder phần cứng khả dụng |

Chế độ smoke (dùng trong self-test CI `export_benchmark_smoke`): chỉ chạy `smart_render_copy` + `h264_software_auto` với 640×360, 0.8s, 25fps để xác nhận harness hoạt động thật mà không làm CI chậm.

## 3. Trường dữ liệu trong report JSON

- `ok`, `platform`, `version`, `generatedAt`
- `gpuCompositor`: kết quả probe + parity test wgpu (`available`, `info.adapter/backend/deviceType/hardware`, `message`, `elapsedMs`; `skipped=true` kèm `reason` nếu máy không có adapter)
- `config`: width/height/fps/seconds/sourceDuration
- `hardware`: `note` (kết quả probe), `hwaccels`, `availableHardwareEncoders`, `softwareEncoders`
- `scenarios[]`: `name`, `description`, `status` (`ok`/`error`/`skipped`), `wallMs`, `outputBytes`, `config` (ExportOptions rút gọn), `metrics` (từ kết quả export: `elapsedMs`, `frames`, `avgFps`, `lastFps`, `encoder`, `encoderHardware`, `encoderRequested`, `decoder`, `smartRender`, `smartRenderReason`, `videoMode`, `audioMode`, `directRemux`, `filterThreads`, `encoderThreads`, `fallbackReason`, `hardwareAcceleration`, `resources` — mẫu CPU%/RAM/RSS thật trên Linux, RSS trên macOS, GPU/VRAM khi có `nvidia-smi`), `error`/`reason` nếu có. Bảng 4.1 ở trên được đo trước khi bổ sung `resources` nên không có cột tài nguyên.

## 4. Kết quả đo thực tế

### 4.1 Đã đo thật trên GitHub Actions (`ubuntu-latest`, CPU phần mềm)

- Workflow run: **Export Benchmark #51356693353** (commit `ead9c82`, 2026-12-23), `workflow_dispatch`: `width=1280`, `height=720`, `fps=30`, `seconds=1.5`.
- Máy: GitHub-hosted `ubuntu-latest` (CPU ảo hoá, software-only — không có GPU/encoder phần cứng), FFmpeg cài từ apt; auto thread plan báo `encoderThreads=4`, `filterThreads=2` (4 luồng logic).
- Media nguồn: `testsrc2` 1280×720 @30fps + `sine` 1.5s (45 frame). Đây là **một lần chạy mẫu ngắn** trên runner chia sẻ, không đại diện cho mọi máy; không so với binary phiên bản cũ.

| Scenario | Status | Wall (ms) | FFmpeg elapsed (ms) | Avg FPS | Encoder | Audio mode | Output (bytes) |
| --- | --- | ---: | ---: | ---: | --- | --- | ---: |
| `smart_render_copy` | ok | 121 | 80 | 559.99 | `copy` | `copy` (directRemux=true) | 1,046,807 |
| `h264_software_auto` | ok | 947 | 811 | 55.47 | `libx264` | `encode` (AAC) | 516,440 |
| `h264_threads2_limited` | ok | 1072 | 1032 | 43.62 | `libx264` | `encode` (AAC) | 516,439 |
| `h264_veryfast` | ok | 611 | 566 | 79.47 | `libx264` | `encode` (AAC) | 459,610 |
| `h265_software_auto` | ok | 1237 | 1197 | 37.58 | `libx265` | `encode` (AAC) | 455,416 |
| `smart_copy_with_audio_mix` | ok | 129 | 128 | 350.50 | `copy` | `encode` (mix audio gốc + nhạc) | 1,059,711 |
| `h264_hardware_optional` | skipped | — | — | — | — | — | — | Lý do: "Không có encoder phần cứng H.264 khả dụng trên máy này (probe thất bại hoặc FFmpeg không hỗ trợ)"; FFmpeg báo 7 hwaccel, probe 8 encoder phần cứng, 0 khả dụng |

Nhận xét có kiểm chứng trong lần chạy này (quy mô nhỏ, không phóng đại):
- **Direct remux** (`smart_render_copy`): 121ms wall cho 1.5s video, không re-encode cả video lẫn audio AAC (`videoMode=copy`, `audioMode=copy`, `directRemux=true`).
- Video stream-copy + trộn audio (`smart_copy_with_audio_mix`) nhanh hơn render đầy đủ ~7× ở clip ngắn này (129ms vs 947ms) vì chỉ encode lại audio.
- `h264_software_auto` nhanh hơn cấu hình giới hạn 2 luồng `h264_threads2_limited` ~12% wall (947ms vs 1072ms; FFmpeg elapsed 811ms vs 1032ms ≈ 21%) trên 45 frame. Cần chạy lại với clip dài hơn/máy đích trước khi kết luận tổng quát.

### 4.2 Mẫu bảng cần điền khi chạy trên máy thật (GPU/CPU khác)

| Scenario | Platform/CPU/GPU | Thời gian (ms) | Avg FPS | Encoder | Decoder | Ghi chú |
| --- | --- | --- | --- | --- | --- | --- |
| smart_render_copy | (chưa chạy ngoài CI) | | | copy | copy | |
| h264_software_auto | (chưa chạy ngoài CI) | | | libx264 | software/hw | |
| h264_threads2_limited | (chưa chạy ngoài CI) | | | libx264 | software/hw | |
| h264_veryfast | (chưa chạy ngoài CI) | | | libx264 | | |
| h265_software_auto | (chưa chạy ngoài CI) | | | libx265 | | |
| smart_copy_with_audio_mix | (chưa chạy ngoài CI) | | | copy | copy | |
| h264_hardware_optional | (chưa chạy ngoài CI — bỏ qua test vật lý theo yêu cầu) | | | tùy máy | | |

## 5. Giới hạn

- Chỉ đo thời gian export, frame, fps, kích thước file và backend thực tế. **Không đo** CPU%, GPU%, RAM, VRAM, disk I/O (không bịa số; cần công cụ hệ điều hành hoặc dependency bổ sung).
- Không so sánh với binary phiên bản cũ (không lưu binary cũ trong repo). Cột `h264_threads2_limited` giúp tái lập khác biệt cấu hình luồng trên cùng engine.
- Thời gian phụ thuộc mạnh vào CPU/GPU/FFmpeg build; luôn ghi rõ cấu hình máy khi đối chiếu.
