//! Module A — multilayer compositor.
//!
//! The same paint routine renders the operator preview, the audience window
//! and thumbnails, so what the operator sees is exactly what goes out.
//!
//! Layers (bottom → top):
//! * 0 Background — GPU shader (solid / gradient / radial / motion / media)
//! * 1 Props & overlays — logo, watermark, lower thirds, message banner
//! * 2 Slide content — text with shadow, auto-fit, parallel columns
//! * 3 Masks / stage — audience timer overlay; the stage display is its own view
//!
//! Transitions are evaluated from timestamps each frame (no per-frame state
//! mutation), so any number of views can render the same live state.

use crate::gpu::{self, BgParams};
use crate::model::{
    Background, BuildEffect, BuildPair, Element, ElementKind, FontFace, MediaSource, Prop, PropKind, Rgba, ShapeKind, TextAlign,
    TextStyle, TextTransform, TransitionKind, VAlign,
};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use std::time::Instant;

/// Reference canvas height that text sizes are authored for.
pub const CANVAS_H: f32 = 1080.0;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct LiveSlide {
    pub text: String,
    pub footer: String,
    pub parallel: Vec<String>,
    pub style: TextStyle,
    pub notes: String,
    /// (presentation id, slide index)
    pub source: Option<(u64, usize)>,
    /// Elements added in the editor (front first).
    pub elements: Vec<Element>,
    /// Build In / Out of the main text.
    pub text_build: BuildPair,
    /// When the slide went live (drives Build In); None = fully built.
    pub shown_at: Option<Instant>,
}

/// A layer whose content can change with a transition.
pub struct Layer<T> {
    pub current: Option<T>,
    pub previous: Option<T>,
    pub started: Instant,
    pub kind: TransitionKind,
    pub secs: f32,
}

impl<T> Default for Layer<T> {
    fn default() -> Self {
        Self {
            current: None,
            previous: None,
            started: Instant::now(),
            kind: TransitionKind::Cut,
            secs: 0.0,
        }
    }
}

impl<T> Layer<T> {
    pub fn set(&mut self, value: Option<T>, kind: TransitionKind, secs: f32) {
        self.previous = self.current.take();
        self.current = value;
        self.started = Instant::now();
        self.kind = kind;
        self.secs = secs;
    }
    /// Eased 0→1 progress.
    pub fn progress(&self, now: Instant) -> f32 {
        if self.kind == TransitionKind::Cut || self.secs <= 0.0 {
            return 1.0;
        }
        let t =
            (now.saturating_duration_since(self.started).as_secs_f32() / self.secs).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    pub fn animating(&self, now: Instant) -> bool {
        self.progress(now) < 1.0
    }
}

/// Everything that is currently "on air".
#[derive(Default)]
pub struct Live {
    pub background: Layer<Background>,
    pub slide: Layer<LiveSlide>,
    pub props: Vec<(Prop, Instant)>,
    pub message: Option<(String, Instant)>,
    pub next_slide: Option<LiveSlide>,
    pub stage_message: String,
    /// Text of the timer overlay shown on the audience (Layer 3), if enabled.
    pub audience_timer: Option<String>,
    /// Main stage timer readout and clock text.
    pub stage_timer: Option<(String, String, bool)>,
    /// Slide sent to stage screens only (Presentation → Show Slide on Stage Screens Only).
    pub stage_only: Option<LiveSlide>,
    /// Show a test pattern on top of everything (View → Test Patterns).
    pub test_pattern: bool,
    /// Per-screen theme override / mask resolved from the live look (by screen id).
    pub overrides: std::collections::HashMap<u64, OutputOverride>,
}

/// What a look's Presentation and Mask buttons do to one screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputOverride {
    /// Slides on this screen are shown with this style (theme slide look).
    pub style: Option<TextStyle>,
    /// The theme slide's further text styles, applied in order to the slide's text elements.
    pub extra: Vec<TextStyle>,
    /// Mask: this background is drawn over the output except inside the style's text box.
    pub mask: Option<(TextStyle, Background)>,
}

impl Live {
    pub fn animating(&self, now: Instant) -> bool {
        self.background.animating(now)
            || self.slide.animating(now)
            || self
                .props
                .iter()
                .any(|(_, t)| now.saturating_duration_since(*t).as_secs_f32() < 0.5)
    }
    pub fn is_clear(&self) -> bool {
        self.background.current.is_none()
            && self.slide.current.is_none()
            && self.props.is_empty()
            && self.message.is_none()
    }
}

/// Paint context shared by all views in a frame.
#[derive(Clone, Copy)]
pub struct PaintCtx {
    pub now: Instant,
    pub time: f32,
    pub gpu: bool,
}

// ---------------------------------------------------------------------------
// Layer 0 — background
// ---------------------------------------------------------------------------

pub fn paint_background(
    p: &egui::Painter,
    rect: Rect,
    bg: &Background,
    alpha: f32,
    cx: PaintCtx,
    label: bool,
) {
    if alpha <= 0.0 {
        return;
    }
    if let Background::Image { path } = bg {
        paint_image_cover(p, rect, path, alpha);
        return;
    }
    let mut video_error = None;
    if let Background::Video { path } = bg {
        match video_texture(p.ctx(), path) {
            Ok(Some(tex)) => {
                paint_texture_cover(p, rect, &tex, alpha);
                return;
            }
            Ok(None) => {
                // First frame on its way.
                p.rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(alpha));
                return;
            }
            Err(e) => video_error = Some(e),
        }
    }
    let (a, b) = bg.colors();
    let aspect = rect.width() / rect.height().max(1.0);
    if cx.gpu {
        let (mode, angle, speed) = match bg {
            Background::Solid(_) => (0.0, 0.0, 0.0),
            Background::Linear { angle_deg, .. } => (1.0, angle_deg.to_radians(), 0.0),
            Background::Radial { .. } => (2.0, 0.0, 0.0),
            Background::Motion { speed, .. } => (3.0, 0.0, *speed),
            Background::Video { .. } | Background::Capture { .. } | Background::Image { .. } => (4.0, 0.0, 1.0),
        };
        gpu::paint(
            p,
            rect,
            BgParams {
                mode,
                color_a: a.to_f32(),
                color_b: b.to_f32(),
                time: cx.time,
                angle,
                opacity: alpha,
                aspect,
                speed,
            },
        );
    } else {
        paint_gradient_mesh(p, rect, bg, alpha, cx.time);
    }
    if label {
        let note = match bg {
            Background::Video { path } => Some(format!(
                "▶ {}\n{}",
                std::path::Path::new(path)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or(path),
                video_error.as_deref().unwrap_or("video cannot be played")
            )),
            Background::Capture { name } => Some(format!(
                "◉ {name}\ncapture input is not included in this version"
            )),
            _ => None,
        };
        if let Some(note) = note {
            let size = (rect.height() * 0.035).max(8.0);
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                note,
                FontId::proportional(size),
                Color32::from_white_alpha((200.0 * alpha) as u8),
            );
        }
    }
}

