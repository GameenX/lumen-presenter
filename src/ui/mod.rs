//! Interface style: theme tokens, the Inter typeface, the icon family and the
//! shared components. Everything visual about the operator UI starts here;
//! screens should not carry literal colours, fonts or icon glyphs of their own.

// The module mirrors the whole design system (every token, icon and
// component), including the parts no screen uses yet.
#![allow(dead_code)]

pub mod fonts;
pub mod icons;
pub mod theme;
pub mod widgets;

pub use fonts::{Weight, font};
pub use icons::Icon;
pub use theme::theme;

/// Interface font at the body weight (500).
pub fn font_m(size: f32) -> eframe::egui::FontId {
    font(size, Weight::Medium)
}
