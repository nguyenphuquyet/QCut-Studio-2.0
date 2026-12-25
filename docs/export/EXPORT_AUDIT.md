# EXPORT AUDIT — QCut Studio

> **NHÃN ẢNH CHỤP LỊCH SỬ (baseline trước thay đổi):** Nội dung tài liệu này là bản kiểm kê ban đầu tại commit nền `e8242f6` (khi đó `Cargo.toml` = 1.0.7), **không phải mô tả hiện trạng 1.0.10**. Các mục về CI 3 nền tảng, thiếu GPU compositing/zero-copy, thiếu direct remux/10-bit/tài nguyên... được giữ lại làm mốc lịch sử; trạng thái hiện tại xem `IMPLEMENTATION_PLAN.md`, `HARDWARE_COMPATIBILITY.md`, `EXPORT_ARCHITECTURE.md`, `BENCHMARK.md`. Version hiện tại theo `Cargo.toml` là **1.0.10**.

## 0. Phạm vi & sai lệch phiên bản

- Tài liệu kiểm kê trên working tree tại thời điểm audit (`D:\QCut-Studio-2.0`, commit nền `e8242f6`).
- **Sai lệch phiên bản:** prompt yêu cầu baseline `1.0.3`, nhưng `Cargo.toml` thực tế là **`1.0.7`** (đã được bump ở lần push trước cùng cờ release `v1.0.7`). Theo quy tắc "không tự ý đổi version", phiên bản được giữ nguyên `1.0.7`.
- Không có thay đổi nào của người dùng bị ghi đè; mọi thay đổi nằm trên nhánh `main` và được commit tuần tự.

## 1. Kiến trúc ứng dụng (thực tế từ mã nguồn)

| Thành phần | Vị trí | Vai trò |
| --- | --- | --- |
| Entry point | `src/main.rs` | Khởi tạo theme, SQLite `Db`, `worker::start_worker`, chạy eframe/egui; hỗ trợ `--self-test` headless |
| UI | `src/app.rs`, `src/app/ui_shell.rs`, `src/app/ui_studio.rs`, `src/app/studio_extra.rs` | egui; dashboard, studio, timeline (cắt/xoá clip video trực tiếp), modal Xuất video (`tab_export`) |
| Dữ liệu | `src/db.rs` | SQLite `studio.sqlite`: projects, versions, jobs, settings (API key mã hóa AES-GCM), presets, links |
| Hàng đợi tác vụ | `src/worker.rs` | Một worker thread (`qcut-worker`, stack 128MB) lấy job `queued` → `execute()` → cập nhật progress/result/error |
| Xuất video (control plane mới) | `src/export/` | `ExportEngine`, `config`, `hardware`, `progress`, `smart_render` (không phụ thuộc egui) |
| Xuất video (FFmpeg graph) | `src/render.rs::render` | Dựng `filter_complex`, gọi FFmpeg/FFprobe, kiểm tra đầu ra, lưu file |
| Chỉnh âm thanh xuất | `src/render.rs::mix_dubbing`, `audio_timeline` (`src/model.rs`) | Trộn lồng tiếng nhiều batch, ducking, nhạc nền, fade |
| Cắt/xoá clip video trên timeline | `Project.video_clips` + `split_video_clip_at`, `ripple_delete_timeline_range`, render multi-input concat | Ripple toàn timeline, export theo EDL |
| Preview | `src/video_frames.rs`, `src/audio_play.rs`, `src/preview.rs` | FFmpeg rawvideo/rawaudio → texture/rodio; SVG raster bằng resvg |
| Nhận dạng / OCR / Dịch / TTS | `src/asr.rs`, `src/ocr.rs`, `src/translation.rs`, `src/tts.rs`, `tools/whisper/whisper_worker.py` | faster-whisper qua Python, RapidOCR + ONNX Runtime động, AI providers, Piper |
| Cập nhật | `src/update.rs` | Kiểm tra `/api/latest`, tải bộ cài, SHA-256 |
| Self-test | `src/selftest.rs` | Chạy headless trên gói staged trong CI |

Workspace: một crate nhị phân duy nhất `qcut-studio` (`Cargo.toml`, edition 2021, `vendor/rapidocr-core` là path dependency duy nhất). Không có crate con nào khác.

## 2. Luồng xuất video hiện tại

```
UI (tab_export / auto pipeline)
  └─ enqueue_for(p, "export", { options, project? })
        └─ db.enqueue(): lưu version "Trước Auto export", snapshot project vào payload
              └─ worker thread: execute("export")
                    └─ ExportEngine::run(db, &frozen_project, &options, job_id)
                          └─ render::render(db, p, o, job_id) -> Result<JSON>
                                ├─ resolve_tools(settings) -> ffmpeg, ffprobe
                                ├─ smart_render::decide_stream_copy(...) -> copy_video?
                                ├─ hardware::detect_cached(ffmpeg) -> probe encoder thật
                                ├─ hardware::select_encoder(...) -> encoder + fallback reason
                                ├─ hardware::probe_decode(...) -> hwaccel cho media nguồn
                                ├─ config::thread_plan(...) -> filter/encoder threads
                                ├─ dựng filter_complex:
                                │    video layers (scale/crop/rotate/flip/opacity/blend),
                                │    glass (gblur + alphaextract + alphamerge),
                                │    subtitle burn-in (PNG concat + overlay),
                                │    overlay (loop + blend mode), text/image (resvg SVG -> PNG)
                                ├─ mix_dubbing() (nhiều batch WAV) + original audio + ducking + music
                                ├─ soft subtitle: ghi SRT + -c:s mov_text
                                ├─ FFmpeg chạy encode (hardware hoặc libx264/libx265)
                                │    -progress pipe:1 -> progress + step (fps/ETA)
                                ├─ fallback CPU nếu encoder phần cứng lỗi khi chạy
                                ├─ FFprobe kiểm tra output (stream audio, duration)
                                └─ lưu file (export_dir hoặc assets), trả JSON + metrics
```

