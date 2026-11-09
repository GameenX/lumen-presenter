//! The interface typeface: Inter 400/500/600/700, bundled in the program and
//! registered here and nowhere else.
//!
//! Each weight is its own egui family (`ui-400` … `ui-700`). egui's built-in
//! `Proportional` family is left alone because slide content set to "App Sans"
//! is drawn with it — the projected picture must not change with the UI font.

use eframe::egui::{self, FontFamily, FontId, TextStyle};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl Weight {
    const ALL: [Weight; 4] = [Weight::Regular, Weight::Medium, Weight::SemiBold, Weight::Bold];

    fn family_name(self) -> &'static str {
        match self {
            Weight::Regular => "ui-400",
            Weight::Medium => "ui-500",
            Weight::SemiBold => "ui-600",
            Weight::Bold => "ui-700",
        }
    }

    pub fn family(self) -> FontFamily {
        FontFamily::Name(self.family_name().into())
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Weight::Regular => include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
            Weight::Medium => include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
            Weight::SemiBold => include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
            Weight::Bold => include_bytes!("../../assets/fonts/Inter-Bold.ttf"),
        }
    }
}

/// Interface font at `size` px.
pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(size, weight.family())
}

// --- the design system's type styles (tokens.json → type) -------------------
pub fn title_doc() -> FontId { font(17.0, Weight::Bold) }
pub fn body() -> FontId { font(13.0, Weight::Medium) }
pub fn body_regular() -> FontId { font(13.0, Weight::Regular) }
pub fn body_strong() -> FontId { font(13.0, Weight::SemiBold) }
pub fn menu() -> FontId { font(12.5, Weight::Medium) }
pub fn toolbar_label() -> FontId { font(11.0, Weight::SemiBold) }
pub fn section_label() -> FontId { font(11.0, Weight::Bold) }
pub fn caption() -> FontId { font(11.5, Weight::Medium) }
pub fn slide_label() -> FontId { font(11.5, Weight::SemiBold) }
pub fn slide_number() -> FontId { font(11.5, Weight::Bold) }

/// `section-label` letter spacing (0.09em at 11px).
pub const SECTION_TRACKING: f32 = 0.09 * 11.0;

/// Styles used by egui's own widgets (labels, buttons, menus, text fields).
pub fn text_styles() -> BTreeMap<TextStyle, FontId> {
    [
        (TextStyle::Small, caption()),
        (TextStyle::Body, body()),
        (TextStyle::Button, body()),
        (TextStyle::Heading, title_doc()),
        // Inter has no monospace cut; times that must not jitter are painted
        // with `widgets::tabular_text`, which gives every digit the same cell.
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into()
}

/// Register the four weights. Each family falls back to egui's own fonts
/// (and the OS symbol font added by the app) for characters Inter lacks.
pub fn install(ctx: &egui::Context) {
    let defaults = egui::FontDefinitions::default();
    let fallbacks: Vec<(String, egui::FontData)> = defaults
        .families
        .get(&FontFamily::Proportional)
        .into_iter()
        .flatten()
        .filter_map(|name| defaults.font_data.get(name).map(|d| (name.clone(), (**d).clone())))
        .collect();
    for w in Weight::ALL {
        ctx.add_font(FontInsert {
            name: format!("Inter-{}", w.family_name()),
            data: egui::FontData::from_static(w.bytes()),
            families: vec![InsertFontFamily { family: w.family(), priority: FontPriority::Highest }],
        });
    }
    for (name, data) in fallbacks {
        ctx.add_font(FontInsert {
            // Own name: egui skips inserts whose name is already registered.
            name: format!("ui-fallback-{name}"),
            data,
            families: Weight::ALL
                .into_iter()
                .map(|w| InsertFontFamily { family: w.family(), priority: FontPriority::Lowest })
                .collect(),
        });
    }
}

/// Every interface family, for fonts the app adds as a last-resort fallback.
pub fn families() -> impl Iterator<Item = FontFamily> {
    Weight::ALL.into_iter().map(Weight::family)
}
