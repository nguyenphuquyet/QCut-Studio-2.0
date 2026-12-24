# EXPORT BENCHMARK — hướng dẫn & báo cáo

> **Không có số liệu bịa.** Repo chỉ cung cấp harness đo thật bằng `ExportEngine` + FFmpeg trên máy chạy. Các bảng 4.1, 4.3 và 4.4 là số đo thật từ log/report đã chạy; bảng 4.2 chỉ là mẫu trống cho máy khác. Chỗ chưa chạy được ghi rõ "chưa chạy"/"chưa xác minh" thay vì điền số ước đoán.

## 1. Cách chạy

```powershell
# Bản staged / đã cài (Windows):
.\qcut-studio.exe --benchmark bench-report.json

# Linux / macOS (mã nguồn CLI hỗ trợ; workflow CI hiện tại chỉ build Windows x64):
./qcut-studio --benchmark bench-report.json

# Hoặc từ repo (khi có Rust toolchain):
cargo run --release -- --benchmark bench-report.json
```

- Có thể chạy trên GitHub Actions không cần máy local: workflow **Export Benchmark** (`.github/workflows/benchmark.yml`, `workflow_dispatch`, mặc định 1280×720 · 30fps · 1.5s) chạy trên `windows-latest`, tự build bản release, tải FFmpeg/FFprobe, chạy `--benchmark`, in JSON vào log + Job Summary và upload artifact `export-benchmark-report`. Lệnh: `gh workflow run benchmark.yml` (hoặc bấm Run workflow trên tab Actions).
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
| `gpu_compositor_pipeline` | Đường export dùng GPU compositor wgpu/WGSL (`gpuCompositor=true`): decode → hàng đợi 4 frame → wgpu → encode + audio gốc | `metrics.compositor=wgpu` nếu chạy GPU; nếu không đủ điều kiện sẽ tự fallback CPU (`gpuCompositorFallback`) |
| `gpu_compositor_hardware_optional` | GPU compositor wgpu + encoder phần cứng H.264 đã probe (decode phần cứng ưu tiên CUDA cho NVENC) | `skipped` nếu máy/FFmpeg không có encoder phần cứng H.264 khả dụng |
| `gpu_compositor_audio_mix` | GPU compositor wgpu + trộn audio gốc và nhạc nền (loop/fade/ducking) bằng filter_complex | `metrics.compositor=wgpu`, `audioMode=encode` |
| `h264_hw_decode_optional` | Bật `hardware=true` + `hardware_encoder=auto`: probe `-hwaccel` trên media nguồn (ưu tiên `cuda` nếu encoder NVENC), dùng encoder phần cứng đã probe nếu có, nếu không tự fallback CPU | Chạy luôn (không skip); kiểm tra `metrics.decoder` thực tế (`d3d11va`/`cuda`/`software`…) |
| `h264_hardware_optional` | H.264 encoder phần cứng đầu tiên đã probe thành công | `skipped` nếu máy/FFmpeg không có encoder phần cứng khả dụng |

Chế độ smoke (dùng trong self-test CI `export_benchmark_smoke`): chỉ chạy `smart_render_copy` + `h264_software_auto` với 640×360, 0.8s, 25fps để xác nhận harness hoạt động thật mà không làm CI chậm.

## 3. Trường dữ liệu trong report JSON

