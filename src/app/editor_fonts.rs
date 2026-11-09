//! Text tab font controls: every installed font family (each shown in its own
//! typeface), the family's styles, size, B / I / U, colour, and the gear
//! popup with the finer text settings.

use super::*;
use crate::fonts;
use super::editor_inspector::toggle_btn;

/// Built-in families offered above the installed ones.
const APP_SANS: &str = "App Sans";
const APP_MONO: &str = "App Monospace";
const ROW_H: f32 = 22.0;
/// Larger font files are listed in the interface font (loading them just to
/// draw a name would cost a lot of memory).
const PREVIEW_MAX_BYTES: u64 = 12 * 1024 * 1024;

fn family_label(st: &TextStyle) -> String {
    if !st.font_family.is_empty() {
        return st.font_family.clone();
    }
    match st.font {
        FontFace::Monospace => APP_MONO.into(),
        _ => APP_SANS.into(),
    }
}

fn style_label(st: &TextStyle) -> String {
    if !st.font_family.is_empty() {
        if let Some(f) = fonts::catalog().and_then(|c| c.face(&st.font_family, &st.font_style).map(|f| f.style.clone())) {
            return f;
        }
        return if st.font_style.is_empty() { "Regular".into() } else { st.font_style.clone() };
    }
    match st.font {
        FontFace::Bold => "Bold".into(),
        _ => "Regular".into(),
    }
}

/// The egui family a list row / header is drawn with.
fn preview_family(name: &str, style: &str) -> egui::FontFamily {
    match name {
        APP_MONO => egui::FontFamily::Monospace,
        APP_SANS => egui::FontFamily::Proportional,
        _ => {
            let small = fonts::catalog().and_then(|c| c.face(name, style).map(|f| f.file_len <= PREVIEW_MAX_BYTES)).unwrap_or(false);
            if small {
                fonts::egui_family(name, style).unwrap_or(egui::FontFamily::Proportional)
            } else {
                egui::FontFamily::Proportional
            }
        }
    }
}

/// Is the current face bold / italic?
fn face_state(st: &TextStyle) -> (bool, bool) {
    if st.font_family.is_empty() {
        return (st.font == FontFace::Bold, st.italic);
    }
    match fonts::catalog().and_then(|c| c.face(&st.font_family, &st.font_style).cloned()) {
        Some(f) => (f.weight >= 600.0, f.italic || st.italic),
        None => (false, st.italic),
    }
}

fn set_family(st: &mut TextStyle, name: &str) {
    match name {
        APP_SANS => {
            st.font_family.clear();
            st.font_style.clear();
            if st.font == FontFace::Monospace {
                st.font = FontFace::Regular;
            }
        }
        APP_MONO => {
            st.font_family.clear();
            st.font_style.clear();
            st.font = FontFace::Monospace;
        }
        _ => {
            let (bold, italic) = face_state(st);
            st.font_family = name.to_owned();
            // Keep the same look (bold / italic) when the new family has it.
            let cat = fonts::catalog();
            let fam = cat.as_ref().and_then(|c| c.family(name));
            st.font_style = fam
                .and_then(|f| f.face(&st.font_style).or_else(|| f.nearest(if bold { 700.0 } else { 400.0 }, italic)).or_else(|| Some(f.default_face())))
                .map(|f| f.style.clone())
                .unwrap_or_default();
            if fam.and_then(|f| f.face(&st.font_style)).is_some_and(|f| f.italic) {
                st.italic = false;
            }
        }
    }
}