/// CPU fallback (and cheap thumbnails): 4-vertex gradient mesh.
pub fn paint_gradient_mesh(p: &egui::Painter, rect: Rect, bg: &Background, alpha: f32, time: f32) {
    if let Background::Image { path } = bg {
        paint_image_cover(p, rect, path, alpha);
        return;
    }
    if let Background::Video { path } = bg {
        if let Ok(tex) = video_texture(p.ctx(), path) {
            match tex {
                Some(tex) => paint_texture_cover(p, rect, &tex, alpha),
                None => {
                    p.rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(alpha));
                }
            }
            return;
        }
    }
    let (a, b) = bg.colors();
    let (ca, cb) = (
        a.to_color().gamma_multiply(alpha),
        b.to_color().gamma_multiply(alpha),
    );
    let lerp = |t: f32| lerp_color(ca, cb, t.clamp(0.0, 1.0));
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let colors: [Color32; 4] = match bg {
        Background::Solid(_) => [ca; 4],
        Background::Linear { angle_deg, .. } => {
            let d = vec2(angle_deg.to_radians().cos(), angle_deg.to_radians().sin());
            let c = rect.center();
            let half = (rect.width().abs() * d.x.abs() + rect.height().abs() * d.y.abs()) * 0.5;
            corners.map(|q| lerp(((q - c).dot(d) / half.max(1.0)) * 0.5 + 0.5))
        }
        Background::Radial { .. } => [cb, cb, cb, cb],
        Background::Motion { speed, .. } => {
            let s = time * speed;
            [
                lerp(0.5 + 0.4 * s.sin()),
                lerp(0.5 + 0.4 * (s + 1.7).sin()),
                lerp(0.5 + 0.4 * (s + 3.1).sin()),
                lerp(0.5 + 0.4 * (s + 4.4).sin()),
            ]
        }
        Background::Video { .. } | Background::Capture { .. } | Background::Image { .. } => [ca, cb, ca, cb],
    };
    let mut mesh = egui::Mesh::default();
    for (pos, col) in corners.iter().zip(colors) {
        mesh.colored_vertex(*pos, col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
    if matches!(bg, Background::Radial { .. }) {
        // Soft centre glow for radial thumbnails.
        let r = rect.height() * 0.6;
        p.circle_filled(rect.center(), r * 0.8, lerp(0.35).gamma_multiply(0.7));
        p.circle_filled(rect.center(), r * 0.45, ca);
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

// ---------------------------------------------------------------------------
// Layer 2 — slide text
// ---------------------------------------------------------------------------

/// Paint slide text into `rect` (the canvas). `scale` and `offset` support zoom/push.
pub fn paint_slide(
    p: &egui::Painter,
    rect: Rect,
    slide: &LiveSlide,
    alpha: f32,
    scale: f32,
    offset: Vec2,
) {
    paint_slide_anim(p, rect, slide, alpha, scale, offset, None);
}

/// Like [`paint_slide`]; `out` is the progress (0..1) of this slide leaving
/// the screen, which drives the elements' Build Out.
pub fn paint_slide_anim(
    p: &egui::Painter,
    rect: Rect,
    slide: &LiveSlide,
    alpha: f32,
    scale: f32,
    offset: Vec2,
    out: Option<f32>,
) {
    if alpha <= 0.0 {
        return;
    }
    let k = rect.height() / CANVAS_H * scale;
    let center = rect.center() + offset;
    let canvas = Rect::from_center_size(center, rect.size() * scale);
    let since = slide.shown_at.map(|t| t.elapsed().as_secs_f32());

    // Added elements, back to front (list order is front first).
    for el in slide.elements.iter().rev() {
        let (r, a) = build_anim(element_rect(canvas, &el.style), canvas, &el.build, since, out);
        if a > 0.0 {
            paint_element(p, r, el, alpha * a * el.style.opacity, k);
        }
    }

    // The slide's main text box.
    let style = &slide.style;
    let (area, a_main) = build_anim(text_box(canvas, style), canvas, &slide.text_build, since, out);
    let a_main = a_main * alpha * style.opacity.clamp(0.0, 1.0);
    if a_main > 0.0 {
        paint_box(p, area, style, a_main, k, &ShapeOutline::Rect);
        let pad = canvas.height() * style.padding.max(0.0) + if style.box_fill.is_some() { canvas.height() * 0.015 } else { 0.0 };
        let area = apply_margins(area.shrink(pad.min(area.width() * 0.45).min(area.height() * 0.45)), style, k);
        let mut columns: Vec<&str> = vec![slide.text.as_str()];
        columns.extend(slide.parallel.iter().map(String::as_str));
        let n = columns.len() as f32;
        let gap = if columns.len() > 1 { canvas.width() * 0.03 } else { 0.0 };
        let col_w = (area.width() - gap * (n - 1.0)) / n;
        let base = if columns.len() > 1 { style.size * 0.75 } else { style.size };
        for (i, text) in columns.iter().enumerate() {
            let col = Rect::from_min_size(pos2(area.min.x + i as f32 * (col_w + gap), area.min.y), vec2(col_w, area.height()));
            paint_fitted_text(p, col, &transform_text(text, style), base * k, style, a_main, k);
        }
    }
    if !slide.footer.is_empty() {
        let size = (style.size * 0.42 * k).max(5.0);
        let pos = pos2(canvas.center().x, canvas.max.y - canvas.height() * 0.06);
        let col = style.color.to_color().gamma_multiply(0.85 * alpha);
        if style.shadow {
            p.text(
                pos + vec2(1.5, 1.5) * k.max(0.4),
                Align2::CENTER_CENTER,
                &slide.footer,
                FontId::proportional(size),
                Color32::from_black_alpha((150.0 * alpha) as u8),
            );
        }
        p.text(pos, Align2::CENTER_CENTER, &slide.footer, FontId::proportional(size), col);
    }
}

/// The text box of a style inside a canvas rect.
pub fn text_box(canvas: Rect, style: &TextStyle) -> Rect {
    element_rect(canvas, style)
}

/// An element's rectangle inside a canvas rect.
pub fn element_rect(canvas: Rect, style: &TextStyle) -> Rect {
    let [x, y, w, h] = style.box_rect;
    Rect::from_min_size(
        canvas.min + vec2(x * canvas.width(), y * canvas.height()),
        vec2(w.max(0.005) * canvas.width(), h.max(0.005) * canvas.height()),
    )
}

/// Apply Build In (time since the slide went live) and Build Out (leaving
/// progress) to an element's rect; returns the moved rect and an alpha factor.
fn build_anim(rect: Rect, canvas: Rect, build: &BuildPair, since: Option<f32>, out: Option<f32>) -> (Rect, f32) {
    let mut r = rect;
    let mut a = 1.0;
    let mut apply = |effect: BuildEffect, hidden: f32| {
        // `hidden` = 0 fully shown … 1 fully hidden.
        let h = hidden.clamp(0.0, 1.0);
        let e = h * h * (3.0 - 2.0 * h);
        match effect {
            BuildEffect::None => {}
            BuildEffect::Fade => a *= 1.0 - e,
            BuildEffect::FlyLeft => r = r.translate(vec2(-(r.max.x - canvas.min.x) * e, 0.0)),
            BuildEffect::FlyRight => r = r.translate(vec2((canvas.max.x - r.min.x) * e, 0.0)),
            BuildEffect::FlyTop => r = r.translate(vec2(0.0, -(r.max.y - canvas.min.y) * e)),
            BuildEffect::FlyBottom => r = r.translate(vec2(0.0, (canvas.max.y - r.min.y) * e)),
            BuildEffect::Zoom => {
                r = Rect::from_center_size(r.center(), r.size() * (1.0 - 0.6 * e));
                a *= 1.0 - e;
            }
        }
    };
    if let (Some(t), true) = (since, build.build_in.effect != BuildEffect::None) {
        let d = build.build_in.duration.max(0.01);
        let p = ((t - build.build_in.delay) / d).clamp(0.0, 1.0);
        apply(build.build_in.effect, 1.0 - p);
    }
    if let (Some(o), true) = (out, build.build_out.effect != BuildEffect::None) {
        apply(build.build_out.effect, o);
    }
    (r, a)
}

/// Outline used for fills / strokes of a box.
enum ShapeOutline {
    Rect,
    Points(Vec<Pos2>),
}

/// Fill, outline and shadow of a box or shape.
fn paint_box(p: &egui::Painter, r: Rect, style: &TextStyle, alpha: f32, k: f32, outline: &ShapeOutline) {
    let corner = (style.box_corner * k).min(r.width().min(r.height()) * 0.5);
    let rotated = style.rotation.abs() > 0.01;
    let pts: Option<Vec<Pos2>> = match outline {
        ShapeOutline::Points(pts) => Some(pts.clone()),
        ShapeOutline::Rect if rotated || corner > 0.0 => Some(rotate_points(rounded_rect_points(r, corner), r.center(), style.rotation)),
        ShapeOutline::Rect => None,
    };
    if let Some((c, off)) = style.box_shadow {
        if style.box_fill.is_some() || style.box_stroke.is_some() {
            let d = vec2(off[0], off[1]) * k;
            let col = c.to_color().gamma_multiply(alpha);
            match &pts {
                Some(pts) => fill_fan(p, &pts.iter().map(|q| *q + d).collect::<Vec<_>>(), col),
                None => {
                    p.rect_filled(r.translate(d), 0.0, col);
                }
            }
        }
    }
    if let Some(fill) = style.box_fill {
        let col = fill.to_color().gamma_multiply(alpha);
        match &pts {
            Some(pts) => fill_fan(p, pts, col),
            None => {
                p.rect_filled(r, 0.0, col);
            }
        }
    }
    if let Some((c, w)) = style.box_stroke {
        let stroke = Stroke::new((w * k).max(0.5), c.to_color().gamma_multiply(alpha));
        match &pts {
            Some(pts) => {
                p.add(egui::Shape::closed_line(pts.clone(), stroke));
            }
            None => {
                p.rect_stroke(r, 0.0, stroke, StrokeKind::Inside);
            }
        }
    }
}

/// Fill a star-shaped polygon (convex or not) with a triangle fan from its centroid.
fn fill_fan(p: &egui::Painter, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 {
        return;
    }
    let c = pts.iter().fold(Vec2::ZERO, |acc, q| acc + q.to_vec2()) / pts.len() as f32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c.to_pos2(), color);
    for q in pts {
        mesh.colored_vertex(*q, color);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn rotate_points(pts: Vec<Pos2>, c: Pos2, deg: f32) -> Vec<Pos2> {
    if deg.abs() < 0.01 {
        return pts;
    }
    let (s, co) = deg.to_radians().sin_cos();
    pts.into_iter()
        .map(|q| {
            let d = q - c;
            c + vec2(d.x * co - d.y * s, d.x * s + d.y * co)
        })
        .collect()
}

fn rounded_rect_points(r: Rect, radius: f32) -> Vec<Pos2> {
    if radius <= 0.5 {
        return vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    }
    let mut pts = Vec::new();
    let corners = [
        (pos2(r.max.x - radius, r.min.y + radius), -90.0f32),
        (pos2(r.max.x - radius, r.max.y - radius), 0.0),
        (pos2(r.min.x + radius, r.max.y - radius), 90.0),
        (pos2(r.min.x + radius, r.min.y + radius), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=6 {
            let a = (start + i as f32 * 15.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * radius);
        }
    }
    pts
}

/// Outline points of a shape inside `r` (before rotation).
pub fn shape_points(shape: ShapeKind, sides: u8, r: Rect, corner: f32) -> Vec<Pos2> {
    let at = |x: f32, y: f32| pos2(r.min.x + x * r.width(), r.min.y + y * r.height());
    let ring = |n: usize, inner: Option<f32>| -> Vec<Pos2> {
        let n = n.max(3);
        let count = if inner.is_some() { n * 2 } else { n };
        (0..count)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / count as f32;
                let rad = if inner.is_some() && i % 2 == 1 { inner.unwrap_or(0.5) } else { 1.0 };
                pos2(r.center().x + a.cos() * r.width() * 0.5 * rad, r.center().y + a.sin() * r.height() * 0.5 * rad)
            })
            .collect()
    };
    match shape {
        ShapeKind::Rectangle => rounded_rect_points(r, 0.0),
        ShapeKind::RoundedRect => rounded_rect_points(r, corner.max(r.width().min(r.height()) * 0.12)),
        ShapeKind::Ellipse => ring(72, None),
        ShapeKind::Triangle => vec![at(0.5, 0.0), at(1.0, 1.0), at(0.0, 1.0)],
        ShapeKind::RightTriangle => vec![at(0.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)],
        ShapeKind::Rhombus => vec![at(0.5, 0.0), at(1.0, 0.5), at(0.5, 1.0), at(0.0, 0.5)],
        ShapeKind::Polygon => ring(sides.clamp(3, 12) as usize, None),
        ShapeKind::Star => ring(sides.clamp(3, 12) as usize, Some(0.45)),
        ShapeKind::Arrow => vec![
            at(0.0, 0.32),
            at(0.62, 0.32),
            at(0.62, 0.05),
            at(1.0, 0.5),
            at(0.62, 0.95),
            at(0.62, 0.68),
            at(0.0, 0.68),
        ],
        ShapeKind::DoubleArrow => vec![
            at(0.0, 0.5),
            at(0.28, 0.05),
            at(0.28, 0.32),
            at(0.72, 0.32),
            at(0.72, 0.05),
            at(1.0, 0.5),
            at(0.72, 0.95),
            at(0.72, 0.68),
            at(0.28, 0.68),
            at(0.28, 0.95),
        ],
    }
}

/// Draw one added element.
fn paint_element(p: &egui::Painter, r: Rect, el: &Element, alpha: f32, k: f32) {
    let st = &el.style;
    match &el.kind {
        ElementKind::Text => paint_box(p, r, st, alpha, k, &ShapeOutline::Rect),
        ElementKind::Shape { shape, sides } => {
            let pts = rotate_points(shape_points(*shape, *sides, r, st.box_corner * k), r.center(), st.rotation);
            paint_box(p, r, st, alpha, k, &ShapeOutline::Points(pts));
        }
        ElementKind::Media { source } => {
            paint_box(p, r, st, alpha, k, &ShapeOutline::Rect);
            match source {
                MediaSource::Image(path) => match image_texture(p.ctx(), path) {
                    Some(tex) => {
                        let pts = rotate_points(vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], r.center(), st.rotation);
                        let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
                        let mut mesh = egui::Mesh::with_texture(tex.id());
                        let tint = Color32::WHITE.gamma_multiply(alpha);
                        for (q, t) in pts.iter().zip(uv) {
                            mesh.vertices.push(egui::epaint::Vertex { pos: *q, uv: t, color: tint });
                        }
                        mesh.add_triangle(0, 1, 2);
                        mesh.add_triangle(0, 2, 3);
                        p.add(egui::Shape::mesh(mesh));
                    }
                    None => placeholder(p, r, "▣", "Loading image…", alpha, k),
                },
                MediaSource::Video(path) => match video_texture(p.ctx(), path) {
                    Ok(Some(tex)) => paint_texture_cover(&p.with_clip_rect(r.intersect(p.clip_rect())), r, &tex, alpha),
                    Ok(None) => placeholder(p, r, "▶", "Loading video…", alpha, k),
                    Err(e) => {
                        let name = std::path::Path::new(path).file_name().and_then(|f| f.to_str()).unwrap_or(path);
                        placeholder(p, r, "▶", &format!("{name}\n{e}"), alpha, k)
                    }
                },
                MediaSource::Background(bg) => paint_gradient_mesh(p, r, bg, alpha, 0.0),
            }
        }
        ElementKind::VideoInput { name } => placeholder(p, r, "◉", &format!("{name}\ncapture input not included yet"), alpha, k),
        ElementKind::Web { url } => placeholder(p, r, "🌐", &format!("{url}\nweb pages not included yet"), alpha, k),
    }
    // Text inside text boxes and shapes.
    if matches!(el.kind, ElementKind::Text | ElementKind::Shape { .. }) && !el.text.trim().is_empty() {
        let pad = r.height() * 0.0 + st.padding.max(0.0) * CANVAS_H * k;
        let inner = apply_margins(r.shrink(pad.min(r.width() * 0.45).min(r.height() * 0.45)), st, k);
        paint_fitted_text(p, inner, &transform_text(&el.text, st), st.size * k, st, alpha, k);
    }
}

fn placeholder(p: &egui::Painter, r: Rect, icon: &str, text: &str, alpha: f32, k: f32) {
    p.rect_filled(r, 2.0, Color32::from_rgb(30, 34, 44).gamma_multiply(alpha));
    p.rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_gray(90).gamma_multiply(alpha)), StrokeKind::Inside);
    let pc = p.with_clip_rect(r.intersect(p.clip_rect()));
    pc.text(r.center() - vec2(0.0, 26.0 * k), Align2::CENTER_CENTER, icon, FontId::proportional((60.0 * k).max(8.0)), Color32::from_gray(170).gamma_multiply(alpha));
    pc.text(r.center() + vec2(0.0, 30.0 * k), Align2::CENTER_CENTER, text, FontId::proportional((26.0 * k).max(6.0)), Color32::from_gray(190).gamma_multiply(alpha));
}

