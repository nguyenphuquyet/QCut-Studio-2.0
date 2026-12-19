//! Background workers for the design/stage preview: per-layer SVG rasterization (resvg)
//! and glass-frame blur. Jobs run on their own threads and report back through an mpsc
//! channel so the UI frame only draws cached textures.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use crate::render::{self, Raster};

/// CPU copy of the displayed frame/thumbnail, downscaled to at most 480px wide.
#[derive(Clone)]
pub struct Frame {
    pub key: String,
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// Decode an image (thumbnail jpg) and downscale it to <= 480 px wide (unpremultiplied RGBA).
pub fn frame_from_bytes(key: &str, bytes: &[u8]) -> Option<Frame> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w0, h0) = img.dimensions();
    if w0 == 0 || h0 == 0 {
        return None;
    }
    if w0 > 480 {
        let nh = ((h0 as f32) * 480.0 / (w0 as f32)).round().max(1.0) as u32;
        let resized = image::imageops::resize(&img, 480, nh, image::imageops::FilterType::Triangle);
        Some(Frame {
            key: key.to_string(),
            w: 480,
            h: nh,
            rgba: Arc::new(resized.into_raw()),
        })
    } else {
        Some(Frame {
            key: key.to_string(),
            w: w0,
            h: h0,
            rgba: Arc::new(img.into_raw()),
        })
    }
}

pub enum Done {
    Raster {
        layer_id: String,
        key: u64,
        result: Result<Raster, String>,
    },
    Blur {
        job_key: String,
        frame_key: String,
        result: Result<(u32, u32, Vec<u8>), String>,
    },
}

pub struct Engine {
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Engine {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }

    pub fn spawn_raster(&self, layer_id: String, key: u64, svg: String, w: u32, h: u32) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = render::svg_to_raster(&svg, w, h);
            let _ = tx.send(Done::Raster {
                layer_id,
                key,
                result,
            });
        });
    }

    pub fn spawn_blur(&self, job_key: String, frame_key: String, frame: Frame, sigma: f32) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = blur_rgba(&frame.rgba, frame.w, frame.h, sigma);
            let _ = tx.send(Done::Blur {
                job_key,
                frame_key,
                result,
            });
        });
    }

    pub fn try_recv(&self) -> Option<Done> {
        self.rx.try_recv().ok()
    }
}

/// 3-pass box blur (horizontal + vertical per pass) on RGBA8, approximating a Gaussian.
fn blur_rgba(rgba: &[u8], w: u32, h: u32, sigma: f32) -> Result<(u32, u32, Vec<u8>), String> {
    let w = w as usize;
    let h = h as usize;
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return Err("Ảnh frame xem trước không hợp lệ.".into());
    }
    let sigma = sigma.max(0.0);
    if sigma < 0.3 {
        return Ok((w as u32, h as u32, rgba.to_vec()));
    }
    // 3 boxes of width (2r+1) have variance 3*((2r+1)^2-1)/12; solve for sigma.
    let r = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) * 0.5)
        .round()
        .max(1.0) as usize;
    let mut a = rgba.to_vec();
    let mut b = vec![0u8; rgba.len()];
    for _ in 0..3 {
        box_blur_1d(&a, &mut b, w, h, r, true);
        box_blur_1d(&b, &mut a, w, h, r, false);
    }
    Ok((w as u32, h as u32, a))
}

fn box_blur_1d(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let win = (2 * r + 1) as u32;
    let ri = r as isize;
    let wi = w as isize;
    let hi = h as isize;
    if horizontal {
        for y in 0..h {
            let row = y * w * 4;
            let mut sum = [0u32; 4];
            for dx in -ri..=ri {
                let xx = dx.clamp(0, wi - 1) as usize;
                let p = row + xx * 4;
                for c in 0..4 {
                    sum[c] += src[p + c] as u32;
                }
            }
            for x in 0..w {
                let p = row + x * 4;
                for c in 0..4 {
                    dst[p + c] = (sum[c] / win) as u8;
                }
                let out_x = (x as isize - ri).clamp(0, wi - 1) as usize;
                let in_x = (x as isize + 1 + ri).clamp(0, wi - 1) as usize;
                let po = row + out_x * 4;
                let pi = row + in_x * 4;
                for c in 0..4 {
                    sum[c] = sum[c] - src[po + c] as u32 + src[pi + c] as u32;
                }
            }
        }
    } else {
        for x in 0..w {
            let col = x * 4;
            let mut sum = [0u32; 4];
            for dy in -ri..=ri {
                let yy = dy.clamp(0, hi - 1) as usize;
                let p = yy * w * 4 + col;
                for c in 0..4 {
                    sum[c] += src[p + c] as u32;
                }
            }
            for y in 0..h {
                let p = y * w * 4 + col;
                for c in 0..4 {
                    dst[p + c] = (sum[c] / win) as u8;
                }
                let out_y = (y as isize - ri).clamp(0, hi - 1) as usize;
                let in_y = (y as isize + 1 + ri).clamp(0, hi - 1) as usize;
                let po = out_y * w * 4 + col;
                let pi = in_y * w * 4 + col;
                for c in 0..4 {
                    sum[c] = sum[c] - src[po + c] as u32 + src[pi + c] as u32;
                }
            }
        }
    }
}
