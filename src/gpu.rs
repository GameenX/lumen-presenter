//! Module A — GPU background layer (WGSL) running inside egui's wgpu pass.
//!
//! Layer 0 (solid / gradient / radial / motion / media placeholder) is drawn
//! by a fragment shader as a full-rect triangle. Per-draw parameters live in a
//! single dynamic-offset uniform buffer created once at start-up, so the
//! render loop performs no GPU allocations — only a 64-byte `write_buffer`.

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackTrait, wgpu};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU32, Ordering};

const SLOT_STRIDE: u64 = 256;
const SLOTS: u32 = 128;
const UNIFORM_SIZE: u64 = 64;

const SHADER: &str = r#"
struct U {
    color_a: vec4<f32>,
    color_b: vec4<f32>,
    // x = mode, y = time, z = angle (rad), w = opacity
    p: vec4<f32>,
    // x = aspect, y = speed
    q: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var o: VsOut;
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let mode = u.p.x;
    let t = u.p.y;
    let ang = u.p.z;
    let op = u.p.w;
    let aspect = u.q.x;
    let uv = in.uv;
    var f = 0.0;
    var col = vec3<f32>(0.0);
    if (mode < 0.5) {
        col = u.color_a.rgb;
    } else if (mode < 1.5) {
        let d = vec2<f32>(cos(ang), sin(ang));
        f = clamp(dot((uv - 0.5) * vec2<f32>(aspect, 1.0), d) / max(aspect, 1.0) + 0.5, 0.0, 1.0);
        col = mix(u.color_a.rgb, u.color_b.rgb, f);
    } else if (mode < 2.5) {
        let c = (uv - 0.5) * vec2<f32>(aspect, 1.0);
        f = clamp(length(c) * 1.1, 0.0, 1.0);
        col = mix(u.color_a.rgb, u.color_b.rgb, f);
    } else if (mode < 3.5) {
        let p = uv * vec2<f32>(aspect, 1.0) * 2.5;
        let s = t * u.q.y;
        var w = 0.5 + 0.25 * sin(p.x * 1.3 + s) + 0.25 * sin(p.y * 1.9 - s * 0.8 + sin(p.x * 0.7 + s * 0.5));
        w = w + 0.15 * sin(length(p - vec2<f32>(1.5 + sin(s * 0.3), 1.2)) * 3.0 - s);
        f = clamp(w, 0.0, 1.0);
        col = mix(u.color_a.rgb, u.color_b.rgb, f);
        let v = length(uv - 0.5);
        col = col * (1.0 - 0.45 * v * v);
    } else {
        // Media placeholder: slow diagonal bands.
        let band = 0.5 + 0.5 * sin((uv.x * aspect + uv.y) * 10.0 - t * 1.5);
        col = mix(u.color_a.rgb, u.color_b.rgb, band * 0.6);
    }
    return vec4<f32>(col * op, op);
}
"#;

/// GPU objects stored in egui's callback resources.
pub struct BackgroundPipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
}

/// Create the pipeline once. Returns false when no wgpu renderer is available.
pub fn init(render_state: Option<&egui_wgpu::RenderState>) -> bool {
    let Some(rs) = render_state else { return false };
    let device = &rs.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("background.wgsl"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("background.bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: NonZeroU64::new(UNIFORM_SIZE),
            },
            count: None,
        }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("background.layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("background.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: rs.target_format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("background.uniforms"),
        size: SLOT_STRIDE * SLOTS as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("background.bg"),
        layout: &bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &uniforms,
                offset: 0,
                size: NonZeroU64::new(UNIFORM_SIZE),
            }),
        }],
    });
    rs.renderer
        .write()
        .callback_resources
        .insert(BackgroundPipeline {
            pipeline,
            bind_group,
            uniforms,
        });
    true
}

static NEXT_SLOT: AtomicU32 = AtomicU32::new(0);

/// Parameters for one background draw.
#[derive(Clone, Copy)]
pub struct BgParams {
    pub mode: f32,
    pub color_a: [f32; 4],
    pub color_b: [f32; 4],
    pub time: f32,
    pub angle: f32,
    pub opacity: f32,
    pub aspect: f32,
    pub speed: f32,
}

struct BgCallback {
    slot: u32,
    bytes: [u8; UNIFORM_SIZE as usize],
}

impl BgCallback {
    fn new(p: BgParams) -> Self {
        let floats: [f32; 16] = [
            p.color_a[0],
            p.color_a[1],
            p.color_a[2],
            p.color_a[3],
            p.color_b[0],
            p.color_b[1],
            p.color_b[2],
            p.color_b[3],
            p.mode,
            p.time,
            p.angle,
            p.opacity,
            p.aspect,
            p.speed,
            0.0,
            0.0,
        ];
        let mut bytes = [0u8; UNIFORM_SIZE as usize];
        for (i, f) in floats.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&f.to_le_bytes());
        }
        let slot = NEXT_SLOT.fetch_add(1, Ordering::Relaxed) % SLOTS;
        Self { slot, bytes }
    }
}

impl CallbackTrait for BgCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(r) = resources.get::<BackgroundPipeline>() {
            queue.write_buffer(&r.uniforms, self.slot as u64 * SLOT_STRIDE, &self.bytes);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(r) = resources.get::<BackgroundPipeline>() {
            pass.set_pipeline(&r.pipeline);
            pass.set_bind_group(0, &r.bind_group, &[(self.slot as u64 * SLOT_STRIDE) as u32]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Add a GPU background draw covering `rect` (clipped by the painter's clip rect).
pub fn paint(painter: &egui::Painter, rect: egui::Rect, params: BgParams) {
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        BgCallback::new(params),
    ));
}