fn transform_text(text: &str, style: &TextStyle) -> String {
    if style.uppercase {
        return text.to_uppercase();
    }
    match style.transform {
        TextTransform::None | TextTransform::SmallCaps => text.to_owned(),
        TextTransform::Lower => text.to_lowercase(),
        TextTransform::Title => text
            .split_inclusive(char::is_whitespace)
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                    None => String::new(),
                }
            })
            .collect(),
    }
}

/// Build a layout job with the style's font, emphasis and spacing.
fn text_job(text: &str, size: f32, style: &TextStyle, wrap: f32, k: f32) -> egui::text::LayoutJob {
    let size = if style.baseline != 0 { size * 0.65 } else { size };
    let installed = crate::fonts::egui_family(&style.font_family, &style.font_style);
    let face_italic = installed.is_some()
        && crate::fonts::catalog().and_then(|c| c.face(&style.font_family, &style.font_style).map(|f| f.italic)).unwrap_or(false);
    let family = installed.unwrap_or_else(|| match style.font {
        FontFace::Regular => egui::FontFamily::Proportional,
        FontFace::Bold if BOLD_AVAILABLE.load(std::sync::atomic::Ordering::Relaxed) => egui::FontFamily::Name(BOLD_FAMILY.into()),
        FontFace::Bold => egui::FontFamily::Proportional,
        FontFace::Monospace => egui::FontFamily::Monospace,
    });
    let custom_lh = style.line_spacing != 1.0 || style.line_gap != 0.0;
    let line_h = (size * 1.2 * style.line_spacing.clamp(0.5, 3.0) + style.line_gap * k).max(1.0);
    let mut fmt = egui::TextFormat {
        font_id: FontId::new(size, family.clone()),
        color: Color32::PLACEHOLDER,
        // Draw slanted only when the chosen face is not already italic.
        italics: style.italic && !face_italic,
        extra_letter_spacing: style.letter_spacing * k,
        line_height: custom_lh.then_some(line_h),
        ..Default::default()
    };
    if style.underline {
        fmt.underline = Stroke::new((size * 0.06).max(1.0), Color32::PLACEHOLDER);
    }
    if style.strike {
        fmt.strikethrough = Stroke::new((size * 0.06).max(1.0), Color32::PLACEHOLDER);
    }
    let mut job = egui::text::LayoutJob::default();
    let small_caps = !style.uppercase && style.transform == TextTransform::SmallCaps;
    let mut small = fmt.clone();
    small.font_id = FontId::new(size * 0.78, family);
    small.line_height = Some(if custom_lh { line_h } else { size * 1.2 });
    let mut spacer = fmt.clone();
    spacer.line_height = Some((style.para_spacing * k).max(0.5));
    spacer.underline = Stroke::NONE;
    spacer.strikethrough = Stroke::NONE;
    let paragraphs: Vec<&str> = text.split('\n').collect();
    for (pi, para) in paragraphs.iter().enumerate() {
        if small_caps {
            // Runs of lowercase letters become smaller capitals.
            let mut run = String::new();
            let mut run_small = false;
            for c in para.chars() {
                let is_small = c.is_lowercase();
                if is_small != run_small && !run.is_empty() {
                    job.append(&run, 0.0, if run_small { small.clone() } else { fmt.clone() });
                    run.clear();
                }
                run_small = is_small;
                run.extend(c.to_uppercase());
            }
            if !run.is_empty() {
                job.append(&run, 0.0, if run_small { small.clone() } else { fmt.clone() });
            }
        } else {
            job.append(para, 0.0, fmt.clone());
        }
        if pi + 1 < paragraphs.len() {
            job.append("\n", 0.0, fmt.clone());
            if style.para_spacing > 0.0 {
                job.append("\n", 0.0, spacer.clone());
            }
        }
    }
    job.wrap.max_width = wrap;
    job.halign = match style.align {
        TextAlign::Left => egui::Align::LEFT,
        TextAlign::Center => egui::Align::Center,
        TextAlign::Right => egui::Align::RIGHT,
    };
    job
}

