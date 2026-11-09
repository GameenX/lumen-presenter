//! The interface's one icon family: 24x24 stroke icons (width 1.8, round caps
//! and joins) painted with egui's `Painter`.
//!
//! The paths are the design system's `Icon` component (`components/bundle.js`)
//! verbatim. Icons the app needs that the system does not define are drawn in
//! the same grid and stroke and listed under "extensions" below. No other icon
//! family (emoji, symbol fonts) should be used for interface icons.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, pos2, vec2};
use std::sync::OnceLock;

macro_rules! icons {
    ($($name:ident => $path:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name,)* }
        const PATHS: &[&str] = &[$($path,)*];
        #[cfg(test)]
        const ALL: &[Icon] = &[$(Icon::$name,)*];
    };
}

icons! {
    // --- design system set ---
    Search => "M21 21l-4.3-4.3M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14z",
    Text => "M4 7V5h16v2M9 19h6M12 5v14",
    Theme => "M3 3h7v9H3zM14 3h7v5h-7zM14 12h7v9h-7zM3 16h7v5H3z",
    Play => "M7 4l13 8-13 8z",
    Pause => "M7 4h3v16H7zM14 4h3v16h-3z",
    Edit => "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z",
    Reflow => "M3 6h18M3 12h12M3 18h18",
    Bible => "M7 3h11a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM5 18a2 2 0 0 1 2-2h12M12 6.5v5M9.5 9h5",
    More => "M5 12m-1.4 0a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M12 12m-1.4 0a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M19 12m-1.4 0a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0",
    Media => "M3 5h18v14H3zM3 16l5-5 4 4 3-3 6 6M9 9h.01",
    Users => "M17 21v-2a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v2M10 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM21 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8",
    Live => "M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM16.2 7.8a6 6 0 0 1 0 8.4M7.8 16.2a6 6 0 0 1 0-8.4M19 5a10 10 0 0 1 0 14M5 19a10 10 0 0 1 0-14",
    Bell => "M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M13.7 21a2 2 0 0 1-3.4 0",
    Music => "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
    Send => "M3 11l19-9-9 19-2-8z",
    Layers => "M12 2l10 5-10 5L2 7zM2 17l10 5 10-5M2 12l10 5 10-5",
    Mega => "M3 11v2a1 1 0 0 0 1 1h2l5 4V6L6 10H4a1 1 0 0 0-1 1zM15 9a4 4 0 0 1 0 6M18 6a8 8 0 0 1 0 12",
    Msg => "M3 5h18v12H8l-5 4z",
    Video => "M23 7l-7 5 7 5zM1 5h15v14H1z",
    Plus => "M12 5v14M5 12h14",
    ChevD => "M6 9l6 6 6-6",
    ChevU => "M6 15l6-6 6 6",
    Filter => "M3 5h18l-7 8v6l-4 2v-8z",
    Shuffle => "M16 3h5v5M4 20L21 3M21 16v5h-5M15 15l6 6M4 4l5 5",
    Grid => "M3 3h7v7H3zM14 3h7v7h-7zM14 14h7v7h-7zM3 14h7v7H3z",
    Cols => "M3 4h8v16H3zM13 4h8v16h-8z",
    List => "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
    Clock => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2",
    Timeline => "M12 3v18M8 7l4-4 4 4M8 17l4 4 4-4",
    Replay => "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5",
    Fwd => "M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5",
    Download => "M12 4v11M7 11l5 5 5-5M5 20h14",
    X => "M6 6l12 12M18 6L6 18",
    Slides => "M3 4h18v12H3zM8 20h8M12 16v4",
    Tag => "M20.6 13.4l-7.2 7.2a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8zM7.5 7.5h.01",
    Stack => "M4 5h16M4 10h16M4 15h10M4 20h6",
    Cast => "M2 8V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-6M2 12a9 9 0 0 1 8 8M2 16a5 5 0 0 1 4 4M2 20h.01",
    Target => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
    Clip => "M9 3h6l1 2h3v16H5V5h3zM9 12h6M9 16h6",
    Cube => "M12 2l9 5v10l-9 5-9-5V7zM12 12l9-5M12 12v10M12 12L3 7",
    Store => "M6 2l-3 4v14h18V6l-3-4zM3 6h18M16 10a4 4 0 0 1-8 0",
    Monitor => "M3 4h18v12H3zM8 20h8M12 16v4",
    Minus => "M5 12h14",
    Square => "M6 6h12v12H6z",
    // --- extensions (same grid and stroke) ---
    SkipBack => "M19 19L9 12l10-7zM5 5v14",
    Volume => "M11 5L6 9H3v6h3l5 4zM15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13",
    Trash => "M3 6h18M8 6V3h8v3M6 6l1 15h10l1-15M10 11v6M14 11v6",
    Check => "M5 12.5l4.5 4.5L19 7",
    Warn => "M12 3l10 18H2zM12 10v5M12 18h.01",
    ChevL => "M15 6l-6 6 6 6",
    ChevR => "M9 6l6 6-6 6",
    Star => "M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.6l6.2-.9z",
    Sliders => "M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4",
    Note => "M5 4h14v16H5zM9 9h6M9 13h6",
    Globe => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18",
    Camera => "M3 7h4l2-3h6l2 3h4v13H3zM12 17a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
    Folder => "M3 6h7l2 3h9v10H3z",
    Sun => "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
    Moon => "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z",
}

