# EXPORT ARCHITECTURE — QCut Studio 1.0.7

## 1. Quyết định kiến trúc

**Giữ FFmpeg CLI làm execution core, bổ sung control plane bằng Rust trong `src/export/`.**

Lý do (dựa trên audit thực tế):

1. Pipeline hiện tại (layer/blend/glass/subtitle PNG concat/audio mixing) đã chạy đúng trên Windows/Linux/macOS và được self-test xác nhận trên cả 3 nền tảng; thay bằng `libav*`/`wgpu` đòi hỏi thêm crate + build native (ffmpeg-next, wgpu, shader...) → rủi ro build CI lớn, không thể biên dịch/kiểm chứng cục bộ trong môi trường này (không có Rust toolchain; không được tải về máy).
2. `cargo build --release --locked` trong CI bắt buộc `Cargo.lock` khớp tuyệt đối; thêm dependency mới không thể cập nhật `Cargo.lock` an toàn khi không có `cargo`.
3. FFmpeg CLI đã hỗ trợ đầy đủ hardware decode/encode (NVENC, QSV, AMF, VAAPI, VideoToolbox) tùy bản build; ta có thể dò thật và tận dụng mà vẫn giữ fallback CPU và toàn bộ tính năng đồ họa hiện có.
4. Kiến trúc mới tách rõ **control plane** (Rust, không phụ thuộc egui) khỏi **execution graph** (FFmpeg), dễ mở rộng thay backend sau này.

## 2. Module layout

```
src/export/
├── mod.rs           ExportEngine::run() — cửa vào duy nhất từ worker/self-test
├── config.rs        PRESETS, apply_preset(), normalize_preset(), thread_plan()
├── hardware.rs      detect/detect_cached(), EncoderProbe, HardwareCapabilities,
│                    select_encoder(), probe_decode(), VAAPI device, available_hardware_encoders()
├── progress.rs      ProgressTracker (frame/fps/speed/out_time/bitrate), ETA, format_clock()
└── smart_render.rs  decide_stream_copy(), normalized_codec(), target_codec()
src/render.rs        FFmpeg graph builder + encode/fallback/validation (dùng src/export/*)
src/worker.rs        execute("export") -> ExportEngine::run(...)
src/selftest.rs      kiểm thử headless mở rộng (probe, smart copy, hardware optional)
```

## 3. Luồng dữ liệu

```
             ┌──────────────────────── UI (egui) ────────────────────────┐
             │ tab_export: chọn preset/tùy chọn, xem thẻ Engine & phần cứng │
             │ ensure_hw_probe(): thread nền -> detect_cached(ffmpeg)      │
             └───────────────────────────┬───────────────────────────────┘
                                         │ enqueue("export", {options}) + snapshot project
                                         ▼
                                  SQLite jobs queue
                                         │ claim_next_job (1 worker)
                                         ▼
                              ExportEngine::run(db, p, o, job_id)
                                         │
                                         ▼
                               render::render
   ┌─────────────────────────────────────┼──────────────────────────────────────────┐
   │ 1. Smart Render decision            │ 2. Hardware capability probe (cached)    │
   │    decide_stream_copy()             │    detect_cached(ffmpeg)                  │
   │    ├─ allowed → -c:v copy           │    select_encoder(codec, hw, preferred)  │
   │    └─ denied → render graph         │    probe_decode(caps, src media)         │
   ├─────────────────────────────────────┼──────────────────────────────────────────┤
   │ 3. thread_plan(o, hardware) → -filter_complex_threads, -threads                   │
   │ 4. Build filter_complex (video layers, subtitle PNG concat, overlays, audio mix)  │
   │ 5. FFmpeg run: -progress pipe:1 → ProgressTracker → job.progress/step (fps, ETA) │
   │ 6. If hardware encode fails and not cancelled → rewrite graph for CPU, retry once │
   │ 7. FFprobe validation (audio stream count + duration tolerance)                   │
   │ 8. Save output (export_dir unique path or assets), return JSON + metrics          │
   └──────────────────────────────────────────────────────────────────────────────────┘
```

## 4. Chọn backend & fallback

- `hardware_enabled = false` → luôn encoder phần mềm (`libx264`/`libx265`), decoder CPU.
- `hardware_enabled = true` + `hardware_encoder = "auto"` → encoder phần cứng đầu tiên đã probe thành công cho codec đích (thứ tự nhận diện: NVIDIA → Intel → AMD → Apple → VAAPI); không có → CPU + `fallbackReason`.
- `hardware_encoder = "<tên>"` → nếu encoder đó probe OK và đúng codec thì dùng; nếu không, ghi lý do và fallback encoder phần cứng khả dụng kế tiếp, nếu vẫn không có thì CPU.
- Decoder phần cứng chỉ dùng khi `probe_decode()` trên chính file media nguồn trả về thành công (decode thử 1 frame bằng `-hwaccel <name>`); ngược lại decode CPU.
- Nếu encoder phần cứng đã probe OK nhưng lỗi lúc chạy thật (driver/VRAM/bộ nhớ...): job ghi step chuyển CPU, dựng lại filter graph cho encoder CPU (xử lý riêng VAAPI `hwupload`), chạy lại một lần, và ghi `fallbackReason` vào metrics. Không bao giờ giữ file lỗi: file `.part.mp4` bị xóa nếu thất bại/cancel.
- VAAPI encode (Linux): cần `/dev/dri/renderD128|129`, thêm `-vaapi_device`, filter cuối `format=nv12,hwupload`, chỉ được chọn nếu probe encode 5 frame thành công.

## 5. Mức độ zero-copy (theo thang Level 1–4 trong prompt)