- `ok`, `platform`, `version`, `generatedAt`
- `gpuCompositor`: kết quả probe + parity test wgpu (`available`, `info.adapter/backend/deviceType/hardware`, `message`, `elapsedMs`; `skipped=true` kèm `reason` nếu máy không có adapter)
- `config`: width/height/fps/seconds/sourceDuration
- `hardware`: `note` (kết quả probe), `hwaccels`, `availableHardwareEncoders`, `softwareEncoders`
- `metrics` (trong mỗi scenario): `elapsedMs`, `frames`, `avgFps`, `lastFps`, `encoder`, `encoderHardware`, `encoderRequested`, `decoder`, `smartRender`, `smartRenderReason`, `videoMode`, `audioMode`, `directRemux`, `filterThreads`, `encoderThreads`, `threadsAuto`, `fallbackReason`, `hardwareAcceleration`, `resources` (mẫu CPU%/RAM/RSS thật trên Windows/Linux, RSS trên macOS, GPU/VRAM khi có `nvidia-smi`; trường không lấy được ghi trong `notes`), `gpuCompositorRequested`/`gpuCompositorFallback` (đường CPU có ghi nhận yêu cầu/fallback GPU). Với GPU pipeline có thêm `compositor`, `gpuAdapter`, `pipeline`. Mỗi scenario cũng có `name`, `description`, `status` (`ok`/`error`/`skipped`), `wallMs`, `outputBytes`, `config` (ExportOptions rút gọn), `error`/`reason` nếu có.
- Ghi chú lịch sử: bảng 4.1 được đo trước khi bổ sung `resources` và 3 scenario GPU compositor nên không có các cột/trường đó; bảng 4.3 có `resources` và `gpu_compositor_pipeline`.

## 4. Kết quả đo thực tế

### 4.1 Đã đo thật trên GitHub Actions (`ubuntu-latest`, CPU phần mềm)

> Đây là lần chạy lịch sử của workflow Export Benchmark tại thời điểm đó (chạy trên `ubuntu-latest`); workflow hiện tại chạy trên `windows-latest`. Báo cáo gốc: run #51356693353.

- Workflow run: **Export Benchmark #51356693353** (commit `ead9c82`, 2026-12-23), `workflow_dispatch`: `width=1280`, `height=720`, `fps=30`, `seconds=1.5`.
- Máy: GitHub-hosted `ubuntu-latest` (CPU ảo hoá, software-only — không có GPU/encoder phần cứng), FFmpeg cài từ apt; auto thread plan báo `encoderThreads=4`, `filterThreads=2` (4 luồng logic).
- Media nguồn: `testsrc2` 1280×720 @30fps + `sine` 1.5s (45 frame). Đây là **một lần chạy mẫu ngắn** trên runner chia sẻ, không đại diện cho mọi máy; không so với binary phiên bản cũ.

| Scenario | Status | Wall (ms) | FFmpeg elapsed (ms) | Avg FPS | Encoder | Audio mode | Output (bytes) | Ghi chú |
| --- | --- | ---: | ---: | ---: | --- | --- | ---: | --- |
| `smart_render_copy` | ok | 121 | 80 | 559.99 | `copy` | `copy` (directRemux=true) | 1,046,807 | |
| `h264_software_auto` | ok | 947 | 811 | 55.47 | `libx264` | `encode` (AAC) | 516,440 | |
| `h264_threads2_limited` | ok | 1072 | 1032 | 43.62 | `libx264` | `encode` (AAC) | 516,439 | |
| `h264_veryfast` | ok | 611 | 566 | 79.47 | `libx264` | `encode` (AAC) | 459,610 | |
| `h265_software_auto` | ok | 1237 | 1197 | 37.58 | `libx265` | `encode` (AAC) | 455,416 | |
| `smart_copy_with_audio_mix` | ok | 129 | 128 | 350.50 | `copy` | `encode` (mix audio gốc + nhạc) | 1,059,711 | |
| `h264_hardware_optional` | skipped | — | — | — | — | — | — | Lý do: "Không có encoder phần cứng H.264 khả dụng trên máy này (probe thất bại hoặc FFmpeg không hỗ trợ)"; FFmpeg báo 7 hwaccel, probe 8 encoder phần cứng, 0 khả dụng |

> **Vì sao bảng 4.1 thiếu 3 scenario GPU compositor:** lần chạy #51356693353 ở commit `ead9c82` diễn ra **trước khi** `gpu_compositor_pipeline`, `gpu_compositor_hardware_optional`, `gpu_compositor_audio_mix` được thêm vào harness (và trước `h264_hw_decode_optional` được thêm sau đó). Kết quả GPU compositor trên máy phát triển ở mục 4.3 và 4.4; không điền số cho lần chạy CI cũ.

