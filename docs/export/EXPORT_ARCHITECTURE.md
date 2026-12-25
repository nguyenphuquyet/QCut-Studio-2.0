# EXPORT ARCHITECTURE - QCut Studio 1.0.10

## 1. Quyết định kiến trúc

**Giữ FFmpeg CLI làm execution core cho filter graph/encode, bổ sung control plane bằng Rust trong `src/export/` và GPU compositor wgpu tuỳ chọn.**

Lý do (cập nhật theo mã nguồn 1.0.10):

1. Pipeline filter graph hiện tại (layer/blend/glass/subtitle PNG concat/audio mixing) đã chạy đúng và được self-test xác nhận qua CI; thay toàn bộ bằng `libav*` đòi hỏi binding native (ffmpeg-next...) và rủi ro build lớn nên chưa làm. GPU compositing đã được bổ sung **tuỳ chọn** bằng `wgpu 0.19` + WGSL (`gpuCompositor=true`), không thay đường mặc định.
2. `cargo build --release --locked` trong CI bắt buộc `Cargo.lock` khớp tuyệt đối; các dependency mới (`wgpu 0.19`, `pollster 0.3`) được thêm vào `Cargo.toml`/`Cargo.lock` ở commit `4d91676` (khi đó `Cargo.toml` vẫn ghi `1.0.7`, không phải `1.0.8`). CI run `51570098038` (commit `3645025`) và `51576128713` (commit `a8cd709`) — đều ở version `1.0.7` — đã build `--locked` + self-test thành công; riêng thay đổi working tree cho `1.0.8` (bump version + audio mix/UI) chưa commit và **chưa có run CI xác nhận**.
3. FFmpeg CLI đã hỗ trợ hardware decode/encode (NVENC, QSV, AMF, VAAPI, VideoToolbox) tùy bản build; ta dò thật và tận dụng mà vẫn giữ fallback CPU và toàn bộ tính năng đồ họa hiện có. Binary FFmpeg được đóng gói theo 2 nhánh Windows: Standard (`ffmpeg-static b6.1.1`) và Legacy GPU (FFmpeg 6.1.1 tự build với `nv-codec-headers sdk/11.1`).
4. Kiến trúc tách rõ **control plane** (Rust, không phụ thuộc egui) khỏi **execution graph** (FFmpeg), dễ mở rộng thay backend sau này.
5. Workflow CI hiện tại chỉ build **Windows x64** (Standard + Legacy GPU); các job Linux/macOS đã được bỏ khỏi `.github/workflows/build.yml` (mã nguồn vẫn có nhánh backend cho các nền tảng này nhưng không còn artifact/self-test CI hiện tại).

## 2. Module layout

```
src/export/
├── mod.rs            ExportEngine::run() — cửa vào duy nhất từ worker/self-test
├── config.rs         PRESETS, apply_preset(), normalize_preset(), thread_plan()
├── hardware.rs       detect/detect_cached(), EncoderProbe, HardwareCapabilities,
│                     select_encoder(), probe_decode(), probe_decode_for_encoder(),
│                     VAAPI device, available_hardware_encoders(), AV1/10-bit probes
├── progress.rs       ProgressTracker (frame/fps/speed/out_time/bitrate), ETA, format_clock()
├── smart_render.rs   decide_stream_copy(), normalized_codec(), target_codec()
├── gpu_compositor.rs wgpu 0.19 + WGSL compositor, CPU parity reference, smoke/parity test
├── gpu_pipeline.rs   pipeline tuỳ chọn decode → bounded queue(4) → wgpu → bounded queue(4) → encode
├── sysinfo.rs        ResourceMonitor: CPU/RAM/RSS/GPU/VRAM thật theo nền tảng
└── benchmark.rs      harness --benchmark (scenario export thật, report JSON)
src/render.rs         FFmpeg graph builder + encode/fallback/validation (dùng src/export/*)
src/worker.rs         execute("export") -> ExportEngine::run(...)
src/selftest.rs       kiểm thử headless mở rộng (probe, smart copy, hardware optional,
                      GPU compositor/pipeline/EDL/audio mix, benchmark smoke)
```

## 3. Luồng dữ liệu

