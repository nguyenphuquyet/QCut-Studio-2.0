# EXPORT BOTTLENECKS — phân tích từ mã nguồn

> Lưu ý trung thực: bảng dưới đây là phát hiện từ đọc mã nguồn + thiết kế ở giai đoạn đầu; sau đó đã cài Rust/FFmpeg cục bộ và đo benchmark/hardware thật trên máy phát triển (Quadro K600, Xeon E3-1220 V2) — số đo ở [`BENCHMARK.md`](BENCHMARK.md) mục 4.3 và [`HARDWARE_COMPATIBILITY.md`](HARDWARE_COMPATIBILITY.md).

## 1. Luồng xử lý hiện tại (trước thay đổi)

Một tiến trình `ffmpeg` duy nhất nhận input gốc + tất cả input phụ (PNG lớp chữ/phụ đề, video overlay, WAV lồng tiếng, nhạc nền, SRT) và chạy một `filter_complex` khổng lồ:
`decode (CPU) → scale/rotate/format → overlay/blend/alpha → encode → AAC + MP4`.

## 2. Bottleneck & lãng phí đã xác định

| # | Vấn đề | Bằng chứng trong code (baseline) | Hệ quả | Xử lý trong lần này |
| --- | --- | --- | --- | --- |
| 1 | **Số luồng cứng = 2** | `render.rs`: `-filter_complex_threads 2`, `-threads 2` | Trên CPU 8–32 nhân, filter và encoder chỉ dùng ~2 luồng → chậm nhiều lần | `export::config::thread_plan`: tự động theo `available_parallelism()` (filter 1..8, encoder 1..32), có `threads` thủ công |
| 2 | **Không hardware decode** | Input luôn `-i src`, không có `-hwaccel` | Decode 4K H.264/HEVC chiếm CPU lớn | `hardware::probe_decode`: thử `-hwaccel` (d3d11va/cuda/qsv/vaapi/videotoolbox) trên chính media, chỉ dùng khi decode thử 1 frame thành công |
| 3 | **Chọn encoder phần cứng "đoán" theo tên** | Tìm `h264_nvenc`... trong `ffmpeg -encoders` rồi thử chạy | Có thể chọn encoder không khởi tạo được (thiếu driver/GPU), lỗi giữa chừng rồi mới fallback; bỏ sót VideoToolbox/VAAPI | `hardware::detect`: encode thử 5 frame lavfi vào `null` cho từng encoder; chỉ đánh dấu `available` khi probe OK; hỗ trợ NVENC/QSV/AMF/VideoToolbox/VAAPI (H.264/H.265/AV1 nhận diện); `select_encoder` fallback CPU kèm lý do |
| 4 | **Thiếu backend/fallback trong UI & job** | UI chỉ có checkbox; job result không có encoder/thời gian/fps | Người dùng không biết đang dùng CPU hay GPU, vì sao chậm | `metrics` trong kết quả job + thẻ "Engine xuất & phần cứng" trong modal Xuất (kết quả probe chạy nền, hiển thị đúng những gì probe được) |
| 5 | **Progress nghèo** | Chỉ đọc `out_time_us` | Không có fps, ETA, frame; khó chẩn đoán nghẽn | `export::progress::ProgressTracker` đọc `frame/fps/speed/out_time/total_size/bitrate`, tính ETA, hiển thị trên `job.step` |
| 6 | **Smart Render hẹp & so codec thô** | So `media.codec == "h264"/"hevc"` trực tiếp trong `render()` | Dễ bỏ sót alias (`h265`/`hevc`/`avc1`), logic trộn trong hàm lớn | Tách `export::smart_render::decide_stream_copy` (có test đơn vị) + lý do quyết định trong metrics; vẫn chỉ stream-copy toàn bộ video (xem mục 3) |
| 7 | **Filter graph CPU-only, nhiều copy bộ nhớ** | Overlay/blend/format chạy trên CPU frame; SVG raster bằng resvg → PNG → FFmpeg đọc lại | Mỗi frame phải qua CPU overlay; PNG phụ đề lớn (1920×1080 RGBA) mỗi lần đổi text | **Giải quyết một phần:** thêm GPU compositor wgpu 0.19 + WGSL và pipeline tuỳ chọn `gpuCompositor=true` (decode → hàng đợi 4 frame → wgpu compose video nền + phụ đề/text/ảnh raster trực tiếp RGBA → hàng đợi 4 frame → encode), fallback CPU khi cấu hình ngoài phạm vi v1; vẫn Level 3/4 (chưa zero-copy). Đường mặc định vẫn là filter graph CPU. |
| 8 | **Subtitle burn-in tạo nhiều PNG full-frame** | `RenderCtx::add_subtitle_track`: mỗi text khác nhau raster 1 PNG kích thước output, nối bằng ffconcat | Nhiều phụ đề → nhiều file PNG lớn, I/O & bộ nhớ | Chưa tối ưu (giữ nguyên hành vi để bảo toàn chất lượng); ghi nhận cho giai đoạn sau |
| 9 | **Audio mix trung gian nhiều WAV** | `mix_dubbing` ghi WAV `pcm_f32le` theo batch 48 rồi trộn lại | I/O đĩa & thời gian khởi động FFmpeg tăng theo số câu lồng tiếng | Chưa thay đổi (đã có batching giảm số process); giữ độ chính xác mẫu/delay hiện có |
| 10 | **Thiếu tùy chọn chất lượng/encoder** | Chỉ CRF + preset cố định `medium` cho CPU; B-frame/GOP/profile không chỉnh được | Không tối ưu theo nội dung/máy | Thêm `preset`, `profile`, `gop`, `bframes`, `threads`, `hardware_encoder` + 5 preset nhanh vào `ExportOptions` (serde default tương thích ngược) và UI |
| 11 | **Không có thống kê tài nguyên hệ thống** | Không đọc CPU/GPU/RAM/VRAM | Không thể hiển thị "sử dụng tài nguyên" | Đã bổ sung `export::sysinfo::ResourceMonitor`: CPU%/RAM/RSS thật trên Linux/Windows (Win32 `GetSystemTimes`/`GlobalMemoryStatusEx`/`K32GetProcessMemoryInfo`), RSS trên macOS, GPU%/VRAM khi có `nvidia-smi`; chỉ số không lấy được ghi rõ trong `notes`, không bịa số. |
| 12 | **Encoder phần cứng dùng bitrate heuristic** | `w*h*fps*0.08/1000` kbps | Chất lượng phụ thuộc nội dung, không tương đương CRF | Giữ heuristic (ổn định đa backend) + `bitrate` thủ công; ghi rõ giới hạn trong tài liệu; không tuyên bố "constant quality trên hardware" |
| 13 | **FFmpeg static có thể thiếu encoder phần cứng** | `ffmpeg-static b6.1.1` | Trên nhiều máy sẽ không có hw encoder dù GPU mạnh | Probe thật báo đúng "không có/không khả dụng"; tự động dùng libx264/libx265; tài liệu hướng dẫn thay FFmpeg bản đầy đủ trong Cài đặt |

## 3. Giới hạn Smart Rendering

- Đã có: stream-copy an toàn khi video không cần biến đổi hình ảnh (mục 6 ở trên). Đây là "Smart Rendering giai đoạn 1" theo đúng tinh thần prompt (ưu tiên trường hợp an toàn trước).
- **Chưa có:** hybrid rendering theo đoạn/keyframe (copy đoạn không hiệu ứng, re-encode đoạn có phụ đề/overlay), cắt/GOP-aware segment, remux không re-encode audio. Lý do: cần dựng nhiều đoạn FFmpeg + concat demuxer với kiểm tra keyframe/extradata/timestamp, rủi ro sai lệch A/V cao nếu không có môi trường chạy thử với media thật; chưa thể xác minh trong môi trường không có FFmpeg cục bộ.

## 4. Không có benchmark giả

Không có số liệu "nhanh hơn X%" nào được đưa ra. Khi chạy trên máy thật, kết quả job xuất (JSON `metrics`) cung cấp `elapsedMs`, `avgFps`, `frames`, `encoder`, `decoder`, `filterThreads`, `encoderThreads`, `smartRender`, `fallbackReason` để so sánh tái lập giữa CPU-only và phần cứng.