Nhận xét có kiểm chứng trong lần chạy này (quy mô nhỏ, một lần đo, không phóng đại):
- **Direct remux** (`smart_render_copy`): 121ms wall cho 1.5s video, không re-encode cả video lẫn audio AAC (`videoMode=copy`, `audioMode=copy`, `directRemux=true`).
- Video stream-copy + trộn audio (`smart_copy_with_audio_mix`) nhanh hơn render đầy đủ ở lần đo này (129ms vs 947ms, cỡ ~7×) vì chỉ encode lại audio; đây là một mẫu ngắn trên runner chia sẻ, không phải kết luận tổng quát.
- `h264_software_auto` nhanh hơn cấu hình giới hạn 2 luồng `h264_threads2_limited` ở lần đo này (~12% wall: 947ms vs 1072ms; FFmpeg elapsed 811ms vs 1032ms ≈ 21%) trên 45 frame. Kết quả này **không lặp lại** trên máy phát triển ở mục 4.3 (2 luồng nhanh hơn auto trên clip 20 frame) — xem ghi chú mục 4.3.

### 4.2 Mẫu bảng cho máy khác (chưa điền)

> Bảng mẫu để điền khi chạy trên máy khác. Máy phát triển đã có số đo thật ở mục 4.3 (Quadro K600); các ô dưới đây không phải kết quả và không nên hiểu là "chưa chạy ở đâu cả".

| Scenario | Platform/CPU/GPU | Thời gian (ms) | Avg FPS | Encoder | Decoder | Ghi chú |
| --- | --- | --- | --- | --- | --- | --- |
| smart_render_copy | (máy khác — chưa điền; máy phát triển xem 4.3) | | | copy | copy | |
| h264_software_auto | (máy khác — chưa điền; máy phát triển xem 4.3) | | | libx264 | software/hw | |
| h264_threads2_limited | (máy khác — chưa điền; máy phát triển xem 4.3) | | | libx264 | software/hw | |
| h264_veryfast | (máy khác — chưa điền; máy phát triển xem 4.3) | | | libx264 | | |
| h265_software_auto | (máy khác — chưa điền; máy phát triển xem 4.3) | | | libx265 | | |
| smart_copy_with_audio_mix | (máy khác — chưa điền; máy phát triển xem 4.3) | | | copy | copy | |
| h264_hw_decode_optional | (máy khác — chưa điền; máy phát triển xem 4.3) | | | tùy máy | d3d11va/cuda/... | |
| h264_hardware_optional | (máy khác — chưa điền; máy phát triển xem 4.3) | | | tùy máy | | |

### 4.3 Đã đo thật trên máy phát triển (Windows 11, Xeon E3-1220 V2, NVIDIA Quadro K600 driver 472.12, Vulkan)

Cấu hình benchmark: `QCUT_BENCH_WIDTH=640`, `HEIGHT=360`, `FPS=25`, `SECONDS=0.8`; báo cáo gốc ghi `version=1.0.7` (đo trước khi bump 1.0.8) trên `windows-x64`; FFmpeg 6.1.1 local (`ffmpeg version 6.1.1-essentials_build-www.gyan.dev`, không đối chiếu byte-for-byte với binary `eugeneware/ffmpeg-static b6.1.1` mà CI Standard đóng gói), `gpuCompositor` chạy thật trên Quadro K600 qua Vulkan `hardware=true`. Đây là clip rất ngắn (20 frame) nên thời gian khởi động tiến trình/độ nhiễu chiếm tỉ trọng lớn, không đại diện cho clip dài.