impl PresenterApp {
    /// Family, style, size, B / I / U / gear and colour (like the original's Text tab).
    pub(super) fn font_controls(&mut self, ui: &mut egui::Ui, st: &mut TextStyle) {
        let catalog = fonts::catalog();
        let full_w = ui.available_width();
        // --- family -----------------------------------------------------
        let fam_name = family_label(st);
        let style_name = style_label(st);
        let (r, resp) = ui.allocate_exact_size(vec2(full_w, 26.0), Sense::click());
        let open_fill = if self.font_list_open { theme().accent_tint } else if resp.hovered() { over(theme().surface_inset, theme().surface_hover) } else { theme().surface_inset };
        ui.painter().rect_filled(r, 3.0, open_fill);
        let header_font = FontId::new(15.0, preview_family(&fam_name, &style_name));
        let clip = ui.painter().with_clip_rect(r.shrink2(vec2(8.0, 0.0)).with_max_x(r.max.x - 22.0));
        clip.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, &fam_name, header_font, theme().text_primary);
        ui::icons::paint(ui.painter(), Rect::from_center_size(r.right_center() - vec2(12.0, 0.0), vec2(14.0, 14.0)), Icon::ChevD, 14.0, theme().text_muted);
        let resp = resp.on_hover_text(if catalog.is_some() { "Font" } else { "Looking for installed fonts…" });
        if resp.clicked() {
            self.font_list_open = !self.font_list_open;
            self.font_list_scroll = true;
            self.text_gear_open = false;
        }
        if self.font_list_open {
            self.font_list_popup(ui.ctx(), r, st, resp.rect);
        }
        // --- style + size -----------------------------------------------
        ui.horizontal(|ui| {
            let size_w = 74.0;
            let combo_w = (full_w - size_w - ui.spacing().item_spacing.x - 8.0).max(80.0);
            egui::ComboBox::from_id_salt("font_style").selected_text(&style_name).width(combo_w).show_ui(ui, |ui| {
                ui.set_min_width(combo_w);
                if st.font_family.is_empty() {
                    if st.font == FontFace::Monospace {
                        let _ = ui.selectable_label(true, "Regular");
                    } else {
                        ui.selectable_value(&mut st.font, FontFace::Regular, "Regular");
                        ui.selectable_value(&mut st.font, FontFace::Bold, "Bold");
                    }
                } else if let Some(fam) = catalog.as_ref().and_then(|c| c.family(&st.font_family)) {
                    for f in &fam.faces {
                        let on = f.style.eq_ignore_ascii_case(&style_name);
                        let text = RichText::new(&f.style).font(FontId::new(14.0, preview_family(&fam.name, &f.style)));
                        if ui.selectable_label(on, text).clicked() {
                            st.font_style = f.style.clone();
                            if f.italic {
                                st.italic = false;
                            }
                        }
                    }
                } else {
                    ui.label(RichText::new("This font is not installed on this computer").color(theme().text_muted));
                }
            });
            ui.add(egui::DragValue::new(&mut st.size).range(4.0..=400.0).speed(0.5).fixed_decimals(0).min_decimals(0));
        });
        // --- B I U gear + colour ---------------------------------------
        ui.horizontal(|ui| {
            let (bold, italic) = face_state(st);
            if toggle_btn(ui, "B", bold, "Bold") {
                self.toggle_bold(st, bold, italic);
            }
            if toggle_btn(ui, "I", italic, "Italic") {
                self.toggle_italic(st, bold, italic);
            }
            if toggle_btn(ui, "U", st.underline, "Underline") {
                st.underline = !st.underline;
            }
            let gear = widgets::icon_button(ui, Icon::Sliders, "More text settings", self.text_gear_open, 26.0);
            if gear.clicked() {
                self.text_gear_open = !self.text_gear_open;
                self.font_list_open = false;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| color_edit(ui, &mut st.color));
            if self.text_gear_open {
                self.text_gear_popup(ui.ctx(), gear.rect, st);
            }
        });
    }

    fn toggle_bold(&mut self, st: &mut TextStyle, bold: bool, italic: bool) {
        if st.font_family.is_empty() {
            st.font = if bold { FontFace::Regular } else { FontFace::Bold };
            return;
        }
        let Some(cat) = fonts::catalog() else { return };
        let Some(fam) = cat.family(&st.font_family) else { return };
        let face_italic = fam.face(&st.font_style).is_some_and(|f| f.italic);
        let want = if bold { 400.0 } else { 700.0 };
        let pick = fam.nearest(want, face_italic).or_else(|| fam.nearest(want, !face_italic));
        match pick {
            Some(f) if (f.weight >= 600.0) != bold => {
                st.font_style = f.style.clone();
                st.italic = italic && !f.italic;
            }
            _ => self.notify(format!("{} has no {} style", st.font_family, if bold { "regular" } else { "bold" })),
        }
    }

    fn toggle_italic(&mut self, st: &mut TextStyle, bold: bool, italic: bool) {
        if st.font_family.is_empty() {
            st.italic = !st.italic;
            return;
        }
        let Some(cat) = fonts::catalog() else {
            st.italic = !st.italic;
            return;
        };
        let Some(fam) = cat.family(&st.font_family) else {
            st.italic = !st.italic;
            return;
        };
        let weight = fam.face(&st.font_style).map(|f| f.weight).unwrap_or(if bold { 700.0 } else { 400.0 });
        match fam.nearest(weight, !italic) {
            // A real italic (or upright) face of the family.
            Some(f) => {
                st.font_style = f.style.clone();
                st.italic = false;
            }
            // No italic face: slant the regular one.
            None => st.italic = !italic,
        }
    }

    fn font_list_popup(&mut self, ctx: &egui::Context, anchor: Rect, st: &mut TextStyle, opener: Rect) {
        let catalog = fonts::catalog();
        let mut names: Vec<String> = vec![APP_SANS.into(), APP_MONO.into()];
        if let Some(c) = &catalog {
            names.extend(c.families.iter().map(|f| f.name.clone()));
        }
        let filter = self.font_filter.to_lowercase();
        let names: Vec<String> = names.into_iter().filter(|n| filter.is_empty() || n.to_lowercase().contains(&filter)).collect();
        let current = family_label(st);
        let mut picked: Option<String> = None;
        let width = anchor.width().max(240.0);
        let area = egui::Area::new(egui::Id::new("font_family_list")).order(egui::Order::Foreground).fixed_pos(anchor.left_bottom() + vec2(0.0, 2.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_width(width);
                let r = ui.add(egui::TextEdit::singleline(&mut self.font_filter).hint_text("Find a font").desired_width(width));
                if self.font_list_scroll {
                    r.request_focus();
                }
                if catalog.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Looking for installed fonts…");
                    });
                }
                let mut sa = egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]);
                if self.font_list_scroll {
                    if let Some(i) = names.iter().position(|n| *n == current) {
                        sa = sa.vertical_scroll_offset((i as f32 * (ROW_H + ui.spacing().item_spacing.y) - 120.0).max(0.0));
                    }
                    self.font_list_scroll = false;
                }
                sa.show_rows(ui, ROW_H, names.len(), |ui, range| {
                    for name in &names[range] {
                        let on = *name == current;
                        let (r, resp) = ui.allocate_exact_size(vec2(width - 12.0, ROW_H), Sense::click());
                        if on {
                            ui.painter().rect_filled(r, CornerRadius::same(RADIUS_XS as u8), theme().accent_tint);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(RADIUS_XS as u8), theme().surface_hover);
                        }
                        let style = catalog.as_ref().and_then(|c| c.family(name)).map(|f| f.default_face().style.clone()).unwrap_or_default();
                        let font = FontId::new(15.0, preview_family(name, &style));
                        ui.painter().with_clip_rect(r).text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, name, font, theme().text_primary);
                        if resp.clicked() {
                            picked = Some(name.clone());
                        }
                    }
                });
                if let Some(c) = &catalog {
                    ui.label(RichText::new(format!("{} installed fonts", c.families.len())).small().color(theme().text_muted));
                }
            });
        });
        if let Some(name) = picked {
            set_family(st, &name);
            self.font_list_open = false;
            self.font_filter.clear();
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.font_list_open = false;
        } else if pressed_outside(ctx, area.response.rect, opener) {
            self.font_list_open = false;
        }
    }

    fn text_gear_popup(&mut self, ctx: &egui::Context, anchor: Rect, st: &mut TextStyle) {
        let area = egui::Area::new(egui::Id::new("text_gear_popup")).order(egui::Order::Foreground).fixed_pos(anchor.left_bottom() + vec2(-60.0, 4.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(240.0);
                ui.checkbox(&mut st.strike, "Strikethrough");
                ui.add_space(4.0);
                egui::Grid::new("text_gear").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    ui.label("Capitalization");
                    let current = if st.uppercase {
                        "All Caps"
                    } else {
                        match st.transform {
                            TextTransform::None => "None",
                            TextTransform::SmallCaps => "Small Caps",
                            TextTransform::Title => "Title Case",
                            TextTransform::Lower => "lowercase",
                        }
                    };
                    egui::ComboBox::from_id_salt("caps").selected_text(current).width(110.0).show_ui(ui, |ui| {
                        for (label, upper, tr) in [
                            ("None", false, TextTransform::None),
                            ("All Caps", true, TextTransform::None),
                            ("Small Caps", false, TextTransform::SmallCaps),
                            ("Title Case", false, TextTransform::Title),
                            ("lowercase", false, TextTransform::Lower),
                        ] {
                            if ui.selectable_label(current == label, label).clicked() {
                                st.uppercase = upper;
                                st.transform = tr;
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Baseline");
                    ui.horizontal(|ui| {
                        for (v, label, tip) in [(-1i8, "A₀", "Subscript"), (1i8, "A⁰", "Superscript")] {
                            let on = st.baseline == v;
                            let b = egui::Button::new(label).fill(if on { theme().accent_tint } else { theme().surface_hover }).min_size(vec2(30.0, 22.0));
                            if ui.add(b).on_hover_text(tip).clicked() {
                                st.baseline = if on { 0 } else { v };
                            }
                        }
                    });
                    ui.end_row();

                    let num = |ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, speed: f64| {
                        ui.add(egui::DragValue::new(v).range(range).speed(speed).fixed_decimals(1));
                    };
                    ui.label("Character Spacing");
                    num(ui, &mut st.letter_spacing, -20.0..=100.0, 0.1);
                    ui.end_row();
                    ui.label("Line Height");
                    num(ui, &mut st.line_spacing, 0.5..=3.0, 0.01);
                    ui.end_row();
                    ui.label("Line Spacing");
                    num(ui, &mut st.line_gap, -200.0..=400.0, 0.5);
                    ui.end_row();
                    ui.label("Paragraph Spacing");
                    num(ui, &mut st.para_spacing, 0.0..=400.0, 0.5);
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label("Margins");
                egui::Grid::new("text_margins").num_columns(2).spacing([16.0, 2.0]).show(ui, |ui| {
                    for (row, pair) in [[(0usize, "Left"), (1, "Top")], [(2, "Bottom"), (3, "Right")]].iter().enumerate() {
                        for (i, _) in pair {
                            ui.add(egui::DragValue::new(&mut st.margins[*i]).range(0.0..=960.0).speed(0.5).fixed_decimals(1));
                        }
                        ui.end_row();
                        for (_, label) in pair {
                            ui.label(RichText::new(*label).small().color(theme().text_muted));
                        }
                        ui.end_row();
                        let _ = row;
                    }
                });
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) || pressed_outside(ctx, area.response.rect, anchor) {
            self.text_gear_open = false;
        }
    }
}

/// A click outside the popup, its opener and any menu it opened (e.g. a dropdown).
fn pressed_outside(ctx: &egui::Context, popup: Rect, opener: Rect) -> bool {
    let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) else { return false };
    if popup.contains(pos) || opener.contains(pos) {
        return false;
    }
    // Clicks inside another floating layer (a dropdown list) do not count.
    !ctx.layer_id_at(pos).is_some_and(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Tooltip))
}
