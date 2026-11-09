//! NDI outputs: each enabled NDI screen is drawn off-screen with the same
//! compositor as the windows, rendered by the GPU into its own texture,
//! copied back without blocking (two read-back buffers in flight) and handed
//! to that screen's NDI sender thread.
//!
//! Turning a screen group off does NOT stop its NDI sources: the output fades
//! out like "Clear All" and keeps sending a cleared picture (screen colour or
//! black), so receivers (switchers, streaming PCs) never lose the connection.

use super::*;
use crate::ndi::{self, NdiFrame, NdiSender, PixelFormat};
use eframe::egui_wgpu::{self, wgpu};
use std::sync::atomic::{AtomicU8, Ordering};

const IDLE: u8 = 0;
const MAPPING: u8 = 1;
const READY: u8 = 2;

struct ReadBuf {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    /// Post-processing recorded when the frame was rendered.
    post: Post,
}

/// CPU work applied to a read-back frame before it goes to NDI.
#[derive(Clone, Copy, Default)]
struct Post {
    /// Keyed output and its encoding (None = opaque output).
    alpha: Option<AlphaMode>,
    /// Fade-out opacity for keyed outputs (1 = fully visible).
    opacity: f32,
}

pub(super) struct NdiOutput {
    screen_id: u64,
    name: String,
    size: [u32; 2],
    rate: (i32, i32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    padded_row: u32,
    bufs: [ReadBuf; 2],
    next: usize,
    format: PixelFormat,
    last: Instant,
    pub sender: NdiSender,
    /// Self-test: save a frame (as it is sent) as a PNG here.
    dump: Option<std::path::PathBuf>,
    /// When the screen group was turned off (fading to / showing a cleared picture).
    off_since: Option<Instant>,
    /// Cached cleared frame (colour it was built for + packed pixels).
    blank: Option<([u8; 4], Vec<u8>)>,
}

/// What the Screen Configuration window shows for an NDI screen.
#[derive(Clone, Default)]
pub(super) struct NdiStatus {
    pub running: bool,
    pub connections: i32,
    pub frames: u64,
    pub error: Option<String>,
    /// Screen group is off: the source keeps sending a cleared picture.
    pub cleared: bool,
}

impl PresenterApp {
    /// Called once per frame after the UI is built.
    pub(super) fn update_ndi(&mut self, ctx: &egui::Context) {
        let Some(rs) = self.render_state.clone() else { return };
        // Every NDI screen; a source starts the first time its group is turned
        // on and then keeps running (cleared) while the group is off.
        let (aud_on, stage_on) = (self.audience_open, self.stage_open);
        let enabled = move |s: &ScreenConfig| match s.kind {
            ScreenKind::Audience => aud_on,
            ScreenKind::Stage => stage_on,
        };
        let wanted: Vec<ScreenConfig> =
            self.lib.settings.screens.iter().filter(|s| s.output == OutputKind::Ndi).cloned().collect();
        // Stop outputs whose screen was removed / switched away from NDI or whose settings changed.
        self.ndi_outputs.retain(|o| {
            wanted.iter().any(|s| s.id == o.screen_id && s.output_name == o.name && s.resolution == o.size && ndi::mode_rate(&s.mode) == o.rate)
        });
        // Retry failed sources when the operator turns the group on again.
        self.ndi_errors.retain(|id, _| wanted.iter().any(|s| s.id == *id && enabled(s)));
        for s in &wanted {
            if !enabled(s) || self.ndi_outputs.iter().any(|o| o.screen_id == s.id) || self.ndi_errors.contains_key(&s.id) {
                continue;
            }
            match create_output(&rs, s) {
                Ok(o) => self.ndi_outputs.push(o),
                Err(e) => {
                    self.notify(format!("NDI \"{}\": {e}", s.output_name));
                    self.ndi_errors.insert(s.id, e);
                }
            }
        }
        if self.ndi_outputs.is_empty() {
            return;
        }
        // Drive pending map callbacks without waiting.
        let _ = rs.device.poll(wgpu::PollType::Poll);
        let cx = self.paint_ctx();
        let look = self.live_look();
        let clock = clock_text();
        let identify = self.identify_until.is_some_and(|t| Instant::now() < t);
        let fade = self.slide_transition().1.max(self.media_transition().1).clamp(0.0, 3.0);
        for o in &mut self.ndi_outputs {
            o.harvest();
            let Some(screen) = wanted.iter().find(|s| s.id == o.screen_id) else { continue };
            // Track on/off: off = "Clear All" on this output only.
            match (enabled(screen), o.off_since) {
                (true, Some(_)) => o.off_since = None,
                (false, None) => o.off_since = Some(Instant::now()),
                _ => {}
            }
            let interval = o.rate.1 as f32 / o.rate.0.max(1) as f32;
            if o.last.elapsed().as_secs_f32() < interval * 0.95 {
                continue;
            }
            let keyed = screen.keyed();
            let base = if keyed { Rgba([0, 0, 0, 0]) } else { screen.screen_color.unwrap_or(Rgba::rgb(0, 0, 0)) };
            let off_t = o.off_since.map(|t| if fade <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() / fade).clamp(0.0, 1.0) });
            if off_t == Some(1.0) {
                // Fully cleared: send a solid frame straight from the CPU (no GPU work).
                o.last = Instant::now();
                o.push_blank(base);
                continue;
            }
            let free = (0..2).map(|i| (o.next + i) % 2).find(|&i| o.bufs[i].state.load(Ordering::Acquire) == IDLE);
            let Some(slot) = free else { continue };
            o.last = Instant::now();
            // Paint into a private layer, then take the shapes back out so they
            // never appear in the operator window.
            let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new(("ndi_layer", o.screen_id)));
            let canvas = Rect::from_min_size(egui::Pos2::ZERO, vec2(o.size[0] as f32, o.size[1] as f32));
            let mut painter = ctx.layer_painter(layer);
            painter.set_clip_rect(canvas);
            paint_screen_ndi(&painter, canvas, screen, &look, &self.live, cx, &clock, identify);
            let mut post = Post { alpha: keyed.then_some(screen.alpha_mode), opacity: 1.0 };
            if let Some(t) = off_t {
                // Fading out like Clear All: over the screen colour, or towards
                // full transparency when keyed.
                let a = t * t * (3.0 - 2.0 * t);
                if keyed {
                    post.opacity = 1.0 - a;
                } else {
                    painter.rect_filled(canvas, 0.0, base.to_color().gamma_multiply(a));
                }
            }
            let shapes: Vec<egui::epaint::ClippedShape> =
                ctx.graphics_mut(|g| std::mem::take(g.entry(layer)).all_entries().cloned().collect());
            let prims = ctx.tessellate(shapes, 1.0);
            o.render(&rs, &prims, slot, keyed, post);
            o.next = (slot + 1) % 2;
        }
    }

    /// Status per screen id, for the Screen Configuration window.
    pub(super) fn ndi_status(&self, screen_id: u64) -> NdiStatus {
        if let Some(e) = self.ndi_errors.get(&screen_id) {
            return NdiStatus { error: Some(e.clone()), ..Default::default() };
        }
        match self.ndi_outputs.iter().find(|o| o.screen_id == screen_id) {
            Some(o) => NdiStatus {
                running: true,
                connections: o.sender.connections.load(Ordering::Relaxed),
                frames: o.sender.frames_sent.load(Ordering::Relaxed),
                error: None,
                cleared: o.off_since.is_some(),
            },
            None => NdiStatus::default(),
        }
    }
}

