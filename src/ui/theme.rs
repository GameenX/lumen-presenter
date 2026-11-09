//! `UiTheme`: the operator interface's colours and shadows.
//!
//! Source of truth is the design system's `tokens.json`. The two themes live in
//! `app/themes/dark.json` and `app/themes/light.json` with the token names kept
//! verbatim (`surface-chrome`, `accent-tint`…); the fields here are the same
//! names in snake_case. Spacing, radii and layout sizes do not change between
//! themes, so they are constants below (`SPACE_4` = `space-4`, `RADIUS_LG` =
//! `radius-lg`…).
//!
//! Not themed on purpose: slide thumbnails, the output preview and anything
//! else that shows the projected picture, and colours the user picked for
//! their own content.

use eframe::egui::{self, Color32, CornerRadius, Rect, Stroke, StrokeKind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

// --- spacing (space-*) ------------------------------------------------------
pub const SPACE_0_5: f32 = 2.0;
pub const SPACE_1: f32 = 4.0;
pub const SPACE_1_5: f32 = 6.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_2_5: f32 = 10.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_3_5: f32 = 14.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 20.0;
pub const SPACE_6: f32 = 24.0;

// --- radii (radius-*) -------------------------------------------------------
pub const RADIUS_XS: f32 = 6.0;
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 9.0;
pub const RADIUS_LG: f32 = 11.0;
pub const RADIUS_XL: f32 = 12.0;
pub const RADIUS_2XL: f32 = 13.0;
pub const RADIUS_3XL: f32 = 14.0;

// --- layout (h-*, w-*) ------------------------------------------------------
pub const H_TITLEBAR: f32 = 40.0;
pub const H_TOOLBAR: f32 = 76.0;
pub const H_HEADER: f32 = 56.0;
pub const H_BOTTOMBAR: f32 = 56.0;
pub const W_SIDEBAR: f32 = 260.0;
pub const W_PANEL: f32 = 400.0;
pub const W_STRIP: f32 = 58.0;

/// A design-system shadow: a thin ring plus an optional soft drop shadow.
#[derive(Clone, Copy, Debug)]
pub struct RingShadow {
    pub ring_width: f32,
    pub ring: Color32,
    /// (offset y, blur, spread, colour)
    pub drop: Option<(f32, f32, f32, Color32)>,
}

impl RingShadow {
    /// Paint behind/around `rect`. Call before the content is painted so the
    /// drop shadow stays underneath; the ring is drawn outside the rect.
    pub fn paint(&self, p: &egui::Painter, rect: Rect, radius: f32) {
        self.paint_drop(p, rect, radius);
        self.paint_ring(p, rect, radius);
    }

    pub fn paint_drop(&self, p: &egui::Painter, rect: Rect, radius: f32) {
        if let Some((y, blur, spread, color)) = self.drop {
            // CSS negative spread shrinks the shadow box; epaint's spread is
            // unsigned, so shrink the rect by hand.
            let r = rect.expand(spread.min(0.0));
            let shadow = egui::epaint::Shadow {
                offset: [0, y.round() as i8],
                blur: blur.round().clamp(0.0, 255.0) as u8,
                spread: spread.max(0.0).round() as u8,
                color,
            };
            p.add(shadow.as_shape(r, CornerRadius::same(radius as u8)));
        }
    }

    pub fn paint_ring(&self, p: &egui::Painter, rect: Rect, radius: f32) {
        if self.ring_width > 0.0 {
            p.rect_stroke(
                rect,
                CornerRadius::same(radius as u8),
                Stroke::new(self.ring_width, self.ring),
                StrokeKind::Outside,
            );
        }
    }
}

macro_rules! ui_theme {
    ($($field:ident),* $(,)?) => {
        /// One theme. Field names are the design tokens in snake_case.
        #[derive(Clone, Debug)]
        pub struct UiTheme {
            pub id: &'static str,
            pub dark: bool,
            $(pub $field: Color32,)*
            pub shadow_card: RingShadow,
            pub shadow_card_selected: RingShadow,
            pub shadow_preview: RingShadow,
            pub shadow_play: RingShadow,
        }

        impl UiTheme {
            fn parse(id: &'static str, json: &str) -> Self {
                let v: serde_json::Value = serde_json::from_str(json)
                    .unwrap_or_else(|e| panic!("themes/{id}.json is not valid JSON: {e}"));
                let color = |name: &str| -> Color32 {
                    let token = name.replace('_', "-");
                    let s = v["color"][&token]
                        .as_str()
                        .unwrap_or_else(|| panic!("themes/{id}.json: missing colour token {token}"));
                    parse_color(s).unwrap_or_else(|| panic!("themes/{id}.json: bad colour for {token}: {s}"))
                };
                let shadow = |token: &str| -> RingShadow {
                    let s = &v["shadow"][token];
                    let col = |c: &serde_json::Value| {
                        c.as_str().and_then(parse_color).unwrap_or_else(|| panic!("themes/{id}.json: bad shadow {token}"))
                    };
                    let d = &s["drop"];
                    RingShadow {
                        ring_width: s["ring_width"].as_f64().unwrap_or(0.0) as f32,
                        ring: col(&s["ring"]),
                        drop: (!d.is_null()).then(|| (
                            d["y"].as_f64().unwrap_or(0.0) as f32,
                            d["blur"].as_f64().unwrap_or(0.0) as f32,
                            d["spread"].as_f64().unwrap_or(0.0) as f32,
                            col(&d["color"]),
                        )),
                    }
                };
                Self {
                    id,
                    dark: id == "dark",
                    $($field: color(stringify!($field)),)*
                    shadow_card: shadow("shadow-card"),
                    shadow_card_selected: shadow("shadow-card-selected"),
                    shadow_preview: shadow("shadow-preview"),
                    shadow_play: shadow("shadow-play"),
                }
            }
        }
    };
}

// The `thumb-*` tokens are in the theme files for completeness but have no
// field: real thumbnails are painted by the compositor from the slide itself.
ui_theme!(
    surface_app, surface_titlebar, surface_chrome, surface_card, surface_raised, surface_inset,
    surface_strip, surface_hover, surface_tabs, border_subtle, border_strong,
    text_primary, text_secondary, text_muted, text_disabled,
    accent, accent_text, accent_tint, on_accent,
    group_verse, group_verse_bar, group_verse_text,
    group_chorus, group_chorus_bar, group_chorus_text,
    group_tag, group_tag_bar, group_tag_text,
    group_bridge, group_bridge_bar, group_bridge_text,
    group_blank, group_blank_bar, group_blank_text,
    status_live, status_ok, status_info,
    section_preshow, section_music, section_presentation,
    on_projection, scrim, brand_start, brand_end, blue_start, blue_end, on_blue,
);

/// `#rrggbb`, `#rrggbbaa` or `rgba(r,g,b,a)` → premultiplied `Color32`.
fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            6 => Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)),
            8 => Some(Color32::from_rgba_unmultiplied((n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8)),
            _ => None,
        };
    }
    let body = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<f32> = body.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts.as_slice() {
        [r, g, b] => Some(Color32::from_rgb(*r as u8, *g as u8, *b as u8)),
        [r, g, b, a] => Some(Color32::from_rgba_unmultiplied(*r as u8, *g as u8, *b as u8, (a * 255.0).round() as u8)),
        _ => None,
    }
}