/// One stroke of an icon, flattened to points in the 24-unit grid.
struct Sub {
    pts: Vec<Pos2>,
    closed: bool,
}

fn table() -> &'static Vec<Vec<Sub>> {
    static T: OnceLock<Vec<Vec<Sub>>> = OnceLock::new();
    T.get_or_init(|| PATHS.iter().map(|d| parse(d)).collect())
}

/// Paint `icon` centred in `rect` at `size` px, in the system's 1.8 stroke.
pub fn paint(p: &egui::Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    paint_weight(p, rect, icon, size, 1.8, color);
}

/// Like [`paint`] with another stroke weight (in 24-grid units; tiles use 2.4).
pub fn paint_weight(p: &egui::Painter, rect: Rect, icon: Icon, size: f32, weight: f32, color: Color32) {
    let scale = size / 24.0;
    let origin = rect.center() - vec2(size, size) * 0.5;
    let width = (weight * scale).max(1.0);
    let stroke = Stroke::new(width, color);
    let map = |q: &Pos2| pos2(origin.x + q.x * scale, origin.y + q.y * scale);
    for sub in &table()[icon as usize] {
        let pts: Vec<Pos2> = sub.pts.iter().map(map).collect();
        let Some(first) = pts.first().copied() else { continue };
        let last = *pts.last().unwrap_or(&first);
        let span = pts.iter().fold(0.0f32, |m, q| m.max((*q - first).length()));
        if span < 0.05 * scale.max(1.0) {
            // A zero-length round-capped stroke is a dot.
            p.circle_filled(first, width * 0.6, color);
        } else if sub.closed {
            p.add(egui::epaint::PathShape::closed_line(pts, stroke));
        } else {
            p.add(egui::epaint::PathShape::line(pts, stroke));
            // Round caps.
            p.circle_filled(first, width * 0.5, color);
            p.circle_filled(last, width * 0.5, color);
        }
    }
}

/// Solid version, for the transport's play / pause glyphs. Only meaningful for
/// icons made of convex closed shapes.
pub fn paint_filled(p: &egui::Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    let scale = size / 24.0;
    let origin = rect.center() - vec2(size, size) * 0.5;
    for sub in &table()[icon as usize] {
        let pts: Vec<Pos2> = sub.pts.iter().map(|q| pos2(origin.x + q.x * scale, origin.y + q.y * scale)).collect();
        if sub.closed && pts.len() >= 3 {
            p.add(egui::epaint::PathShape::convex_polygon(pts, color, Stroke::new(1.5 * scale, color)));
        }
    }
}

// ---------------------------------------------------------------------------
// SVG path data → polylines
// ---------------------------------------------------------------------------

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b',' | b'\n' | b'\t') {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    fn has_number(&mut self) -> bool {
        self.skip();
        self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }
    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }
    /// Arc flags are single digits and may be written without separators.
    fn flag(&mut self) -> bool {
        self.skip();
        let c = self.s.get(self.i).copied().unwrap_or(b'0');
        self.i += 1;
        c == b'1'
    }
}