fn paint_screen_ndi(
    p: &egui::Painter,
    rect: Rect,
    screen: &ScreenConfig,
    look: &Look,
    live: &Live,
    cx: PaintCtx,
    clock: &str,
    identify: bool,
) {
    if !screen.keyed() {
        p.rect_filled(rect, 0.0, Color32::BLACK);
    }
    super::screens::paint_screen(p, rect, screen, look, live, cx, clock, identify);
}

fn create_output(rs: &egui_wgpu::RenderState, s: &ScreenConfig) -> Result<NdiOutput, String> {
    let format = match rs.target_format {
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => PixelFormat::Bgra,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => PixelFormat::Rgba,
        other => return Err(format!("unsupported GPU surface format {other:?}")),
    };
    let rate = ndi::mode_rate(&s.mode);
    let name = if s.output_name.trim().is_empty() { s.name.clone() } else { s.output_name.trim().to_owned() };
    let sender = NdiSender::start(&name, rate)?;
    let [w, h] = [s.resolution[0].clamp(16, 7680), s.resolution[1].clamp(16, 4320)];
    let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ndi.target"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: rs.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let padded_row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let make_buf = || ReadBuf {
        buffer: rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ndi.readback"),
            size: padded_row as u64 * h as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        state: Arc::new(AtomicU8::new(IDLE)),
        post: Post::default(),
    };
    Ok(NdiOutput {
        screen_id: s.id,
        name: s.output_name.clone(),
        size: s.resolution,
        rate,
        texture,
        view,
        padded_row,
        bufs: [make_buf(), make_buf()],
        next: 0,
        format,
        last: Instant::now() - std::time::Duration::from_secs(1),
        sender,
        dump: std::env::var_os("LUMEN_NDI_SELFTEST").map(std::path::PathBuf::from),
        off_since: None,
        blank: None,
    })
}

