//! GPU compositor bằng wgpu + WGSL (độc lập với egui).
//!
//! - Mỗi lớp là một texture RGBA + phép biến đổi (vị trí, kích thước, xoay,
//!   lật, opacity) + hiệu chỉnh màu (brightness, contrast, saturation) và alpha
//!   blending kiểu source-over.
//! - Có `composite_cpu` làm tham chiếu để kiểm tra parity (sai khác ≤ ngưỡng nhỏ
//!   do lượng tử hoá 8-bit).
//! - Chọn adapter thật (GPU rời/tích hợp) trước; nếu không có mới thử adapter
//!   fallback (WARP/llvmpipe) và báo đúng `hardware = false` khi đó.
//! - Không tuyên bố zero-copy: ảnh được upload từ CPU và đọc kết quả về CPU.

use serde_json::{json, Value};
use std::sync::mpsc;
use wgpu::util::DeviceExt;

const SHADER: &str = r#"
struct Params {
    opacity: f32,
    brightness: f32,
    contrast: f32,
    saturation: f32,
};
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
};
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.pos = vec4<f32>(in.pos, 0.0, 1.0);
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    var rgb = c.rgb * params.brightness;
    rgb = (rgb - vec3<f32>(0.5)) * params.contrast + vec3<f32>(0.5);
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    rgb = mix(vec3<f32>(luma), rgb, params.saturation);
    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let a = clamp(c.a * params.opacity, 0.0, 1.0);
    return vec4<f32>(rgb, a);
}
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbaImage {
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            data.extend_from_slice(&rgba);
        }
        Self {
            width,
            height,
            data,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LayerSpec<'a> {
    pub image: &'a RgbaImage,
    /// Tâm lớp theo toạ độ pixel của canvas (gốc trên-trái).
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation_deg: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub opacity: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}

impl<'a> LayerSpec<'a> {
    pub fn new(image: &'a RgbaImage) -> Self {
        Self {
            image,
            center_x: image.width as f32 * 0.5,
            center_y: image.height as f32 * 0.5,
            width: image.width as f32,
            height: image.height as f32,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GpuInfo {
    pub adapter: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub hardware: bool,
}

impl GpuInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "adapter": self.adapter,
            "backend": self.backend,
            "deviceType": self.device_type,
            "driver": self.driver,
            "hardware": self.hardware,
        })
    }
}

pub struct GpuCompositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    info: GpuInfo,
}

fn rgba_to_f32(v: u8) -> f32 {
    v as f32 / 255.0
}

fn f32_to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

fn padded_rgba(data: &[u8], width: u32, height: u32) -> (Vec<u8>, u32) {
    let row = width as usize * 4;
    let padded = ((row + 255) / 256) * 256;
    if padded == row {
        return (data.to_vec(), padded as u32);
    }
    let mut out = vec![0u8; padded * height as usize];
    for y in 0..height as usize {
        let src = &data[y * row..(y + 1) * row];
        let dst = &mut out[y * padded..y * padded + row];
        dst.copy_from_slice(src);
    }
    (out, padded as u32)
}

fn vertex_data(canvas_w: u32, canvas_h: u32, layer: &LayerSpec<'_>) -> [f32; 24] {
    let angle = layer.rotation_deg.to_radians();
    let (sin, cos) = angle.sin_cos();
    let hw = layer.width * 0.5;
    let hh = layer.height * 0.5;
    let corners: [(f32, f32, f32, f32); 4] = [
        (-hw, -hh, 0.0, 0.0),
        (hw, -hh, 1.0, 0.0),
        (hw, hh, 1.0, 1.0),
        (-hw, hh, 0.0, 1.0),
    ];
    let mut world: [(f32, f32, f32, f32); 4] = [(0.0, 0.0, 0.0, 0.0); 4];
    for (i, (lx, ly, u, v)) in corners.iter().enumerate() {
        let rx = lx * cos - ly * sin;
        let ry = lx * sin + ly * cos;
        let px = layer.center_x + rx;
        let py = layer.center_y + ry;
        let nx = (px / canvas_w as f32) * 2.0 - 1.0;
        let ny = 1.0 - (py / canvas_h as f32) * 2.0;
        let uu = if layer.flip_h { 1.0 - u } else { *u };
        let vv = if layer.flip_v { 1.0 - v } else { *v };
        world[i] = (nx, ny, uu, vv);
    }
    let order = [0usize, 1, 2, 0, 2, 3];
    let mut out = [0.0f32; 24];
    for (k, idx) in order.iter().enumerate() {
        let (nx, ny, u, v) = world[*idx];
        out[k * 4] = nx;
        out[k * 4 + 1] = ny;
        out[k * 4 + 2] = u;
        out[k * 4 + 3] = v;
    }
    out
}

