# IMPLEMENTATION PLAN & TRẠNG THÁI — Export Engine

## 1. Trạng thái theo phase

| Phase | Hạng mục | Trạng thái | Ghi chú |
| --- | --- | --- | --- |
| 0 | Audit mã nguồn, tài liệu `docs/export/*` | **Hoàn thành** | 5 tài liệu; nêu rõ sai lệch version 1.0.7 vs 1.0.3 |
| 1 | Export Foundation | **Hoàn thành (một phần)** | `src/export/mod.rs` (`ExportEngine`), `config.rs` (preset, thread plan), `progress.rs`, tách khỏi UI; worker gọi `ExportEngine::run`. Chưa có scheduler đa job song song (worker vẫn tuần tự 1 job — giữ nguyên để tránh tranh chấp GPU/CPU và thay đổi hành vi). |
| 2 | Hardware Detection | **Hoàn thành** | Probe thật encoder bằng encode thử; parse `-hwaccels`/`-encoders`; cache; `select_encoder` + fallback; UI hiển thị kết quả probe chạy nền. |
| 3 | Hardware Decoding & Encoding | **Hoàn thành về mã nguồn, chưa test phần cứng vật lý (bỏ qua theo yêu cầu)** | `-hwaccel` theo media; encoder NVENC/QSV/AMF/VideoToolbox/VAAPI; VAAPI `hwupload`; fallback CPU có ghi lý do; software libx264/libx265 + preset/profile/GOP/B-frame/threads. Hỗ trợ thêm **AV1** (`libsvtav1`/`libaom-av1` hoặc hardware AV1, probe thật) và **H.265 10-bit main10** (libx265 phần mềm); self-test optional `export_av1_10bit_optional`. Kiểm chứng phần mềm qua CI self-test; hardware chỉ chạy khi probe tìm thấy và có check optional. |
| 4 | GPU Compositing (wgpu/WGSL) | **Đã triển khai + nối vào export dạng tuỳ chọn (`gpuCompositor`); kiểm chứng thật** | `src/export/gpu_compositor.rs`: wgpu 0.19 + WGSL, texture RGBA nhiều lớp, vị trí/kích thước/xoay/lật/opacity, brightness/contrast/saturation, alpha blend source-over, đọc kết quả RGBA; tham chiếu CPU bilinear parity (`maxDiff=1, avgDiff=0.02`), tự chọn adapter thật (Quadro K600 Vulkan discrete-gpu hardware=true), fallback adapter/WARP báo đúng `hardware=false`. `src/export/gpu_pipeline.rs`: pipeline đa luồng FFmpeg decode → `sync_channel(4)` → wgpu composite → `sync_channel(4)` → FFmpeg encode + audio gốc, bật bằng `ExportOptions.gpu_compositor` (checkbox tab Xuất); phạm vi v1: 1 lớp video identity, phụ đề cứng/text/ảnh theo thời gian layer, FPS gốc, 8-bit H.264/H.265, không glass/overlay/nhạc/lồng tiếng; **hỗ trợ timeline đã cắt EDL** (decode từng clip `-ss/-t` + concat filter, audio gốc ghép clip; nhiều clip dùng decode CPU), không đủ điều kiện thì tự fallback filter CPU (`gpuCompositorFallback`). Kiểm chứng local: selftest `gpu_compositor_pipeline` pass (Quadro K600, 1.00s video+audio), `gpu_compositor_timeline_clips` pass (2 clip → 0.80s video+audio), benchmark `gpu_compositor_pipeline` `compositor=wgpu`. Chưa phải đường mặc định, chưa có zero-copy. |
| 5 | Memory Optimization / Zero-copy | **Chưa triển khai** | GPU compositor hiện upload texture từ CPU và đọc kết quả về CPU (Level 3/4); không có native surface sharing (CUDA/D3D11/VAAPI/VideoToolbox ↔ encoder) và GPU memory pool; xem mức zero-copy trong `EXPORT_ARCHITECTURE.md`. |
| 6 | Advanced Rendering | **Một phần** | Smart Render giai đoạn 1: stream-copy toàn bộ video khi an toàn (`smart_render.rs`, có test + self-test). Giai đoạn 2: direct remux copy cả audio AAC khi không mix/volume/nhạc/lồng tiếng (self-test `smart_render_copy` kiểm tra `directRemux=true`, `audioMode=copy`). Hybrid/keyframe segment rendering theo từng đoạn: **chưa**. Audio: giữ pipeline trộn hiện có (đã có batch 48, delay mẫu, ducking); chưa tối ưu thêm. |
| 7 | Production Integration | **Hoàn thành (một phần)** | UI modal Xuất: thẻ Engine & phần cứng, preset nhanh, fields mới, checkbox GPU compositor, metrics trong lịch sử job. Self-test mở rộng: `export_hardware_probe`, `smart_render_copy`, `hardware_export_optional`, `export_fallback_reason`, `export_benchmark_smoke`, `timeline_video_clip_export`, `gpu_compositor_parity`, `gpu_compositor_pipeline`, kiểm tra metrics trong `render_export`. Benchmark harness `--benchmark` + smoke test CI; đã đo benchmark/hardware thật local trên Quadro K600 (Standard FFmpeg 6.1.1 + Legacy NVENC SDK 11.1) — xem `BENCHMARK.md` mục 4.3, `HARDWARE_COMPATIBILITY.md`. Chưa test vật lý trên GPU khác (Intel/AMD/Apple). |