## 3. Tích hợp FFmpeg (bằng chứng)

- Ứng dụng dùng **FFmpeg CLI + FFprobe CLI** (tiến trình con qua `process::hidden_command`, ẩn console trên Windows). **Không** liên kết `libavcodec/libavformat/libavfilter/libavutil/libswscale/libswresample` và không dùng `ffmpeg-next`.
- FFmpeg/FFprobe static được CI tải từ `eugeneware/ffmpeg-static` release `b6.1.1` vào `tools/ffmpeg/` (`FFMPEG_STATIC_BASE` trong `.github/workflows/build.yml`).
- ONNX Runtime (RapidOCR) là thư viện động riêng, không liên quan pipeline xuất video.
- Mọi thao tác video/audio trong xuất đều đi qua một tiến trình `ffmpeg` duy nhất với `-filter_complex` (trừ `mix_dubbing` sinh các WAV trung gian bằng các tiến trình FFmpeg nhỏ trước khi trộn).

## 4. Kiểm kê tính năng xuất hiện có (phải giữ nguyên)

1. **Video nhiều lớp:** lớp video gốc (fit: contain/cover/fill/none, flip H/V, rotation, opacity, scale, vị trí), lớp `glass` (blur bằng `gblur` + alpha mask), lớp `text`/`subtitle`/`image` (raster SVG bằng resvg → PNG), lớp `overlay` (video/image lặp `-stream_loop -1` + blend mode).
2. **Phụ đề:** burn-in (hard) bằng chuỗi PNG theo từng khoảng thời gian + ffconcat overlay; track mềm (soft) `mov_text`; không xuất.
3. **Âm thanh:** tiếng gốc (volume, ducking theo lời lồng), giọng lồng tiếng (mix từng batch ≤48 file WAV, delay mẫu chính xác), nhạc nền (loop, fade in/out, delay, ducking), mix mode `original/voiceover/dub`, chuẩn hóa 48 kHz, `apad,atrim=duration`, encode AAC.
4. **Xuất:** H.264/H.265, CRF hoặc bitrate, độ phân giải/fps tùy chọn, hardware encoder ưu tiên (nếu có) + fallback CPU, phụ đề hard/soft/none, bật/tắt từng thành phần, lưu vào thư mục xuất hoặc `assets`.
5. **Smart Render (stream copy):** khi chỉ có lớp video gốc ở dạng identity, cùng codec/kích thước/fps/canvas → `-c:v copy` (audio vẫn encode lại AAC).
6. **Quản lý job:** tuần tự 1 worker, snapshot project lúc enqueue, cancel qua DB (`process::guard` kill FFmpeg), retry, lịch sử job, resume cho recognition/translation/dubbing.
7. **Kiểm tra đầu ra:** FFprobe kiểm tra stream audio khớp và duration sai số ≤ `1/fps + 1024/48000`.
8. **Tự động toàn bộ:** Nhận dạng → Dịch → Lồng tiếng → Xuất.

## 5. Quản lý tiến độ / lỗi / file tạm (baseline trước thay đổi này)

- Progress: chỉ đọc `out_time_us=` từ `-progress pipe:1`, cập nhật `progress` (%).
- Temp: `data/render-<job>-<uuid>/` chứa PNG/SVG/ffconcat/filter.txt/mix WAV; dọn cuối hàm; file `.qcut-<job>.part.mp4` xóa nếu lỗi.
- Lỗi: chuỗi lỗi FFmpeg (tail 3000 ký tự) trả về job; API key bị redact.
- Chưa có: fps, frame, ETA, encoder/decoder backend trong metrics; chưa có probe thật cho hardware encoder (chỉ tìm chuỗi trong `ffmpeg -encoders`); chưa dùng hardware decode; chưa có VAAPI/VideoToolbox trong danh sách tự chọn; chưa có preset/profile/GOP/B-frame/thread tùy chỉnh.

## 6. Đóng gói & CI

- `.github/workflows/build.yml`: build Windows (MSI WiX + NSIS + portable zip), Linux (tar.gz), macOS arm64/x86_64 (dmg/pkg/uninstall/zip); self-test headless `qcut-studio --self-test` trên gói staged trước khi upload artifact.
- Cờ release `RELEASE_ON_PUSH: "true"` + job `release_flag` cho phép push lên `main` tạo/cập nhật GitHub Release `v<version>`; tag `v*` và `workflow_dispatch` với `release=true` vẫn hoạt động.
- `Cargo.lock` phải khớp `Cargo.toml` vì CI dùng `cargo build --release --locked`.
- Không có bước tải/cài nào chạy về máy phát triển; mọi build/test do GitHub Actions thực hiện.

## 7. Kết luận audit

Pipeline hiện tại là **FFmpeg CLI + filter_complex CPU**, hoạt động ổn định và đã được self-test xác nhận trên cả 3 HĐH (artifact CI các lần trước). Điểm yếu chính nằm ở: giới hạn luồng cứng `2`, chọn encoder phần cứng không probe thật và thiếu backend, không hardware decode, thiếu thông tin backend/metrics cho người dùng, và không có GPU compositing/zero-copy. Các tài liệu tiếp theo mô tả bottleneck, kiến trúc mới và phạm vi đã triển khai thực tế.