/// The text area after the style's margins (left, top, bottom, right).
fn apply_margins(area: Rect, style: &TextStyle, k: f32) -> Rect {
    let m = style.margins.map(|v| v.max(0.0) * k);
    let r = Rect::from_min_max(area.min + vec2(m[0], m[1]), area.max - vec2(m[3], m[2]));
    if r.width() < 4.0 || r.height() < 4.0 { area } else { r }
}

/// Name of the bold font family (registered at start-up when a bold system font exists).
pub const BOLD_FAMILY: &str = "bold";

static BOLD_AVAILABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called once fonts are set up; without a bold face, bold falls back to regular.
pub fn set_bold_available(ok: bool) {
    BOLD_AVAILABLE.store(ok, std::sync::atomic::Ordering::Relaxed);
}

/// Auto-fit: shrink the font until the wrapped text fits the box.
fn paint_fitted_text(p: &egui::Painter, area: Rect, text: &str, size: f32, style: &TextStyle, alpha: f32, k: f32) {
    if text.trim().is_empty() || area.width() < 4.0 {
        return;
    }
    let mut size = size.max(4.0);
    let mut galley = p.layout_job(text_job(text, size, style, area.width(), k));
    if style.autofit {
        for _ in 0..8 {
            if galley.size().y <= area.height() || size < 5.0 {
                break;
            }
            size *= (area.height() / galley.size().y).sqrt().clamp(0.6, 0.95);
            galley = p.layout_job(text_job(text, size, style, area.width(), k));
        }
    }
    let gs = galley.size();
    let y = match style.valign {
        VAlign::Top => area.min.y,
        VAlign::Center => area.center().y - gs.y * 0.5,
        VAlign::Bottom => area.max.y - gs.y,
    };
    let x = match style.align {
        TextAlign::Left => area.min.x,
        TextAlign::Center => area.center().x,
        TextAlign::Right => area.max.x,
    };
    let shift = match style.baseline {
        1 => -size * 0.35,
        -1 => size * 0.2,
        _ => 0.0,
    };
    let pos = pos2(x, y + shift);
    if style.shadow {
        let off = (size * 0.045).max(1.0);
        p.galley(pos + vec2(off, off), galley.clone(), Color32::from_black_alpha((170.0 * alpha) as u8));
    }
    if let Some((c, w)) = style.outline {
        let w = (w * k).max(0.5);
        let col = c.to_color().gamma_multiply(alpha);
        for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
            p.galley(pos + vec2(dx * w, dy * w), galley.clone(), col);
        }
    }
    p.galley(pos, galley, style.color.to_color().gamma_multiply(alpha));
}