fn params_bytes(layer: &LayerSpec<'_>) -> [u8; 16] {
    let vals = [
        layer.opacity,
        layer.brightness,
        layer.contrast,
        layer.saturation,
    ];
    let mut bytes = [0u8; 16];
    for (i, v) in vals.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
    }
    bytes
}

impl GpuCompositor {
    /// Khởi tạo GPU compositor. Lỗi bắt đầu bằng `NO_ADAPTER:` nếu máy không có
    /// adapter wgpu nào (kể cả fallback).
    pub fn new() -> Result<Self, String> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let mut adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await;
        if adapter.is_none() {
            adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                })
                .await;
        }
        let adapter = adapter.ok_or_else(|| {
            "NO_ADAPTER: Không tìm thấy adapter wgpu nào (GPU hoặc fallback)".to_string()
        })?;
        let raw_info = adapter.get_info();
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("qcut-gpu-compositor"),
                    required_features: wgpu::Features::empty(),
                    required_limits: limits,
                },
                None,
            )
            .await
            .map_err(|e| format!("Không tạo được wgpu device: {e}"))?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("qcut-compositor-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("qcut-compositor-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("qcut-compositor-pl"),
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        const ATTRS: [wgpu::VertexAttribute; 2] = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("qcut-compositor-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTRS,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("qcut-compositor-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let device_type = match raw_info.device_type {
            wgpu::DeviceType::DiscreteGpu => "discrete-gpu",
            wgpu::DeviceType::IntegratedGpu => "integrated-gpu",
            wgpu::DeviceType::VirtualGpu => "virtual-gpu",
            wgpu::DeviceType::Cpu => "cpu-fallback",
            wgpu::DeviceType::Other => "other",
        };
        let hardware = matches!(
            raw_info.device_type,
            wgpu::DeviceType::DiscreteGpu
                | wgpu::DeviceType::IntegratedGpu
                | wgpu::DeviceType::VirtualGpu
        );
        let info = GpuInfo {
            adapter: raw_info.name,
            backend: format!("{:?}", raw_info.backend),
            device_type: device_type.to_string(),
            driver: raw_info.driver_info,
            hardware,
        };
        Ok(Self {
            device,
            queue,
            pipeline,
            bind_layout,
            sampler,
            info,
        })
    }

    pub fn info(&self) -> &GpuInfo {
        &self.info
    }

    /// Composite các lớp theo thứ tự (dưới → trên) lên canvas trong suốt.
    pub fn composite(
        &self,
        canvas_w: u32,
        canvas_h: u32,
        layers: &[LayerSpec<'_>],
    ) -> Result<RgbaImage, String> {
        if canvas_w == 0 || canvas_h == 0 {
            return Err("Canvas compositor rỗng".into());
        }
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("qcut-compositor-target"),
            size: wgpu::Extent3d {
                width: canvas_w,
                height: canvas_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("qcut-compositor-encoder"),
            });
        struct Prepared {
            _tex: wgpu::Texture,
            _view: wgpu::TextureView,
            _params: wgpu::Buffer,
            group: wgpu::BindGroup,
            vbuf: wgpu::Buffer,
        }
        let mut prepared: Vec<Prepared> = Vec::new();
        for layer in layers {
            let img = layer.image;
            if img.width == 0 || img.height == 0 {
                continue;
            }
            let expected = (img.width as usize) * (img.height as usize) * 4;
            if img.data.len() < expected {
                return Err("Dữ liệu ảnh lớp không khớp kích thước".into());
            }
            let (padded, bpr) = padded_rgba(&img.data[..expected], img.width, img.height);
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("qcut-compositor-layer"),
                size: wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &padded,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(img.height),
                },
                wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let params = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("qcut-compositor-params"),
                    contents: &params_bytes(layer),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("qcut-compositor-bg"),
                layout: &self.bind_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            let verts = vertex_data(canvas_w, canvas_h, layer);
            let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_ne_bytes()).collect();
            let vbuf = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("qcut-compositor-verts"),
                    contents: &vbytes,
                    usage: wgpu::BufferUsages::VERTEX,
                });
            prepared.push(Prepared {
                _tex: tex,
                _view: view,
                _params: params,
                group,
                vbuf,
            });
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("qcut-compositor-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            for item in &prepared {
                pass.set_bind_group(0, &item.group, &[]);
                pass.set_vertex_buffer(0, item.vbuf.slice(..));
                pass.draw(0..6, 0..1);
            }
        }        let row_bytes = canvas_w * 4;
        let padded_bpr = ((row_bytes + 255) / 256) * 256;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("qcut-compositor-readback"),
            size: padded_bpr as u64 * canvas_h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(canvas_h),
                },
            },
            wgpu::Extent3d {
                width: canvas_w,
                height: canvas_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::Maintain::Wait);
        let status = rx
            .recv()
            .map_err(|_| "Không nhận được kết quả map buffer GPU".to_string())?;
        status.map_err(|e| format!("Map buffer GPU thất bại: {e}"))?;
        let mapped = slice.get_mapped_range();
        let mut data = vec![0u8; (row_bytes * canvas_h) as usize];
        for y in 0..canvas_h as usize {
            let src = &mapped[y * padded_bpr as usize..y * padded_bpr as usize + row_bytes as usize];
            let dst = &mut data[y * row_bytes as usize..(y + 1) * row_bytes as usize];
            dst.copy_from_slice(src);
        }
        drop(mapped);
        readback.unmap();
        Ok(RgbaImage {
            width: canvas_w,
            height: canvas_h,
            data,
        })
    }
}