static DARK: OnceLock<UiTheme> = OnceLock::new();
static LIGHT: OnceLock<UiTheme> = OnceLock::new();
static USE_LIGHT: AtomicBool = AtomicBool::new(false);

pub fn dark() -> &'static UiTheme {
    DARK.get_or_init(|| UiTheme::parse("dark", include_str!("../../themes/dark.json")))
}

pub fn light() -> &'static UiTheme {
    LIGHT.get_or_init(|| UiTheme::parse("light", include_str!("../../themes/light.json")))
}

/// The theme in use.
pub fn theme() -> &'static UiTheme {
    if USE_LIGHT.load(Ordering::Relaxed) { light() } else { dark() }
}

pub fn is_light() -> bool {
    USE_LIGHT.load(Ordering::Relaxed)
}

/// Switch theme and restyle every egui widget to match.
pub fn set_light(ctx: &egui::Context, on: bool) {
    USE_LIGHT.store(on, Ordering::Relaxed);
    apply(ctx);
}

/// Opaque result of painting translucent `top` over opaque `base`.
pub fn over(base: Color32, top: Color32) -> Color32 {
    let a = top.a() as f32 / 255.0;
    // `top` is premultiplied already.
    let ch = |b: u8, t: u8| (b as f32 * (1.0 - a) + t as f32).round().min(255.0) as u8;
    Color32::from_rgb(ch(base.r(), top.r()), ch(base.g(), top.g()), ch(base.b(), top.b()))
}

/// Straight mix of two opaque colours (`t` = share of `b`).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// `c` at the given opacity (premultiplied correctly).
pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0).round() as u8)
}

/// Bar fill + label ink for a slide group whose colour the user chose.
///
/// The system's group bars are a translucent wash of the group colour with a
/// readable tint of it as text. The user's colour is kept; only the wash
/// (18% dark / 14% light, like `group-*-bar`) and the ink are derived.
pub fn group_bar(color: Color32) -> (Color32, Color32) {
    let t = theme();
    let solid = Color32::from_rgb(color.r(), color.g(), color.b());
    let bar = with_alpha(solid, if t.dark { 0.18 } else { 0.14 });
    let ink = if t.dark { mix(solid, Color32::WHITE, 0.55) } else { mix(solid, Color32::BLACK, 0.35) };
    (bar, ink)
}