/// A picture background: fills `rect` keeping its proportions (cropped, never
/// stretched), like a full-screen background. Dark until it has been decoded.
pub fn paint_image_cover(p: &egui::Painter, rect: Rect, path: &str, alpha: f32) {
    let Some(tex) = image_texture(p.ctx(), path) else {
        p.rect_filled(rect, 0.0, Color32::from_gray(24).gamma_multiply(alpha));
        return;
    };
    paint_texture_cover(p, rect, &tex, alpha);
}

/// Draws a texture filling `rect`, cropped to keep its aspect ratio.
fn paint_texture_cover(p: &egui::Painter, rect: Rect, tex: &egui::TextureHandle, alpha: f32) {
    let [w, h] = tex.size();
    let img_aspect = w as f32 / (h as f32).max(1.0);
    let rect_aspect = rect.width() / rect.height().max(1.0);
    let uv = if img_aspect > rect_aspect {
        let u = rect_aspect / img_aspect;
        Rect::from_min_max(pos2(0.5 - u * 0.5, 0.0), pos2(0.5 + u * 0.5, 1.0))
    } else {
        let v = img_aspect / rect_aspect;
        Rect::from_min_max(pos2(0.0, 0.5 - v * 0.5), pos2(1.0, 0.5 + v * 0.5))
    };
    p.image(tex.id(), rect, uv, Color32::WHITE.gamma_multiply(alpha));
}

/// The current frame of a playing video as a texture (None until the first frame
/// arrives); `Err` holds why the video cannot play.
pub fn video_texture(ctx: &egui::Context, path: &str) -> Result<Option<egui::TextureHandle>, String> {
    let id = egui::Id::new(("media_video", path));
    let mut tex = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id));
    let wake_ctx = ctx.clone();
    match crate::media::poll_video(path, move || wake_ctx.request_repaint()) {
        crate::media::VideoPoll::Failed(e) => return Err(e),
        crate::media::VideoPoll::Frame(f) => {
            let img = egui::ColorImage::from_rgba_unmultiplied([f.width as usize, f.height as usize], &f.rgba);
            match tex.as_mut() {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => {
                    let t = ctx.load_texture(format!("video:{path}"), img, egui::TextureOptions::LINEAR);
                    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
                    tex = Some(t);
                }
            }
        }
        crate::media::VideoPoll::Playing => {}
    }
    // Keep asking while it plays so the decoder knows it is still on screen.
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
    Ok(tex)
}