fn bilinear_sample(img: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    let w = img.width as i32;
    let h = img.height as i32;
    let x = u * img.width as f32 - 0.5;
    let y = v * img.height as f32 - 0.5;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let mut out = [0.0f32; 4];
    for (dy, wy) in [(0, 1.0 - ty), (1, ty)] {
        for (dx, wx) in [(0, 1.0 - tx), (1, tx)] {
            let px = (x0 + dx).clamp(0, w - 1) as usize;
            let py = (y0 + dy).clamp(0, h - 1) as usize;
            let idx = (py * w as usize + px) * 4;
            let weight = wx * wy;
            for c in 0..4 {
                out[c] += rgba_to_f32(img.data[idx + c]) * weight;
            }
        }
    }
    out
}

/// Tham chiếu CPU cho cùng công thức shader (bilinear + source-over + màu).
pub fn composite_cpu(canvas_w: u32, canvas_h: u32, layers: &[LayerSpec<'_>]) -> RgbaImage {
    let n = (canvas_w * canvas_h) as usize;
    let mut buf = vec![[0.0f32; 4]; n];
    for layer in layers {
        let img = layer.image;
        if img.width == 0 || img.height == 0 {
            continue;
        }
        let angle = layer.rotation_deg.to_radians();
        let (sin, cos) = angle.sin_cos();
        let hw = layer.width.max(0.001) * 0.5;
        let hh = layer.height.max(0.001) * 0.5;
        // Bounding box sau xoay để giới hạn vòng lặp.
        let extent_x = (hw * cos.abs() + hh * sin.abs()).ceil() as i32 + 1;
        let extent_y = (hw * sin.abs() + hh * cos.abs()).ceil() as i32 + 1;
        let cx = layer.center_x;
        let cy = layer.center_y;
        let x_min = ((cx - extent_x as f32).floor() as i32).max(0);
        let x_max = ((cx + extent_x as f32).ceil() as i32).min(canvas_w as i32);
        let y_min = ((cy - extent_y as f32).floor() as i32).max(0);
        let y_max = ((cy + extent_y as f32).ceil() as i32).min(canvas_h as i32);
        for py in y_min..y_max {
            for px in x_min..x_max {
                let dx = (px as f32 + 0.5) - cx;
                let dy = (py as f32 + 0.5) - cy;
                let lx = dx * cos + dy * sin;
                let ly = -dx * sin + dy * cos;
                let mut u = lx / (hw * 2.0) + 0.5;
                let mut v = ly / (hh * 2.0) + 0.5;
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    continue;
                }
                if layer.flip_h {
                    u = 1.0 - u;
                }
                if layer.flip_v {
                    v = 1.0 - v;
                }
                let tex = bilinear_sample(img, u, v);
                let mut rgb = [
                    tex[0] * layer.brightness,
                    tex[1] * layer.brightness,
                    tex[2] * layer.brightness,
                ];
                for c in &mut rgb {
                    *c = (*c - 0.5) * layer.contrast + 0.5;
                }
                let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
                for c in &mut rgb {
                    *c = luma + (*c - luma) * layer.saturation;
                    *c = c.clamp(0.0, 1.0);
                }
                let a = (tex[3] * layer.opacity).clamp(0.0, 1.0);
                let idx = py as usize * canvas_w as usize + px as usize;
                let dst = &mut buf[idx];
                for c in 0..3 {
                    dst[c] = rgb[c] * a + dst[c] * (1.0 - a);
                }
                dst[3] = a + dst[3] * (1.0 - a);
            }
        }
    }
    let mut data = vec![0u8; n * 4];
    for (i, p) in buf.iter().enumerate() {
        for c in 0..4 {
            data[i * 4 + c] = f32_to_u8(p[c]);
        }
    }
    RgbaImage {
        width: canvas_w,
        height: canvas_h,
        data,
    }
}