| Scenario | Status | Wall (ms) | FFmpeg elapsed (ms) | Avg FPS | Encoder | Decoder | Audio mode | Output (bytes) | Tài nguyên đo được |
| --- | --- | ---: | ---: | ---: | --- | --- | --- | ---: | --- |
| `smart_render_copy` | ok | 372 | 297 | — | `copy` | `copy` | `copy` (directRemux) | 144,232 | GPU peak 44%, VRAM 640 MB |
| `h264_software_auto` | ok | 790 | 604 | 33.09 | `libx264` | `software` | `encode` | 86,764 | CPU avg 99%, GPU peak 92%, VRAM 635 MB |
| `gpu_compositor_pipeline` | ok | 1215 | 636 | 31.44 | `libx264` | `software` | `encode` | 86,692 | `compositor=wgpu`, adapter Quadro K600; CPU avg 100%, GPU peak 31%, VRAM 674 MB |
| `h264_threads2_limited` | ok | 580 | 555 | 36.03 | `libx264` | `software` | `encode` | 86,764 | CPU avg 96.59% |
| `h264_veryfast` | ok | 769 | 743 | 26.90 | `libx264` | `software` | `encode` | 79,377 | CPU avg 99.32% |
| `h265_software_auto` | ok | 896 | 865 | 23.11 | `libx265` | `software` | `encode` | 77,678 | CPU avg 90%, GPU peak 15% |
| `smart_copy_with_audio_mix` | ok | 256 | 253 | — | `copy` | `copy` | `encode` | 150,911 | |
| `h264_hw_decode_optional` | ok | 1112 | 781 | 25.59 | `libx264` | `d3d11va` | `encode` | 86,645 | CPU avg 86.14% |
| `h264_hardware_optional` | skipped | — | — | — | — | — | — | — | FFmpeg 6.1.1 local: probe `h264_nvenc` thất bại (cần NVENC 12.1, máy có 11.1) |

**Ghi chú hiệu năng (trung thực với số đo):** ở bảng 4.3, `h264_threads2_limited` (2 luồng) có wall 580ms / elapsed 555ms, **nhanh hơn** `h264_software_auto` (790ms / 604ms) trên cùng clip 20 frame — ngược với bảng 4.1 (auto nhanh hơn ~12% wall trên 45 frame ở runner Ubuntu). Cả hai đều là một lần đo clip rất ngắn, chịu ảnh hưởng thời gian khởi động tiến trình và jitter; **không đủ cơ sở kết luận** auto luôn nhanh hay chậm hơn 2 luồng. Trên clip dài hơn (30s, trung vị 5 lần ở mục 4.4), `h264_software_auto` lại nhanh hơn `h264_threads2_limited` trên máy phát triển; vẫn chỉ là một cấu hình máy/clip.

**Kiểm chứng nhánh Legacy GPU — bước 1: FFmpeg 5.1.2** (cùng benchmark 640×360/25fps/0.8s, FFmpeg 5.1.2 có NVENC khả dụng trên driver API 11.1; sau khi đo đã khôi phục FFmpeg 6.1.1 local):
- `h264_hardware_optional`: `ok`, wall 606ms, FFmpeg elapsed 582ms, avg 34.37 fps, `encoder=h264_nvenc`, `encoderHardware=true`, `decoder=cuda`, audio encode AAC, output 100,705 bytes; CPU avg 76.79%, GPU peak 10%, VRAM 470 MB.
- `h264_hw_decode_optional`: `ok`, wall 902ms, elapsed 637ms, avg 31.39 fps, `encoder=h264_nvenc`, `decoder=cuda`, output 100,705 bytes; CPU avg 86.61%.
- `hevc_nvenc` thất bại trên Quadro K600 (Kepler không hỗ trợ HEVC encode) — đúng phần cứng, app tự fallback CPU.
- **GPU compositor + encoder phần cứng** (`gpuCompositor=true`, FFmpeg 5.1.2 NVENC API 11.1): `gpu_compositor_hardware_optional` `ok`, wall 1572ms, `compositor=wgpu`, `encoder=h264_nvenc`, `encoderHardware=true`, `decoder=cuda`, avg 25.21 fps; self-test `gpu_compositor_hardware_optional` pass (`compositor=wgpu · encoder=h264_nvenc · decoder=cuda · 1.00s video+audio`). `gpu_compositor_pipeline` (encode phần mềm `libx264`, decode software) `ok`, wall 1239ms, avg 27.71 fps.