- **Level 1 (native zero-copy decoder→compositor→encoder): KHÔNG có.**
- **Level 2 (GPU-to-GPU không đọc về CPU): KHÔNG có** (GPU compositor wgpu upload texture RGBA từ CPU và đọc kết quả về CPU; chưa có surface sharing với encoder).
- **Level 3/4:**
  - Mặc định: decode (CPU, hoặc hw decode tải frame về hệ thống khi dùng `-hwaccel` không có `-hwaccel_output_format`) → filter graph CPU → upload frame sang encoder phần cứng (VAAPI `hwupload`; NVENC/QSV/AMF/VideoToolbox nhận frame hệ thống), hoặc encode CPU.
  - Tuỳ chọn `gpuCompositor=true` (`src/export/gpu_pipeline.rs`): FFmpeg decode rawvideo RGBA → pipe/`sync_channel(4)` → wgpu compositor (WGSL) → pipe/`sync_channel(4)` → FFmpeg encode; frame vẫn qua bộ nhớ hệ thống nên là Level 3/4, không tuyên bố zero-copy. Hỗ trợ timeline đã cắt EDL (nhiều clip: decode từng clip `-ss/-t` + concat filter, audio gốc ghép từng clip; nhiều clip dùng decode CPU). Không đủ điều kiện (nhiều lớp video, glass/overlay, nhạc/lồng tiếng, AV1/10-bit, FPS đổi, không có adapter…) thì tự fallback về đường filter graph CPU và ghi `gpuCompositorFallback` trong metrics.
- Tối ưu bộ nhớ trong phạm vi: giảm số tiến trình/ảnh phụ đề không đổi (giữ nguyên hành vi), không thêm copy thừa trong pipeline Rust; metrics phản ánh đúng backend thực tế.

## 5b. Timeline video clips (EDL) — cắt/xoá đoạn ngay trên timeline

- `Project.video_clips: Vec<VideoClip>` (`sourceStart`, `sourceEnd`, `id`) là danh sách đoạn video nguồn được nối liền trên timeline; rỗng = toàn bộ media (tương thích project cũ).
- `split_video_clip_at`, `ripple_delete_timeline_range`, `duplicate_video_clip_after` (trong `src/model.rs`) cập nhật đồng bộ clip video + phụ đề/lớp phủ/nhạc nền (ripple, cắt text theo tỉ lệ, xoá audio TTS cũ của đoạn bị sửa).
- **Preview/playback:** `Project::source_at_timeline(t)` map thời gian timeline → (clip, thời gian nguồn); `video_frames` nhận thời gian nguồn và reset stream khi đổi clip. `audio_play::build_plan` dựng lại audio gốc từ các clip còn lại (mỗi clip một input `-ss/-t` + `atrim` + `concat`).
- **Export:** nếu video phủ liên tục toàn bộ nguồn (`video_is_full_source`) giữ nguyên đường render cũ; nếu đã cắt/xoá, mỗi clip là một input `-ss/-t` (kèm `-hwaccel` nếu probe được), filter graph concat video (`[k:v]setpts→concat[basevideo]`) và audio gốc (`[k:a]atrim→concat[orig_audio_cat]`) trước khi overlay/subtitle/mix như bình thường; `duration = Project::timeline_duration()`.
- **Smart Render:** `decide_stream_copy` từ chối stream-copy khi `!video_is_full_source()` (buộc render theo clip); nếu chỉ tách clip liền kề mà chưa xoá gì thì vẫn phủ toàn bộ nguồn nên stream-copy vẫn an toàn.
- **Direct remux (Smart Render giai đoạn 2):** khi video được stream-copy **và** audio gốc giữ nguyên (bật thành phần âm thanh gốc, volume = 1.0, không nhạc nền, không lồng tiếng, mix mode không phải `dub`, codec audio nguồn là AAC) thì audio cũng được `-c:a copy` thay vì giải mã/encode AAC; metrics báo `videoMode = copy`, `audioMode = copy`, `directRemux = true`. Nếu có bất kỳ mix/volume/nhạc/lồng tiếng nào, quay lại hybrid: video copy + audio encode AAC.

## 6. Tương thích ngược

- `ExportOptions` thêm trường mới đều có `#[serde(default)]` + giá trị mặc định (`preset="medium"`, `profile="auto"`, `gop=0`, `bframes=0`, `threads=0`, `hardware_encoder="auto"`), nên project/job/preset JSON cũ vẫn đọc được.
- Kết quả job export giữ nguyên các khóa cũ (`file`, `savedTo`, `width`, `height`, `duration`, `size`, `codec`, `saveError`) và thêm `metrics`.
- Không đổi schema SQLite, không đổi định dạng project, không đụng các module nhận dạng/dịch/TTS/OCR/UI khác ngoài modal Xuất và thẻ Engine.

## 7. Những gì CHƯA triển khai (không tuyên bố là đã có)

- GPU compositing bằng `wgpu`/WGSL, shader effects, GPU text/subtitle rendering.
- Native interoperability (CUDA/NVENC surface sharing, D3D11/AMF, VAAPI surface, VideoToolbox CVPixelBuffer) và memory pool GPU.
- Hybrid/keyframe-aware Smart Rendering, partial re-encode, direct remux audio.
- Tích hợp `libavcodec/libavformat/libavfilter` và custom FFmpeg builds (`.github/workflows/build-ffmpeg.yml`).
- Benchmark tự động so sánh old/new pipeline, đo CPU/GPU/RAM/VRAM/Disk I/O (cần môi trường phần cứng thật).
- Thống kê tài nguyên hệ thống trong UI (sẽ hiển thị "không khả dụng" thay vì bịa số).
- Pipeline 10-bit (profile `main10` chưa mở trong UI; luồng hiện tại xuất `yuv420p` 8-bit).