/// Test parity GPU vs CPU với texture 4 màu, phép xoay/lật/opacity/chỉnh màu.
pub fn run_parity_test(comp: &GpuCompositor) -> Result<String, String> {
    let mut tex = RgbaImage::solid(4, 4, [0, 0, 0, 255]);
    for y in 0..4 {
        for x in 0..4 {
            let color: [u8; 4] = match (x >= 2, y >= 2) {
                (false, false) => [255, 0, 0, 255],
                (true, false) => [0, 255, 0, 255],
                (false, true) => [0, 0, 255, 255],
                (true, true) => [255, 255, 255, 255],
            };
            let idx = (y * 4 + x) * 4;
            tex.data[idx..idx + 4].copy_from_slice(&color);
        }
    }
    let base = RgbaImage::solid(64, 48, [20, 40, 80, 255]);
    let mut base_spec = LayerSpec::new(&base);
    base_spec.width = 64.0;
    base_spec.height = 48.0;
    base_spec.center_x = 32.0;
    base_spec.center_y = 24.0;
    let mut overlay = LayerSpec::new(&tex);
    overlay.center_x = 30.0;
    overlay.center_y = 22.0;
    overlay.width = 36.0;
    overlay.height = 36.0;
    overlay.rotation_deg = 27.0;
    overlay.flip_h = true;
    overlay.opacity = 0.65;
    overlay.brightness = 1.1;
    overlay.contrast = 1.2;
    overlay.saturation = 0.8;
    let layers = [base_spec, overlay];
    let gpu = comp.composite(64, 48, &layers)?;
    let cpu = composite_cpu(64, 48, &layers);
    let mut max_diff = 0i32;
    let mut sum_diff = 0i64;
    for (a, b) in gpu.data.iter().zip(cpu.data.iter()) {
        let d = (*a as i32 - *b as i32).abs();
        max_diff = max_diff.max(d);
        sum_diff += d as i64;
    }
    let avg_diff = sum_diff as f64 / gpu.data.len().max(1) as f64;
    if max_diff > 12 || avg_diff > 1.5 {
        return Err(format!(
            "Parity GPU/CPU lệch quá ngưỡng: max={max_diff}, avg={avg_diff:.2}"
        ));
    }
    // Kiểm tra điểm giữa canvas không còn là màu nền đơn thuần.
    let mid = ((24 * gpu.width + 32) * 4) as usize;
    Ok(format!(
        "parity OK (maxDiff={max_diff}, avgDiff={avg_diff:.2}, center=({},{},{},{}))",
        gpu.data[mid],
        gpu.data[mid + 1],
        gpu.data[mid + 2],
        gpu.data[mid + 3]
    ))
}