fn parse(d: &str) -> Vec<Sub> {
    let mut lx = Lexer { s: d.as_bytes(), i: 0 };
    let mut subs: Vec<Sub> = Vec::new();
    let mut cur = pos2(0.0, 0.0);
    let mut start = cur;
    // Last control point, for smooth curves.
    let mut ctrl: Option<Pos2> = None;
    let mut cmd = b'M';
    loop {
        if let Some(c) = lx.command() {
            cmd = c;
        } else if !lx.has_number() {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur.to_vec2() } else { vec2(0.0, 0.0) };
        let pt = |lx: &mut Lexer<'_>| {
            let x = lx.number();
            let y = lx.number();
            pos2(x, y) + base
        };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                cur = pt(&mut lx);
                start = cur;
                subs.push(Sub { pts: vec![cur], closed: false });
                // Further pairs are implicit line-tos.
                cmd = if rel { b'l' } else { b'L' };
                ctrl = None;
            }
            b'L' => {
                cur = pt(&mut lx);
                push(&mut subs, cur);
                ctrl = None;
            }
            b'H' => {
                let x = lx.number();
                cur.x = if rel { cur.x + x } else { x };
                push(&mut subs, cur);
                ctrl = None;
            }
            b'V' => {
                let y = lx.number();
                cur.y = if rel { cur.y + y } else { y };
                push(&mut subs, cur);
                ctrl = None;
            }
            b'C' | b'S' => {
                let c1 = if cmd.to_ascii_uppercase() == b'C' {
                    pt(&mut lx)
                } else {
                    ctrl.map_or(cur, |c| cur + (cur - c))
                };
                let c2 = pt(&mut lx);
                let end = pt(&mut lx);
                for k in 1..=12 {
                    let t = k as f32 / 12.0;
                    let u = 1.0 - t;
                    let q = cur.to_vec2() * (u * u * u)
                        + c1.to_vec2() * (3.0 * u * u * t)
                        + c2.to_vec2() * (3.0 * u * t * t)
                        + end.to_vec2() * (t * t * t);
                    push(&mut subs, q.to_pos2());
                }
                ctrl = Some(c2);
                cur = end;
            }
            b'A' => {
                let rx = lx.number();
                let ry = lx.number();
                let rot = lx.number().to_radians();
                let large = lx.flag();
                let sweep = lx.flag();
                let end = pt(&mut lx);
                for q in arc(cur, end, rx, ry, rot, large, sweep) {
                    push(&mut subs, q);
                }
                cur = end;
                ctrl = None;
            }
            b'Z' => {
                if let Some(s) = subs.last_mut() {
                    s.closed = true;
                }
                cur = start;
                ctrl = None;
                // A path may continue after `z` without a new `M`.
                if lx.has_number() {
                    subs.push(Sub { pts: vec![cur], closed: false });
                }
            }
            _ => break,
        }
    }
    // A lone move-to draws nothing.
    subs.retain(|s| s.pts.len() >= 2);
    // A sub-path that returns to its start is closed (keeps joins round).
    for s in &mut subs {
        if !s.closed && s.pts.len() > 3 && (s.pts[0] - *s.pts.last().unwrap()).length() < 0.02 {
            s.pts.pop();
            s.closed = true;
        }
    }
    subs
}

fn push(subs: &mut Vec<Sub>, p: Pos2) {
    match subs.last_mut() {
        // After `z` the next segment starts a new sub-path at the start point.
        Some(s) if !s.closed => s.pts.push(p),
        Some(s) => {
            let start = s.pts[0];
            subs.push(Sub { pts: vec![start, p], closed: false });
        }
        None => subs.push(Sub { pts: vec![p], closed: false }),
    }
}

/// SVG endpoint arc → points (excluding the start, including the end).
fn arc(p0: Pos2, p1: Pos2, rx: f32, ry: f32, phi: f32, large: bool, sweep: bool) -> Vec<Pos2> {
    if rx.abs() < 1e-4 || ry.abs() < 1e-4 || (p0 - p1).length() < 1e-5 {
        return vec![p1];
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    let (sin, cos) = phi.sin_cos();
    let dx = (p0.x - p1.x) * 0.5;
    let dy = (p0.y - p1.y) * 0.5;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = (num.max(0.0) / den.max(1e-9)).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1 / ry;
    let cyp = -coef * ry * x1 / rx;
    let cx = cos * cxp - sin * cyp + (p0.x + p1.x) * 0.5;
    let cy = sin * cxp + cos * cyp + (p0.y + p1.y) * 0.5;
    let angle = |ux: f32, uy: f32| uy.atan2(ux);
    let a0 = angle((x1 - cxp) / rx, (y1 - cyp) / ry);
    let a1 = angle((-x1 - cxp) / rx, (-y1 - cyp) / ry);
    let mut da = a1 - a0;
    let tau = std::f32::consts::TAU;
    if sweep && da < 0.0 {
        da += tau;
    } else if !sweep && da > 0.0 {
        da -= tau;
    }
    let steps = ((da.abs() / tau) * 40.0).ceil().max(3.0) as usize;
    (1..=steps)
        .map(|k| {
            let a = a0 + da * k as f32 / steps as f32;
            let (s, c) = a.sin_cos();
            pos2(cx + cos * rx * c - sin * ry * s, cy + sin * rx * c + cos * ry * s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_inside_the_grid() {
        for (icon, subs) in ALL.iter().zip(table()) {
            assert!(!subs.is_empty(), "{icon:?} has no strokes");
            for s in subs {
                for q in &s.pts {
                    assert!(q.x.is_finite() && q.y.is_finite(), "{icon:?}");
                    assert!((-0.5..=24.5).contains(&q.x) && (-0.5..=24.5).contains(&q.y), "{icon:?} leaves the 24x24 grid: {q:?}");
                }
            }
        }
    }

    #[test]
    fn circle_arcs_close_on_themselves() {
        // "Clock": first sub-path is a full circle of radius 9 around (12,12).
        let subs = &table()[Icon::Clock as usize];
        for q in &subs[0].pts {
            let r = (*q - pos2(12.0, 12.0)).length();
            assert!((r - 9.0).abs() < 0.05, "radius {r}");
        }
        assert!(subs[0].closed);
    }
}