/// Image textures for media elements: decoded on a background thread, then
/// uploaded once and cached for the session.
fn image_texture(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    enum Img {
        Loading,
        Ready(egui::ColorImage),
        Failed,
    }
    static DECODED: OnceLock<Mutex<HashMap<String, Img>>> = OnceLock::new();
    let id = egui::Id::new(("media_image", path));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(tex);
    }
    let store = DECODED.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = store.lock().ok()?;
    match map.get(path) {
        None => {
            map.insert(path.to_owned(), Img::Loading);
            let (path2, ctx2) = (path.to_owned(), ctx.clone());
            std::thread::spawn(move || {
                let decoded = image::open(&path2).ok().map(|img| {
                    let img = img.thumbnail(3840, 2160).to_rgba8();
                    egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
                });
                if let Ok(mut m) = DECODED.get().expect("initialised").lock() {
                    m.insert(path2, decoded.map(Img::Ready).unwrap_or(Img::Failed));
                }
                ctx2.request_repaint();
            });
            None
        }
        Some(Img::Ready(_)) => {
            let Some(Img::Ready(img)) = map.remove(path) else { return None };
            let tex = ctx.load_texture(format!("media:{path}"), img, egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
            Some(tex)
        }
        Some(Img::Loading) | Some(Img::Failed) => None,
    }
}

// ---------------------------------------------------------------------------
// Layer 1 — props & messages
// ---------------------------------------------------------------------------

fn paint_prop(p: &egui::Painter, rect: Rect, prop: &Prop, alpha: f32) {
    let k = rect.height() / CANVAS_H;
    let color = prop.color.to_color();
    match &prop.kind {
        PropKind::Logo { text } => {
            let r = Rect::from_min_size(
                rect.right_top() + vec2(-300.0 * k, 40.0 * k),
                vec2(260.0 * k, 90.0 * k),
            );
            p.rect_filled(r, 14.0 * k, color.gamma_multiply(0.9 * alpha));
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(38.0 * k),
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
        PropKind::Watermark { text } => {
            p.text(
                rect.right_bottom() + vec2(-40.0 * k, -36.0 * k),
                Align2::RIGHT_BOTTOM,
                text,
                FontId::proportional(34.0 * k),
                Color32::from_white_alpha((150.0 * alpha) as u8),
            );
        }
        PropKind::LowerThird { title, subtitle } => {
            let bar = Rect::from_min_size(
                rect.left_bottom() + vec2(80.0 * k, -250.0 * k),
                vec2(900.0 * k, 150.0 * k),
            );
            p.rect_filled(
                bar,
                6.0 * k,
                Color32::from_black_alpha((190.0 * alpha) as u8),
            );
            let accent = Rect::from_min_size(bar.min, vec2(14.0 * k, bar.height()));
            p.rect_filled(accent, 0.0, color.gamma_multiply(alpha));
            p.text(
                bar.min + vec2(44.0 * k, 26.0 * k),
                Align2::LEFT_TOP,
                title,
                FontId::proportional(52.0 * k),
                Color32::WHITE.gamma_multiply(alpha),
            );
            p.text(
                bar.min + vec2(44.0 * k, 90.0 * k),
                Align2::LEFT_TOP,
                subtitle,
                FontId::proportional(34.0 * k),
                Color32::from_gray(210).gamma_multiply(alpha),
            );
        }
    }
}

fn paint_message(p: &egui::Painter, rect: Rect, text: &str, alpha: f32) {
    let k = rect.height() / CANVAS_H;
    let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 90.0 * k), rect.max);
    p.rect_filled(
        bar,
        0.0,
        Color32::from_rgba_unmultiplied(160, 20, 30, (230.0 * alpha) as u8),
    );
    p.text(
        bar.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(44.0 * k),
        Color32::WHITE.gamma_multiply(alpha),
    );
}

fn fade_in(since: Instant, now: Instant) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / 0.4).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Audience output
// ---------------------------------------------------------------------------

/// Full audience composition into `rect`.
/// `layers` comes from the live look for this screen; `base` is the screen colour.
pub fn paint_audience(
    p: &egui::Painter,
    rect: Rect,
    live: &Live,
    cx: PaintCtx,
    layers: &crate::model::LayerSet,
    base: Color32,
    over: Option<&OutputOverride>,
) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 0.0, base);

    if live.test_pattern {
        paint_test_pattern(&p, rect);
        return;
    }

    // Layer 0
    let t = live.background.progress(cx.now);
    let show_bg = |bg: &Background| match bg {
        Background::Capture { .. } => layers.video_input,
        _ => layers.media,
    };
    {
    paint_layer_transition(
        &p,
        rect,
        live.background.kind,
        t,
        &live.background.previous,
        &live.background.current,
        |pp, r, bg, a, _s, _o| {
            if show_bg(bg) {
                let r2 = Rect::from_center_size(r.center() + _o, r.size() * _s);
                paint_background(pp, r2, bg, a, cx, true)
            }
        },
    );
    }

    // Layer 1 (props)
    if layers.props_messages {
        for (prop, since) in &live.props {
            paint_prop(&p, rect, prop, fade_in(*since, cx.now));
        }
    }

    // Layer 2 (slide)
    let t = live.slide.progress(cx.now);
    if layers.slide {
    paint_layer_transition(
        &p,
        rect,
        live.slide.kind,
        t,
        &live.slide.previous,
        &live.slide.current,
        |pp, r, s, a, scale, off| {
            // The outgoing slide plays its elements' Build Out.
            let out = live.slide.previous.as_ref().is_some_and(|pv| std::ptr::eq(pv, s)).then_some(t);
            match over.and_then(|o| o.style.as_ref()) {
                Some(style) => {
                    let mut themed = s.clone();
                    themed.style = style.clone();
                    if let Some(o) = over {
                        crate::model::apply_extra_text_styles(&mut themed.elements, &o.extra);
                    }
                    paint_slide_anim(pp, r, &themed, a, scale, off, out)
                }
                None => paint_slide_anim(pp, r, s, a, scale, off, out),
            }
        },
    );
    }

    // Layer 1 (message banner sits above slide text for readability)
    if let (true, Some((msg, since))) = (layers.props_messages, &live.message) {
        paint_message(&p, rect, msg, fade_in(*since, cx.now));
    }

    // Mask: theme background everywhere except its text box.
    if let Some((style, bg)) = over.and_then(|o| o.mask.as_ref()) {
        let hole = text_box(rect, style);
        let parts = [
            Rect::from_min_max(rect.min, pos2(rect.max.x, hole.min.y)),
            Rect::from_min_max(pos2(rect.min.x, hole.max.y), rect.max),
            Rect::from_min_max(pos2(rect.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
            Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(rect.max.x, hole.max.y)),
        ];
        for part in parts {
            if part.width() > 0.5 && part.height() > 0.5 {
                paint_background(&p.with_clip_rect(part.intersect(p.clip_rect())), rect, bg, 1.0, cx, false);
            }
        }
    }

    // Layer 3 (audience timer mask)
    if let (true, Some(timer)) = (layers.announcements, &live.audience_timer) {
        let k = rect.height() / CANVAS_H;
        let r = Rect::from_min_size(
            rect.min + vec2(40.0 * k, 40.0 * k),
            vec2(280.0 * k, 100.0 * k),
        );
        p.rect_filled(r, 12.0 * k, Color32::from_black_alpha(170));
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            timer,
            FontId::monospace(56.0 * k),
            Color32::WHITE,
        );
    }
}