impl NdiOutput {
    fn dims(&self) -> [u32; 2] {
        [self.size[0].clamp(16, 7680), self.size[1].clamp(16, 4320)]
    }

    /// Render the tessellated frame into the texture and start an async read-back.
    fn render(&mut self, rs: &egui_wgpu::RenderState, prims: &[egui::ClippedPrimitive], slot: usize, keyed: bool, post: Post) {
        let [w, h] = self.dims();
        let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: 1.0 };
        let mut encoder = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ndi.encoder") });
        let mut renderer = rs.renderer.write();
        let extra = renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, prims, &sd);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ndi.pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if keyed { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            renderer.render(&mut pass, prims, &sd);
        }
        drop(renderer);
        self.bufs[slot].post = post;
        let buf = &self.bufs[slot];
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf.buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.padded_row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        rs.queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        buf.state.store(MAPPING, Ordering::Release);
        let state = buf.state.clone();
        buf.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            state.store(if r.is_ok() { READY } else { IDLE }, Ordering::Release);
        });
    }

    /// Send a solid "cleared" frame (cached; rebuilt only when the colour changes).
    fn push_blank(&mut self, color: Rgba) {
        let [w, h] = self.dims();
        let [r, g, b, a] = color.0;
        let a = if a == 0 { 0 } else { 255 };
        let px = match self.format {
            PixelFormat::Bgra => [b, g, r, a],
            PixelFormat::Rgba => [r, g, b, a],
        };
        let fresh = self.blank.as_ref().is_none_or(|(c, d)| *c != px || d.len() != (w * h * 4) as usize);
        if fresh {
            let mut data = Vec::with_capacity((w * h * 4) as usize);
            for _ in 0..w * h {
                data.extend_from_slice(&px);
            }
            self.blank = Some((px, data));
        }
        if let Some((_, data)) = &self.blank {
            self.sender.push(NdiFrame { width: w, height: h, format: self.format, data: data.clone(), alpha: None });
        }
    }

    /// Copy finished read-backs into packed frames for the NDI thread.
    fn harvest(&mut self) {
        let [w, h] = self.dims();
        for buf in &self.bufs {
            if buf.state.load(Ordering::Acquire) != READY {
                continue;
            }
            if let Ok(mapped) = buf.buffer.slice(..).get_mapped_range() {
                let row = (w * 4) as usize;
                let mut data = Vec::with_capacity(row * h as usize);
                for y in 0..h as usize {
                    let start = y * self.padded_row as usize;
                    data.extend_from_slice(&mapped[start..start + row]);
                }
                let dump_now = self.dump.is_some() && self.sender.frames_sent.load(Ordering::Relaxed) >= 60;
                if let Some(path) = if dump_now { self.dump.take() } else { None } {
                    let mut rgba = data.clone();
                    if let Some(m) = buf.post.alpha {
                        crate::ndi::post_process(&mut rgba, m, buf.post.opacity);
                    }
                    if self.format == PixelFormat::Bgra {
                        for px in rgba.chunks_exact_mut(4) {
                            px.swap(0, 2);
                        }
                    }
                    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                        let _ = img.save(&path);
                    }
                }
                self.sender.push(NdiFrame { width: w, height: h, format: self.format, data, alpha: buf.post.alpha.map(|m| (m, buf.post.opacity)) });
            }
            buf.buffer.unmap();
            buf.state.store(IDLE, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_and_premultiplied() {
        // Half-transparent white as the GPU produces it (premultiplied).
        let gpu = [128u8, 128, 128, 128, 0, 0, 0, 0, 255, 255, 255, 255];
        let mut pre = gpu;
        crate::ndi::post_process(&mut pre, AlphaMode::Premultiplied, 1.0);
        assert_eq!(pre, gpu, "premultiplied is sent as rendered");
        let mut st = gpu;
        crate::ndi::post_process(&mut st, AlphaMode::Straight, 1.0);
        assert_eq!(&st[..4], &[255, 255, 255, 128], "straight: full colour + separate alpha");
        assert_eq!(&st[4..8], &[0, 0, 0, 0], "transparent background");
        assert_eq!(&st[8..], &[255, 255, 255, 255]);
        let mut faded = gpu;
        crate::ndi::post_process(&mut faded, AlphaMode::Premultiplied, 0.5);
        assert_eq!(&faded[8..], &[127, 127, 127, 127], "fade-out scales colour and alpha");
    }
}