```
             ┌──────────────────────── UI (egui) ────────────────────────┐
             │ modal Xuất video (cấu hình): preset/tuỳ chọn, thẻ Engine  │
             │ & phần cứng, nút "Xuất video" ghim cuối modal             │
             │ ensure_hw_probe(): thread nền -> detect_cached(ffmpeg)    │
             │ bấm "Xuất video" -> modal tiến trình/kết quả riêng         │
             │ (Hủy xuất khi chạy; Mở trong thư mục khi hoàn tất)        │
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
   │ 0. Nếu o.gpu_compositor = true:     │ 1. Smart Render decision                 │
   │    gpu_pipeline::try_render()       │    decide_stream_copy()                  │
   │    - đủ điều kiện → pipeline wgpu   │    ├─ allowed → -c:v copy                │
   │      (decode → queue4 → wgpu →      │    └─ denied → render graph              │
   │       queue4 → encode + audio mix)  │ 2. Hardware capability probe (cached)    │
   │    - NotEligible → bước 3+          │    detect_cached(ffmpeg)                 │
   │    - lỗi lúc chạy → fallback CPU    │    select_encoder(codec, hw, preferred)  │
   │      và ghi gpuCompositorFallback   │    probe_decode_for_encoder(caps, src)   │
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

- `hardware_enabled = false` → luôn encoder phần mềm (`libx264`/`libx265`, hoặc AV1 `libsvtav1`/`libaom-av1` nếu chọn AV1), decoder CPU.
- `hardware_enabled = true` + `hardware_encoder = "auto"` → encoder phần cứng đầu tiên đã probe thành công cho codec đích (thứ tự nhận diện: NVIDIA → Intel → AMD → Apple → VAAPI); không có → CPU + `fallbackReason`. Với bit depth ≥ 10, `select_encoder` luôn dùng `libx265` phần mềm (main10) kèm lý do.
- `hardware_encoder = "<tên>"` → nếu encoder đó probe OK và đúng codec thì dùng; nếu không, ghi lý do và fallback encoder phần cứng khả dụng kế tiếp, nếu vẫn không có thì CPU.
- Decoder phần cứng chỉ dùng khi `probe_decode()`/`probe_decode_for_encoder()` trên chính file media nguồn trả về thành công (decode thử 1 frame bằng `-hwaccel <name>`); ngược lại decode CPU. Với encoder NVENC, `probe_decode_for_encoder()` ưu tiên `cuda` trước `d3d11va` trên Windows.
- Nếu encoder phần cứng đã probe OK nhưng lỗi lúc chạy thật (driver/VRAM/bộ nhớ...): job ghi step chuyển CPU, dựng lại filter graph cho encoder CPU (xử lý riêng VAAPI `hwupload`), chạy lại một lần, và ghi `fallbackReason` vào metrics. Không bao giờ giữ file lỗi: file `.part.mp4` bị xóa nếu thất bại/cancel.
- GPU pipeline (`gpuCompositor=true`): dùng cùng `select_encoder`/`probe_decode_for_encoder`; nếu lỗi lúc chạy, `render()` ghi `gpuCompositorFallback` và chuyển sang đường filter graph CPU (đường CPU vẫn có retry hardware → CPU riêng).
- VAAPI encode (Linux): cần `/dev/dri/renderD128|129`, thêm `-vaapi_device`, filter cuối `format=nv12,hwupload`, chỉ được chọn nếu probe encode 5 frame thành công. Nhánh này chưa test trong CI hiện tại (Windows-only).

## 5. Mức độ zero-copy (theo thang Level 1–4 trong prompt)

- **Level 1 (native zero-copy decoder→compositor→encoder): KHÔNG có.**
- **Level 2 (GPU-to-GPU không đọc về CPU): KHÔNG có** (GPU compositor wgpu upload texture RGBA từ CPU và đọc kết quả về CPU; chưa có surface sharing với encoder).
- **Level 3/4:**
  - Mặc định: decode (CPU, hoặc hw decode tải frame về hệ thống khi dùng `-hwaccel` không có `-hwaccel_output_format`) → filter graph CPU → upload frame sang encoder phần cứng (VAAPI `hwupload`; NVENC/QSV/AMF/VideoToolbox nhận frame hệ thống), hoặc encode CPU.
  - Tuỳ chọn `gpuCompositor=true` (`src/export/gpu_pipeline.rs`): FFmpeg decode rawvideo RGBA → pipe/`sync_channel(4)` → wgpu compositor (WGSL) → pipe/`sync_channel(4)` → FFmpeg encode; frame vẫn qua bộ nhớ hệ thống nên là Level 3/4, không tuyên bố zero-copy. Hỗ trợ timeline đã cắt EDL (nhiều clip: decode từng clip `-ss/-t` + concat filter, audio gốc ghép từng clip; nhiều clip dùng decode CPU). Audio gốc/lồng tiếng/nhạc nền (mix/voiceover/dub, ducking, fade/loop) trộn bằng FFmpeg filter_complex rồi encode AAC. Không đủ điều kiện (nhiều lớp video, video layer có biến đổi, glass/overlay, AV1/10-bit, FPS khác gốc, phụ đề mềm, không có adapter…) thì tự fallback về đường filter graph CPU và ghi `gpuCompositorFallback` trong metrics.
- Tối ưu bộ nhớ trong phạm vi: giữ nguyên behavior đường CPU (PNG phụ đề, temp files); pipeline GPU dùng hàng đợi có giới hạn 4 frame hai đầu để tránh tích lũy RAM; metrics phản ánh đúng backend thực tế.

## 5b. Timeline video clips (EDL) — cắt/xoá đoạn ngay trên timeline

- `Project.video_clips: Vec<VideoClip>` (`sourceStart`, `sourceEnd`, `id`) là danh sách đoạn video nguồn được nối liền trên timeline; rỗng = toàn bộ media (tương thích project cũ).
- `split_video_clip_at`, `ripple_delete_timeline_range`, `duplicate_video_clip_after` (trong `src/model.rs`) cập nhật đồng bộ clip video + phụ đề/lớp phủ/nhạc nền (ripple, cắt text theo tỉ lệ, xoá audio TTS cũ của đoạn bị sửa).
- **Preview/playback:** `Project::source_at_timeline(t)` map thời gian timeline → (clip, thời gian nguồn); `video_frames` nhận thời gian nguồn và reset stream khi đổi clip. `audio_play::build_plan` dựng lại audio gốc từ các clip còn lại (mỗi clip một input `-ss/-t` + `atrim` + `concat`).
- **Export:** nếu video phủ liên tục toàn bộ nguồn (`video_is_full_source`) giữ nguyên đường render cũ; nếu đã cắt/xoá, mỗi clip là một input `-ss/-t` (kèm `-hwaccel` nếu probe được), filter graph concat video (`[k:v]setpts→concat[basevideo]`) và audio gốc (`[k:a]atrim→concat[orig_audio_cat]`) trước khi overlay/subtitle/mix như bình thường; `duration = Project::timeline_duration()`.
- **GPU pipeline:** cũng hỗ trợ EDL (decode từng clip `-ss/-t` + concat filter; audio gốc ghép từng clip; nhiều clip dùng decode CPU). Self-test `gpu_compositor_timeline_clips` pass local.
- **Smart Render:** `decide_stream_copy` từ chối stream-copy khi `!video_is_full_source()` (buộc render theo clip); nếu chỉ tách clip liền kề mà chưa xoá gì thì vẫn phủ toàn bộ nguồn nên stream-copy vẫn an toàn.
- **Direct remux (Smart Render giai đoạn 2):** khi video được stream-copy **và** audio gốc giữ nguyên (bật thành phần âm thanh gốc, volume = 1.0, không nhạc nền, không lồng tiếng, mix mode không phải `dub`, codec audio nguồn là AAC) thì audio cũng được `-c:a copy` thay vì giải mã/encode AAC; metrics báo `videoMode = copy`, `audioMode = copy`, `directRemux = true`. Nếu có bất kỳ mix/volume/nhạc/lồng tiếng nào, quay lại hybrid: video copy + audio encode AAC.

## 6. Tương thích ngược

- `ExportOptions` thêm trường mới đều có `#[serde(default)]` + giá trị mặc định (`preset="medium"`, `profile="auto"`, `gop=0`, `bframes=0`, `threads=0`, `hardware_encoder="auto"`, `bit_depth=8`, `gpu_compositor=false`), nên project/job/preset JSON cũ vẫn đọc được.
- Kết quả job export giữ nguyên các khóa cũ (`file`, `savedTo`, `width`, `height`, `duration`, `size`, `codec`, `saveError`) và thêm `metrics` (trong đó có `resources`, `gpuCompositorRequested`/`gpuCompositorFallback`; với GPU pipeline có `compositor`, `gpuAdapter`, `pipeline`).
- Không đổi schema SQLite, không đổi định dạng project; thay đổi UI chỉ trong phạm vi modal Xuất video (modal cấu hình + modal tiến trình/kết quả) và thẻ Engine.