/// SMPTE-style colour bars with a grid and centre circle, for lining up projectors.
pub fn paint_test_pattern(p: &egui::Painter, rect: Rect) {
    let bars = [
        Color32::from_rgb(192, 192, 192),
        Color32::from_rgb(192, 192, 0),
        Color32::from_rgb(0, 192, 192),
        Color32::from_rgb(0, 192, 0),
        Color32::from_rgb(192, 0, 192),
        Color32::from_rgb(192, 0, 0),
        Color32::from_rgb(0, 0, 192),
    ];
    let w = rect.width() / bars.len() as f32;
    let top_h = rect.height() * 0.7;
    for (i, c) in bars.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.min.x + i as f32 * w, rect.min.y), vec2(w + 0.5, top_h));
        p.rect_filled(r, 0.0, *c);
    }
    let low = Rect::from_min_max(pos2(rect.min.x, rect.min.y + top_h), rect.max);
    let steps = 8;
    for i in 0..steps {
        let g = (i as f32 / (steps - 1) as f32 * 255.0) as u8;
        let r = Rect::from_min_size(
            pos2(low.min.x + i as f32 * low.width() / steps as f32, low.min.y),
            vec2(low.width() / steps as f32 + 0.5, low.height()),
        );
        p.rect_filled(r, 0.0, Color32::from_gray(g));
    }
    let grid = Stroke::new(1.0, Color32::from_white_alpha(140));
    for i in 1..16 {
        let x = rect.min.x + rect.width() * i as f32 / 16.0;
        p.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], grid);
    }
    for i in 1..9 {
        let y = rect.min.y + rect.height() * i as f32 / 9.0;
        p.line_segment([pos2(rect.min.x, y), pos2(rect.max.x, y)], grid);
    }
    p.circle_stroke(rect.center(), rect.height() * 0.42, Stroke::new(2.0, Color32::WHITE));
    p.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    let k = rect.height() / CANVAS_H;
    p.text(rect.center(), Align2::CENTER_CENTER, "TEST PATTERN", FontId::proportional(64.0 * k), Color32::BLACK);
}

/// Largest rect with the given aspect ratio that fits inside `avail`, centred.
pub fn fit_aspect(avail: Rect, aspect: f32) -> Rect {
    let aspect = aspect.max(0.1);
    let w = avail.width().min(avail.height() * aspect);
    Rect::from_center_size(avail.center(), vec2(w, w / aspect))
}

/// Paint `prev`→`cur` with the given transition. The callback receives
/// (painter, rect, item, alpha, scale, offset).
fn paint_layer_transition<T>(
    p: &egui::Painter,
    rect: Rect,
    kind: TransitionKind,
    t: f32,
    prev: &Option<T>,
    cur: &Option<T>,
    draw: impl Fn(&egui::Painter, Rect, &T, f32, f32, Vec2),
) {
    if t >= 1.0 {
        if let Some(c) = cur {
            draw(p, rect, c, 1.0, 1.0, Vec2::ZERO);
        }
        return;
    }
    let w = rect.width();
    let h = rect.height();
    match kind {
        TransitionKind::Cut | TransitionKind::Dissolve => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0 - t, 1.0, Vec2::ZERO);
            }
            if let Some(c) = cur {
                draw(p, rect, c, t, 1.0, Vec2::ZERO);
            }
        }
        TransitionKind::Wipe => {
            let split = rect.min.x + w * t;
            if let Some(pv) = prev {
                let r = Rect::from_min_max(pos2(split, rect.min.y), rect.max);
                draw(
                    &p.with_clip_rect(r.intersect(p.clip_rect())),
                    rect,
                    pv,
                    1.0,
                    1.0,
                    Vec2::ZERO,
                );
            }
            if let Some(c) = cur {
                let r = Rect::from_min_max(rect.min, pos2(split, rect.max.y));
                draw(
                    &p.with_clip_rect(r.intersect(p.clip_rect())),
                    rect,
                    c,
                    1.0,
                    1.0,
                    Vec2::ZERO,
                );
            }
            p.line_segment(
                [pos2(split, rect.min.y), pos2(split, rect.max.y)],
                Stroke::new(2.0, Color32::from_white_alpha(60)),
            );
        }
        TransitionKind::Zoom => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0 - t, 1.0 + 0.12 * t, Vec2::ZERO);
            }
            if let Some(c) = cur {
                draw(p, rect, c, t, 0.8 + 0.2 * t, Vec2::ZERO);
            }
        }
        TransitionKind::Push => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0, 1.0, vec2(-w * t, 0.0));
            }
            if let Some(c) = cur {
                draw(p, rect, c, 1.0, 1.0, vec2(w * (1.0 - t), 0.0));
            }
        }
        TransitionKind::DipToBlack => {
            if t < 0.5 {
                if let Some(pv) = prev {
                    draw(p, rect, pv, 1.0 - t * 2.0, 1.0, Vec2::ZERO);
                }
            } else if let Some(c) = cur {
                draw(p, rect, c, t * 2.0 - 1.0, 1.0, Vec2::ZERO);
            }
        }
        TransitionKind::WipeUp => {
            let split = rect.max.y - h * t;
            if let Some(pv) = prev {
                let r = Rect::from_min_max(rect.min, pos2(rect.max.x, split));
                draw(&p.with_clip_rect(r.intersect(p.clip_rect())), rect, pv, 1.0, 1.0, Vec2::ZERO);
            }
            if let Some(c) = cur {
                let r = Rect::from_min_max(pos2(rect.min.x, split), rect.max);
                draw(&p.with_clip_rect(r.intersect(p.clip_rect())), rect, c, 1.0, 1.0, Vec2::ZERO);
            }
        }
        TransitionKind::BoxIn => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0, 1.0, Vec2::ZERO);
            }
            if let Some(c) = cur {
                let r = Rect::from_center_size(rect.center(), rect.size() * t);
                draw(&p.with_clip_rect(r.intersect(p.clip_rect())), rect, c, 1.0, 1.0, Vec2::ZERO);
            }
        }
        TransitionKind::ZoomOut => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0 - t, 1.0 - 0.25 * t, Vec2::ZERO);
            }
            if let Some(c) = cur {
                draw(p, rect, c, t, 1.25 - 0.25 * t, Vec2::ZERO);
            }
        }
        TransitionKind::PushUp => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0, 1.0, vec2(0.0, -h * t));
            }
            if let Some(c) = cur {
                draw(p, rect, c, 1.0, 1.0, vec2(0.0, h * (1.0 - t)));
            }
        }
        TransitionKind::Cover => {
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0, 1.0, Vec2::ZERO);
            }
            if let Some(c) = cur {
                draw(p, rect, c, 1.0, 1.0, vec2(w * (1.0 - t), 0.0));
            }
        }
        TransitionKind::Reveal => {
            if let Some(c) = cur {
                draw(p, rect, c, 1.0, 1.0, Vec2::ZERO);
            }
            if let Some(pv) = prev {
                draw(p, rect, pv, 1.0, 1.0, vec2(-w * t, 0.0));
            }
        }
    }
}

