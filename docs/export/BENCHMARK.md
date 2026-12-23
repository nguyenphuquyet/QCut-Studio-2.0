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
- `config`: width/height/fps/seconds/sourceDuration
- `hardware`: `note` (kết quả probe), `hwaccels`, `availableHardwareEncoders`, `softwareEncoders`
- `scenarios[]`: `name`, `description`, `status` (`ok`/`error`/`skipped`), `wallMs`, `outputBytes`, `config` (ExportOptions rút gọn), `metrics` (từ kết quả export: `elapsedMs`, `frames`, `avgFps`, `lastFps`, `encoder`, `encoderHardware`, `encoderRequested`, `decoder`, `smartRender`, `smartRenderReason`, `videoMode`, `audioMode`, `directRemux`, `filterThreads`, `encoderThreads`, `fallbackReason`, `hardwareAcceleration`), `error`/`reason` nếu có.

## 4. Kết quả đo thực tế

### 4.1 CI / máy phát triển hiện tại

Chưa thu thập số benchmark đầy đủ (CI chỉ chạy smoke để tiết kiệm thời gian runner; môi trường phát triển không có Rust/FFmpeg cục bộ). **Không điền số ước đoán.**

### 4.2 Mẫu bảng cần điền khi chạy trên máy thật

| Scenario | Platform/CPU/GPU | Thời gian (ms) | Avg FPS | Encoder | Decoder | Ghi chú |
| --- | --- | --- | --- | --- | --- | --- |
| smart_render_copy | (chưa chạy) | | | copy | copy | |
| h264_software_auto | (chưa chạy) | | | libx264 | software/hw | |
| h264_threads2_limited | (chưa chạy) | | | libx264 | software/hw | |
| h264_veryfast | (chưa chạy) | | | libx264 | | |
| h265_software_auto | (chưa chạy) | | | libx265 | | |
| smart_copy_with_audio_mix | (chưa chạy) | | | copy | copy | |
| h264_hardware_optional | (chưa chạy) | | | tùy máy | | |

## 5. Giới hạn

- Chỉ đo thời gian export, frame, fps, kích thước file và backend thực tế. **Không đo** CPU%, GPU%, RAM, VRAM, disk I/O (không bịa số; cần công cụ hệ điều hành hoặc dependency bổ sung).
- Không so sánh với binary phiên bản cũ (không lưu binary cũ trong repo). Cột `h264_threads2_limited` giúp tái lập khác biệt cấu hình luồng trên cùng engine.
- Thời gian phụ thuộc mạnh vào CPU/GPU/FFmpeg build; luôn ghi rõ cấu hình máy khi đối chiếu.
