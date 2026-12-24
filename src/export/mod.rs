//! Export engine control plane (tách khỏi UI egui).
//!
//! Kiến trúc thực tế: FFmpeg CLI đảm nhiệm decode/filter/encode/mux trong một
//! tiến trình con; module này cung cấp:
//! - `hardware`: dò năng lực phần cứng thật lúc chạy (probe encoder bằng FFmpeg),
//!   chọn encoder/decoder phần cứng và fallback CPU có ghi lý do.
//! - `config`: preset xuất, kế hoạch luồng CPU (filter/encoder threads).
//! - `progress`: đọc `-progress pipe:1` (frame, fps, speed, ETA).
//! - `smart_render`: quyết định stream-copy an toàn (không re-encode video).
//! - `ExportEngine`: cửa vào duy nhất cho worker để chạy một job export.
//!
//! Không phụ thuộc egui; có thể gọi từ worker thread hoặc self-test.

pub mod benchmark;
pub mod config;
pub mod gpu_compositor;
pub mod gpu_pipeline;
pub mod hardware;
pub mod progress;
pub mod smart_render;
pub mod sysinfo;

use crate::db::Db;
use crate::model::{ExportOptions, Project};

/// Cửa vào export engine dùng bởi worker (`worker::execute`) và self-test.
pub struct ExportEngine;

impl ExportEngine {
    /// Chạy một lần xuất video đầy đủ. Trả về chuỗi JSON kết quả của job.
    pub fn run(
        db: &Db,
        p: &Project,
        options: &ExportOptions,
        job_id: &str,
    ) -> Result<String, String> {
        crate::render::render(db, p, options, job_id)
    }
}