## 7. Những gì CHƯA triển khai (không tuyên bố là đã có)

- GPU compute shader, shader effects nâng cao và GPU text/subtitle rendering native (text/subtitle hiện raster bằng resvg trên CPU rồi composite trên GPU).
- Native interoperability (CUDA/NVENC surface sharing, D3D11/AMF, VAAPI surface, VideoToolbox CVPixelBuffer) và memory pool GPU — zero-copy Level 1/2.
- Hybrid/keyframe-aware Smart Rendering theo từng đoạn, partial re-encode; hiện chỉ có stream-copy toàn bộ video + direct remux audio hoặc render lại toàn bộ.
- Tích hợp `libavcodec/libavformat/libavfilter` (vẫn dùng FFmpeg CLI). Custom build hiện có là workflow Legacy GPU FFmpeg 6.1.1 + `nv-codec-headers sdk/11.1` (`.github/workflows/build-ffmpeg.yml`), không phải tích hợp libav vào binary Rust.
- GPU pipeline v1 chưa hỗ trợ: nhiều lớp video, video layer có biến đổi, glass/overlay, AV1/10-bit, FPS khác nguồn, phụ đề mềm, độ phân giải/canvas khác video gốc (các trường hợp này fallback CPU).
- Benchmark tự động so sánh old/new pipeline và đo disk I/O; scheduler đa job song song (worker vẫn tuần tự 1 job).
- Artifact/self-test CI cho Linux và macOS (workflow hiện tại chỉ Windows x64 Standard + Legacy GPU); các nhánh backend tương ứng trong mã nguồn chưa được test lại trong pipeline hiện tại.