/// Looping A→B demonstration of a transition (used by the transition picker).
/// `phase` runs 0..1; the first and last fifth hold still.
pub fn paint_transition_demo(p: &egui::Painter, rect: Rect, kind: TransitionKind, phase: f32) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 0.0, Color32::BLACK);
    let a = Background::Linear { a: Rgba::rgb(40, 90, 150), b: Rgba::rgb(60, 140, 90), angle_deg: 90.0 };
    let b = Background::Linear { a: Rgba::rgb(220, 120, 50), b: Rgba::rgb(120, 40, 110), angle_deg: 30.0 };
    let raw = ((phase - 0.2) / 0.6).clamp(0.0, 1.0);
    let t = if kind == TransitionKind::Cut { if raw > 0.5 { 1.0 } else { 0.0 } } else { raw * raw * (3.0 - 2.0 * raw) };
    let draw = |pp: &egui::Painter, r: Rect, bg: &Background, alpha: f32, scale: f32, off: Vec2| {
        let r2 = Rect::from_center_size(r.center() + off, r.size() * scale);
        paint_gradient_mesh(pp, r2, bg, alpha, 0.0);
        let label = if matches!(bg, Background::Linear { angle_deg, .. } if *angle_deg > 45.0) { "A" } else { "B" };
        pp.text(r2.center(), Align2::CENTER_CENTER, label, FontId::proportional(r.height() * 0.35), Color32::WHITE.gamma_multiply(alpha));
    };
    if t <= 0.0 {
        draw(&p, rect, &a, 1.0, 1.0, Vec2::ZERO);
    } else {
        paint_layer_transition(&p, rect, kind, t, &Some(a), &Some(b), draw);
    }
}

// ---------------------------------------------------------------------------
// Stage display (confidence monitor)
// ---------------------------------------------------------------------------

pub fn paint_stage(p: &egui::Painter, rect: Rect, live: &Live, clock: &str) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 0.0, Color32::from_rgb(8, 8, 10));
    let k = rect.height() / CANVAS_H;
    let pad = 30.0 * k;
    let top_h = 120.0 * k;

    // Header: clock + timer
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), top_h));
    p.rect_filled(header, 0.0, Color32::from_rgb(22, 22, 26));
    p.text(
        header.left_center() + vec2(pad, 0.0),
        Align2::LEFT_CENTER,
        clock,
        FontId::monospace(70.0 * k),
        Color32::WHITE,
    );
    if let Some((name, value, over)) = &live.stage_timer {
        let col = if *over {
            Color32::from_rgb(255, 80, 80)
        } else {
            Color32::from_rgb(120, 220, 140)
        };
        p.text(
            header.right_center() - vec2(pad, 0.0),
            Align2::RIGHT_CENTER,
            value,
            FontId::monospace(70.0 * k),
            col,
        );
        p.text(
            header.center(),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(36.0 * k),
            Color32::from_gray(150),
        );
    }

    let msg_h = if live.stage_message.is_empty() {
        0.0
    } else {
        110.0 * k
    };
    let body = Rect::from_min_max(
        rect.min + vec2(pad, top_h + pad),
        rect.max - vec2(pad, pad + msg_h),
    );
    let cur_h = body.height() * 0.62;
    let cur = Rect::from_min_size(body.min, vec2(body.width(), cur_h));
    let next = Rect::from_min_max(pos2(body.min.x, cur.max.y + pad), body.max);

    label(&p, cur.min, "CURRENT", k);
    if let Some(s) = live.stage_only.as_ref().or(live.slide.current.as_ref()) {
        let area = cur.shrink2(vec2(0.0, 30.0 * k));
        let style = TextStyle {
            size: 90.0,
            color: Rgba::rgb(255, 255, 255),
            shadow: false,
            uppercase: false,
            align: TextAlign::Left, ..TextStyle::default() };
        paint_fitted_text(
            &p,
            area.translate(vec2(0.0, 20.0 * k)),
            &s.text,
            90.0 * k,
            &style,
            1.0,
            k,
        );
        if !s.notes.is_empty() {
            p.text(
                cur.right_top(),
                Align2::RIGHT_TOP,
                &s.notes,
                FontId::proportional(30.0 * k),
                Color32::from_rgb(255, 200, 80),
            );
        }
    }
    p.line_segment(
        [
            pos2(body.min.x, cur.max.y + pad * 0.5),
            pos2(body.max.x, cur.max.y + pad * 0.5),
        ],
        Stroke::new(2.0 * k.max(0.5), Color32::from_gray(50)),
    );
    label(&p, next.min, "NEXT", k);
    if let Some(s) = &live.next_slide {
        let style = TextStyle {
            size: 60.0,
            color: Rgba::rgb(170, 170, 180),
            shadow: false,
            uppercase: false,
            align: TextAlign::Left, ..TextStyle::default() };
        paint_fitted_text(
            &p,
            next.shrink2(vec2(0.0, 24.0 * k))
                .translate(vec2(0.0, 16.0 * k)),
            &s.text,
            60.0 * k,
            &style,
            1.0,
            k,
        );
    }
    if !live.stage_message.is_empty() {
        let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - msg_h), rect.max);
        p.rect_filled(bar, 0.0, Color32::from_rgb(170, 25, 35));
        p.text(
            bar.center(),
            Align2::CENTER_CENTER,
            &live.stage_message,
            FontId::proportional(54.0 * k),
            Color32::WHITE,
        );
    }
}

fn label(p: &egui::Painter, at: Pos2, text: &str, k: f32) {
    p.text(
        at,
        Align2::LEFT_TOP,
        text,
        FontId::proportional(24.0 * k),
        Color32::from_rgb(230, 140, 40),
    );
}

/// Draw a 16:9 frame with a thin border (for previews).
/// Largest 16:9 rect that fits inside `avail`, centred.
pub fn fit_16_9(avail: Rect) -> Rect {
    let w = avail.width().min(avail.height() * 16.0 / 9.0);
    Rect::from_center_size(avail.center(), vec2(w, w * 9.0 / 16.0))
}