## 1b. Bổ sung theo yêu cầu người dùng: cắt/xoá từng đoạn video ngay trên timeline

| Hạng mục | Trạng thái | Ghi chú |
| --- | --- | --- |
| EDL clip video trên track Video | **Hoàn thành** | `VideoClip` trong `Project`, draw filmstrip từng clip, chọn clip, bảng phải "Clip video" |
| Cắt clip tại đầu phát (`S` / Scissors / menu chuột phải) | **Hoàn thành** | `split_video_clip_at`; clip liền kề vẫn giữ đường fast-path |
| Xoá clip / xoá đầu→phát / xoá phát→cuối / nhân bản | **Hoàn thành** | Ripple toàn timeline, giữ đồng bộ segment/layer/music, toast + undo tự động |
| Menu chuột phải trên clip video | **Hoàn thành** | `video_ctx_menu` (cắt tại vị trí, xoá đoạn này, xoá đầu/cuối, nhân bản) |
| Preview + audio preview + export theo clip | **Hoàn thành về mã nguồn, kiểm chứng qua CI self-test/unit tests** | `source_at_timeline`, `timeline_duration`, render multi-input concat; chưa test bằng mắt do không có GUI/FFmpeg cục bộ |
| ASR/OCR sau khi đã cắt video | **Chưa map** | Nhận dạng vẫn chạy trên media gốc theo thời gian nguồn; nên nhận dạng trước khi cắt hoặc nhận dạng lại sau khi đặt lại video |

## 2. Thay đổi mã nguồn chính

- Thêm: `src/export/mod.rs`, `src/export/config.rs`, `src/export/hardware.rs`, `src/export/progress.rs`, `src/export/smart_render.rs`, `src/export/benchmark.rs`, `src/export/sysinfo.rs`, `docs/export/BENCHMARK.md`, `.github/workflows/benchmark.yml`.
- Sửa:
  - `src/main.rs`: khai báo `mod export`; thêm cờ CLI `--benchmark [report.json]`.
  - `src/model.rs`: `ExportOptions` thêm `preset`, `profile`, `gop`, `bframes`, `threads`, `hardware_encoder`, `bit_depth` (serde default, tương thích ngược); `Project.video_clips` (EDL timeline).
  - `src/render.rs`: dùng smart_render quyết định copy; dò hardware + chọn encoder thật; probe decoder; `thread_plan`; preset/profile/GOP/B-frame/threads; progress tracker fps/ETA; fallback ghi lý do; metrics JSON.
  - `src/worker.rs`: gọi `ExportEngine::run`.
  - `src/app.rs`: `hw_caps`/`hw_probe_target` + `ensure_hw_probe()` thread nền.
  - `src/app/studio_extra.rs`: UI engine/phần cứng, preset nhanh, tuỳ chọn encoder, metrics lịch sử xuất.
  - `src/selftest.rs`: check mới + metrics assertions.
  - `README.md`: mô tả engine/giới hạn.
- Không thêm dependency mới; không đổi `Cargo.lock` (trừ phiên bản 1.0.7 đã bump trước đó); không đổi schema DB/project.

## 3. Việc còn lại (remaining work)

1. Chạy CI self-test trên Windows/Linux/macOS để xác nhận biên dịch + pipeline phần mềm + Smart Render + trim; kiểm tra job `release`.
2. Test vật lý hardware trên các GPU trong ma trận (NVENC/QSV/AMF/VideoToolbox/VAAPI): **bỏ qua theo yêu cầu người dùng**; ma trận giữ trạng thái Untested.
3. Chạy `qcut-studio --benchmark report.json` trên máy thật để điền số vào `BENCHMARK.md` (harness + smoke CI đã có); đo thêm CPU/GPU/RAM/VRAM/disk I/O nếu bổ sung công cụ.
4. ~~Cân nhắc GPU compositor wgpu + parity tests~~ — **đã triển khai** `wgpu` 0.19 + WGSL, parity test, và pipeline export tuỳ chọn `gpuCompositor=true` (`src/export/gpu_pipeline.rs`) đã kiểm chứng local.
5. Hybrid Smart Rendering theo đoạn/keyframe cho timeline có nhiều đoạn không hiệu ứng.
6. Tối ưu subtitle burn-in (tránh PNG full-frame lặp lại) và audio mix (giảm WAV trung gian).
7. Hardware rate control chất lượng cao (CQ/CQP) theo từng encoder thay vì bitrate heuristic.
8. ~~AV1 output path & 10-bit pipeline~~ — **đã triển khai**: AV1 qua `libsvtav1`/`libaom-av1`/hardware AV1 đã probe; H.265 10-bit main10 qua libx265 phần mềm (có self-test optional).