**Kiểm chứng nhánh Legacy GPU — bước 2: đúng binary Legacy GPU 6.1.1 + `nv-codec-headers sdk/11.1` đóng gói** (tải artifact `ffmpeg-legacy-win64` từ CI run `51570098038`, `ffmpeg version 6.1.1` built gcc 16.2.0 MSYS2, thay vào `tools/ffmpeg` local rồi khôi phục FFmpeg 6.1.1 local gyan sau khi đo; cùng benchmark 640×360/25fps/0.8s):
- Probe trực tiếp 5 frame lavfi: `h264_nvenc` **exit 0**; `hevc_nvenc` lỗi `No capable devices found` (Kepler không hỗ trợ HEVC encode); `av1_nvenc` không có trong build (`Unknown encoder`).
- Self-test: `export_hardware_probe` báo `hwaccels=[cuda]`, encoder khả dụng `[h264_nvenc]`; `hardware_export_optional` pass (`h264_nvenc`, 598ms); `gpu_compositor_hardware_optional` pass (`compositor=wgpu`, `encoder=h264_nvenc`, `decoder=cuda`, 1.00s video+audio); `gpu_compositor_audio_mix` pass.
- Benchmark: `h264_hardware_optional` `ok` wall 669ms / elapsed 645ms / avg 31.0 fps (`h264_nvenc`, `decoder=cuda`); `h264_hw_decode_optional` `ok` wall 633ms / elapsed 606ms / avg 32.99 fps; `gpu_compositor_hardware_optional` `ok` wall 1085ms / elapsed 569ms / avg 35.14 fps (`compositor=wgpu`, `h264_nvenc`, `cuda`); `gpu_compositor_audio_mix` `ok` wall 683ms / elapsed 344ms / avg 58.11 fps (`compositor=wgpu`, `libx264`).
- Lưu ý: chưa có trung vị 30s cho binary Legacy 6.1.1 đóng gói; bảng 4.4 chạy bằng FFmpeg 6.1.1 local gyan nên 2 scenario phần cứng bị `skipped`.
- **GPU compositor + audio mix** (FFmpeg 6.1.1 local, chỉ self-test ở bước 4.3; benchmark `gpu_compositor_audio_mix` có số ở 4.4): `gpu_compositor_audio_mix` pass — voiceover ducking + nhạc nền (loop/fade/ducking) + audio gốc → AAC, 1.00s video+audio. Self-test `gpu_compositor_timeline_clips` pass (2 clip → 0.80s video+audio).

### 4.4 Trung vị 5 lần chạy `QCUT_BENCH_SECONDS=30` (máy phát triển)

- Cấu hình chạy: `QCUT_BENCH_WIDTH=640`, `HEIGHT=360`, `FPS=25`, `SECONDS=30` (750 frame), lặp **5 lần**; báo cáo gốc `C:\Users\quyet\AppData\Local\Temp\opencode\bench-30s\run{1..5}.json`, cả 5 lần `exit=0`, `ok=true`, `version=1.0.8` (binary build local từ working tree 1.0.8, chưa có run CI cho 1.0.8).
- Máy: Windows 11, Xeon E3-1220 V2, NVIDIA Quadro K600 driver 472.12 (Vulkan `hardware=true`), FFmpeg local `ffmpeg version 6.1.1-essentials_build-www.gyan.dev`. Nguồn: `testsrc2` 640×360 @25fps + `sine` 30s.
- Giá trị trong bảng là **trung vị** của 5 lần (wall, FFmpeg elapsed, avgFps, output bytes). Các scenario phần cứng bị `skipped` vì FFmpeg 6.1.1 local gyan probe `h264_nvenc` thất bại trên K600 (cần NVENC 12.1, máy có 11.1); chưa có trung vị 30s cho FFmpeg 5.1.2 hoặc binary Legacy 6.1.1 đóng gói (hardware của binary Legacy 6.1.1 mới có mẫu 0.8s ở 4.3).