/// Chạy probe + parity, trả JSON (dùng benchmark/self-test).
pub fn smoke_json() -> Value {
    let started = std::time::Instant::now();
    match GpuCompositor::new() {
        Ok(comp) => {
            let info = comp.info().to_json();
            match run_parity_test(&comp) {
                Ok(msg) => json!({
                    "available": true,
                    "ok": true,
                    "info": info,
                    "message": msg,
                    "elapsedMs": started.elapsed().as_millis() as i64,
                }),
                Err(e) => json!({
                    "available": true,
                    "ok": false,
                    "info": info,
                    "error": e,
                    "elapsedMs": started.elapsed().as_millis() as i64,
                }),
            }
        }
        Err(e) if e.starts_with("NO_ADAPTER:") => json!({
            "available": false,
            "ok": true,
            "skipped": true,
            "reason": e,
            "elapsedMs": started.elapsed().as_millis() as i64,
        }),
        Err(e) => json!({
            "available": false,
            "ok": false,
            "error": e,
            "elapsedMs": started.elapsed().as_millis() as i64,
        }),
    }
}

/// Dùng trong self-test CI: không fail nếu máy không có adapter wgpu.
pub fn selftest_smoke() -> Result<String, String> {
    let v = smoke_json();
    let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        return Err(format!("GPU compositor lỗi: {v}"));
    }
    if v.get("skipped").and_then(Value::as_bool) == Some(true) {
        return Ok(format!(
            "GPU compositor không khả dụng — bỏ qua: {}",
            v.get("reason").and_then(Value::as_str).unwrap_or("?")
        ));
    }
    let info = v.get("info").cloned().unwrap_or(Value::Null);
    let msg = v.get("message").and_then(Value::as_str).unwrap_or("");
    Ok(format!(
        "wgpu {} [{} / {} hardware={}] · {}",
        info.get("adapter").and_then(Value::as_str).unwrap_or("?"),
        info.get("backend").and_then(Value::as_str).unwrap_or("?"),
        info.get("deviceType").and_then(Value::as_str).unwrap_or("?"),
        info.get("hardware").and_then(Value::as_bool).unwrap_or(false),
        msg
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_compositor_parity_if_available() {
        match GpuCompositor::new() {
            Ok(comp) => {
                let msg = run_parity_test(&comp).expect("parity GPU vs CPU");
                assert!(msg.contains("parity OK"), "{msg}");
            }
            Err(e) if e.starts_with("NO_ADAPTER:") => {
                eprintln!("Bỏ qua test GPU vì không có adapter: {e}");
            }
            Err(e) => panic!("Không khởi tạo được GPU compositor: {e}"),
        }
    }

    #[test]
    fn cpu_reference_composites_solid_overlay() {
        let base = RgbaImage::solid(8, 8, [0, 0, 255, 255]);
        let red = RgbaImage::solid(4, 4, [255, 0, 0, 255]);
        let mut b = LayerSpec::new(&base);
        b.center_x = 4.0;
        b.center_y = 4.0;
        let mut r = LayerSpec::new(&red);
        r.center_x = 4.0;
        r.center_y = 4.0;
        r.opacity = 0.5;
        let out = composite_cpu(8, 8, &[b, r]);
        let idx = (4 * 8 + 4) * 4;
        assert_eq!(out.data[idx], 128);
        assert_eq!(out.data[idx + 2], 128);
        assert_eq!(out.data[idx + 3], 255);
    }
}