/// Push the theme into egui's own widgets (buttons, menus, windows, sliders…).
pub fn apply(ctx: &egui::Context) {
    let t = theme();
    let egui_theme = if t.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(egui_theme);
    let mut v = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let chrome = t.surface_chrome;
    v.panel_fill = chrome;
    v.window_fill = t.surface_raised;
    v.window_stroke = Stroke::new(1.0, over(t.surface_raised, t.border_strong));
    v.window_corner_radius = CornerRadius::same(RADIUS_3XL as u8);
    v.menu_corner_radius = CornerRadius::same(RADIUS_LG as u8);
    let (sy, sblur, _, scol) = t.shadow_preview.drop.unwrap_or((14.0, 30.0, 0.0, Color32::from_black_alpha(120)));
    let pop = egui::epaint::Shadow { offset: [0, sy as i8], blur: sblur as u8, spread: 0, color: with_alpha(scol, 0.45) };
    v.window_shadow = pop;
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 20, spread: 0, color: with_alpha(scol, 0.35) };
    v.extreme_bg_color = t.surface_inset;
    v.text_edit_bg_color = Some(t.surface_inset);
    v.faint_bg_color = over(chrome, t.surface_hover);
    v.code_bg_color = t.surface_inset;
    v.hyperlink_color = t.accent_text;
    v.warn_fg_color = t.accent_text;
    v.error_fg_color = t.status_live;
    v.selection.bg_fill = over(chrome, with_alpha(t.accent, if t.dark { 0.32 } else { 0.38 }));
    // Keyboard focus: solid 2px in accent-text.
    v.selection.stroke = Stroke::new(2.0, t.accent_text);
    v.slider_trailing_fill = true;
    v.striped = false;
    v.window_highlight_topmost = false;

    let radius = CornerRadius::same(RADIUS_SM as u8);
    let hover = over(chrome, t.surface_hover);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = chrome;
    w.noninteractive.weak_bg_fill = chrome;
    w.noninteractive.bg_stroke = Stroke::new(1.0, over(chrome, t.border_subtle));
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_secondary);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = over(chrome, t.border_strong);
    w.inactive.weak_bg_fill = hover;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, t.text_secondary);
    w.inactive.corner_radius = radius;

    w.hovered.bg_fill = over(chrome, with_alpha(t.text_muted, 0.45));
    w.hovered.weak_bg_fill = over(hover, t.surface_hover);
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0, t.text_primary);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = t.accent;
    w.active.weak_bg_fill = over(chrome, t.accent_tint);
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0, t.text_primary);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open.bg_fill = hover;
    w.open.weak_bg_fill = over(t.surface_raised, t.surface_hover);
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, t.text_primary);
    w.open.corner_radius = radius;

    ctx.set_visuals_of(egui_theme, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(SPACE_1_5, SPACE_1_5);
        s.spacing.button_padding = egui::vec2(SPACE_2_5, SPACE_1);
        s.spacing.menu_margin = egui::Margin::same(SPACE_1_5 as i8);
        s.spacing.window_margin = egui::Margin::same(SPACE_3_5 as i8);
        s.spacing.interact_size.y = 24.0;
        s.spacing.slider_rail_height = 4.0;
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = false;
        // Handle in the quiet widget fill, not in text colour.
        s.spacing.scroll.foreground_color = false;
        s.text_styles = super::fonts::text_styles();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_theme_files_define_every_token() {
        // Parsing panics on a missing or malformed token.
        assert!(dark().dark);
        assert!(!light().dark);
        assert_eq!(dark().accent, Color32::from_rgb(0xff, 0xa6, 0x3d));
        assert_eq!(light().accent_text, Color32::from_rgb(0x9a, 0x52, 0x00));
    }

    #[test]
    fn rgba_tokens_are_premultiplied() {
        // rgba(255,255,255,0.06) → alpha 15, premultiplied channels 15.
        let c = dark().surface_hover;
        assert_eq!(c.a(), 15);
        assert_eq!(c.r(), 15);
    }

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn interface_text_meets_4_5_to_1() {
        for t in [dark(), light()] {
            for bg in [t.surface_chrome, t.surface_app, t.surface_raised] {
                for fg in [t.text_primary, t.text_secondary, t.text_muted, t.accent_text] {
                    assert!(contrast(fg, bg) >= 4.5, "{}: {fg:?} on {bg:?} = {}", t.id, contrast(fg, bg));
                }
                assert!(contrast(t.accent_text, over(bg, t.accent_tint)) >= 4.5, "{}: accent-text on accent-tint", t.id);
            }
            assert!(contrast(t.on_accent, t.accent) >= 4.5);
        }
    }
}