| Scenario | Status | Wall median (ms) | FFmpeg elapsed median (ms) | Avg FPS median | Encoder / Decoder | Output median (bytes) | Ghi chú |
| --- | --- | ---: | ---: | ---: | --- | ---: | --- |
| `smart_render_copy` | ok (5/5) | 288 | 229 | — | `copy` / `copy` | 5,463,973 | direct remux video+audio AAC |
| `h264_software_auto` | ok (5/5) | 6265 | 6036 | 124.25 | `libx264` / `software` | 3,018,300 | auto thread plan |
| `gpu_compositor_pipeline` | ok (5/5) | 9750 | 9249 | 81.09 | `libx264` / `software` | 3,015,380 | `compositor=wgpu`, adapter Quadro K600 |
| `gpu_compositor_hardware_optional` | skipped | — | — | — | — | — | không có encoder H.264 phần cứng khả dụng trên FFmpeg 6.1.1 local |
| `h264_threads2_limited` | ok (5/5) | 7563 | 7539 | 99.48 | `libx264` / `software` | 3,008,173 | `threads=2` |
| `h264_veryfast` | ok (5/5) | 6092 | 6069 | 123.58 | `libx264` / `software` | 2,786,217 | preset `veryfast` |
| `h265_software_auto` | ok (5/5) | 15531 | 15391 | 48.73 | `libx265` / `software` | 2,510,042 | preset `medium` |
| `smart_copy_with_audio_mix` | ok (5/5) | 1454 | 1450 | — | `copy` / `copy` | 5,703,909 | video copy + audio encode AAC |
| `gpu_compositor_audio_mix` | ok (5/5) | 8429 | 7841 | 95.65 | `libx264` / `software` | 3,191,153 | `compositor=wgpu`, audio gốc + nhạc nền |
| `h264_hw_decode_optional` | ok (5/5) | 8424 | 7948 | 94.37 | `libx264` / `d3d11va` | 2,988,220 | decode HW d3d11va, encode CPU |
| `h264_hardware_optional` | skipped | — | — | — | — | — | không có encoder H.264 phần cứng khả dụng trên FFmpeg 6.1.1 local |

Nhận xét từ trung vị 4.4 (chỉ trên máy/cấu hình này):
- `h264_software_auto` nhanh hơn `h264_threads2_limited`: wall 6265ms vs 7563ms (auto nhanh hơn ~17% wall; elapsed 6036ms vs 7539ms, ~20% nhanh hơn), tức trên clip 30s kết quả cùng chiều với bảng 4.1 và ngược với mẫu 20 frame ở 4.3.
- `smart_render_copy` (288ms wall cho 30s) và `smart_copy_with_audio_mix` (1454ms) nhanh hơn các đường re-encode ở cùng clip do không encode lại video.
- `gpu_compositor_pipeline` (9750ms wall / 81.09 fps) **chậm hơn** `h264_software_auto` (6265ms / 124.25 fps) trên cấu hình này; GPU pipeline hiện vẫn upload/download frame qua pipe CPU và composite bằng wgpu nên chưa chứng minh nhanh hơn filter CPU.
- Chưa đo trung vị 30s cho nhánh Legacy GPU FFmpeg 5.1.2 (phần cứng NVENC) hoặc binary Legacy 6.1.1 đóng gói; các số hardware hiện có mẫu 0.8s ở 4.3 (cả FFmpeg 5.1.2 và binary Legacy 6.1.1 đóng gói).

## 5. Giới hạn

- Chỉ đo thời gian export, frame, fps, kích thước file, backend thực tế và tài nguyên hệ thống lấy mẫu trong lúc encode (CPU%/RAM/RSS; GPU%/VRAM khi có `nvidia-smi`). **Không đo** disk I/O và không bịa số khi hệ điều hành/GPU không cung cấp được chỉ số.
- Bảng 4.1 và 4.3 là các lần đo ngắn (45 frame / 20 frame) một lần; mục 4.4 là trung vị 5 lần chạy 30s (750 frame) nhưng chỉ ở 640×360 @25fps trên một máy phát triển, chưa có trung vị cho nhánh Legacy GPU 5.1.2 hay binary Legacy 6.1.1 đóng gói (binary Legacy 6.1.1 đã được kiểm chứng hardware encode thật với mẫu 0.8s ở 4.3).
- Không so sánh với binary phiên bản cũ (không lưu binary cũ trong repo). Cột `h264_threads2_limited` giúp tái lập khác biệt cấu hình luồng trên cùng engine.
- Thời gian phụ thuộc mạnh vào CPU/GPU/FFmpeg build; luôn ghi rõ cấu hình máy khi đối chiếu.
