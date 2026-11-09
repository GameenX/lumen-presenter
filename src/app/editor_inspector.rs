//! Editor inspector (right side). Tabs follow the selection, like the original:
//!
//! * nothing selected → Presentation / Slide / Build
//! * text or shape    → Shape / Text / Build
//! * media            → Shape / Media / Build
//! * video input      → Shape / Input / Build
//! * web              → Shape / Web / Build
//! * footer → Text, background → Media

use super::editor::Target;
use super::*;

const SIZES: [[u32; 2]; 5] = [[1920, 1080], [1280, 720], [3840, 2160], [1024, 768], [1080, 1920]];

impl PresenterApp {
    pub(super) fn edit_inspector(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let target = self.target(pres);
        let slide = pres.slides.get(self.sel_slide);
        let tabs: &[&str] = match target {
            Target::None => &["Presentation", "Slide", "Build"],
            Target::Main => &["Shape", "Text", "Build"],
            Target::Footer => &["Text"],
            Target::Background => &["Media"],
            Target::Extra(i) => match slide.map(|s| &s.elements[i].kind) {
                Some(ElementKind::Media { .. }) => &["Shape", "Media", "Build"],
                Some(ElementKind::VideoInput { .. }) => &["Shape", "Input", "Build"],
                Some(ElementKind::Web { .. }) => &["Shape", "Web", "Build"],
                _ => &["Shape", "Text", "Build"],
            },
        };
        let tab = (self.edit_tab as usize).min(tabs.len() - 1);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let w = (ui.available_width() - 4.0 - 2.0 * (tabs.len() as f32 - 1.0)) / tabs.len() as f32;
            for (i, t) in tabs.iter().enumerate() {
                // The open tab is this pane's accent: accent fill, on-accent ink.
                let th = theme();
                let b = egui::Button::new(RichText::new(*t).font(ui::font(12.0, Weight::SemiBold)).color(if i == tab { th.on_accent } else { th.text_muted }))
                    .fill(if i == tab { th.accent } else { th.surface_tabs })
                    .corner_radius(CornerRadius::same(RADIUS_MD as u8))
                    .min_size(vec2(w, 26.0));
                if ui.add(b).clicked() {
                    self.edit_tab = i as u8;
                }
            }
        });
        let bottom_h = 34.0;
        let body_h = ui.available_height() - bottom_h;
        egui::ScrollArea::vertical().id_salt("inspector").max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| match (target, tabs[tab]) {
                (Target::None, "Presentation") => self.inspector_presentation(ui, pres),
                (Target::None, "Slide") => self.inspector_slide(ui, pres),
                (Target::None, _) => self.inspector_slide_build(ui, pres),
                (Target::Footer, _) => self.inspector_footer(ui, pres),
                (Target::Background, _) => self.inspector_background(ui, pres),
                (t, "Shape") => self.inspector_shape(ui, pres, t),
                (t, "Text") => self.inspector_text(ui, pres, t),
                (t, "Build") => self.inspector_build(ui, pres, t),
                (Target::Extra(i), _) => self.inspector_source(ui, pres, i),
                _ => {}
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let notes = egui::Button::new("Slide Notes").fill(if self.notes_open { theme().accent_tint } else { theme().surface_hover });
            if ui.add(notes).clicked() {
                self.notes_open = !self.notes_open;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.0);
                if ui.button("Show").on_hover_text("Back to Show view").clicked() {
                    self.mode = Mode::Show;
                }
            });
        });
    }

    fn inspector_presentation(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let mut p = pres.clone();
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(f32::INFINITY));
        if p.kind != PresentationKind::Theme {
            ui.horizontal(|ui| {
                ui.label("Type");
                egui::ComboBox::from_id_salt("pkind").selected_text(format!("{:?}", p.kind)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut p.kind, PresentationKind::Song, "Song");
                    ui.selectable_value(&mut p.kind, PresentationKind::Presentation, "Presentation");
                    ui.selectable_value(&mut p.kind, PresentationKind::Scripture, "Scripture");
                });
            });
        }
        ui.separator();
        let mut has_bg = p.background.is_some();
        if ui.checkbox(&mut has_bg, "Background").changed() {
            p.background = if has_bg { self.lib.media.first().map(|m| m.background.clone()).or(Some(Background::Solid(Rgba::rgb(0, 0, 0)))) } else { None };
        }
        if p.background.is_some() {
            background_combo(ui, "pbg_edit", &mut p.background, &self.lib.media, "None");
        }
        ui.separator();
        ui.label("Size");
        egui::ComboBox::from_id_salt("psize").selected_text(format!("{} x {}", p.size[0], p.size[1])).width(ui.available_width()).show_ui(ui, |ui| {
            for s in SIZES {
                ui.selectable_value(&mut p.size, s, format!("{} x {}", s[0], s[1]));
            }
        });
        ui.separator();
        ui.label("Transition");
        let label = match p.transition {
            Some(k) => k.label().to_owned(),
            None => "Choose Transition".to_owned(),
        };
        ui.menu_button(label, |ui| {
            if ui.selectable_label(p.transition.is_none(), format!("Use slide control ({})", self.slide_transition().0.label())).clicked() {
                p.transition = None;
                ui.close();
            }
            for k in TransitionKind::ALL {
                if ui.selectable_label(p.transition == Some(k), k.label()).clicked() {
                    p.transition = Some(k);
                    ui.close();
                }
            }
        });
        ui.separator();
        ui.label("Copyright");
        egui::Grid::new("copyright").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
            for (label, field) in [
                ("Title", &mut p.meta.title),
                ("Artist", &mut p.meta.artist),
                ("Author", &mut p.meta.author),
                ("Publisher", &mut p.meta.publisher),
                ("CCLI #", &mut p.meta.ccli),
                ("Year", &mut p.meta.year),
            ] {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(label);
                });
                ui.add(egui::TextEdit::singleline(field).desired_width(180.0));
                ui.end_row();
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.checkbox(&mut p.meta.display_copyright, "Display Copyright").on_hover_text("Show these credits at the bottom of the first slide");
        });
        ui.label("Other notice");
        ui.add(egui::TextEdit::singleline(&mut p.copyright).desired_width(f32::INFINITY));
        if p != *pres {
            self.mutate(&format!("pres{pid}"), |l| {
                if let Some(x) = l.presentation_mut(pid) {
                    *x = p;
                }
            });
        }
    }

    fn inspector_slide(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let idx = self.sel_slide;
        let Some(orig) = pres.slides.get(idx).cloned() else {
            ui.label("This presentation has no slides yet.");
            if ui.button("+ Add slide").clicked() {
                self.apply_slide_action(pid, SlideAction::Add);
            }
            return;
        };
        let mut s = orig.clone();
        ui.label(if pres.kind == PresentationKind::Theme { "Name (Group)" } else { "Group" });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut s.group).desired_width(130.0));
            egui::ComboBox::from_id_salt("grp_edit").selected_text("").width(24.0).show_ui(ui, |ui| {
                for g in GROUP_PRESETS {
                    if ui.selectable_label(false, g).clicked() {
                        s.group = g.to_owned();
                        s.group_color = group_color(g);
                    }
                }
            });
            color_edit(ui, &mut s.group_color);
        });
        ui.label("Background");
        background_combo(ui, "sbg_edit", &mut s.background, &self.lib.media, "Use presentation's");
        ui.checkbox(&mut s.enabled, "Enabled (skipped when stepping if off)");
        ui.label("Stage notes");
        ui.add(egui::TextEdit::multiline(&mut s.notes).desired_rows(2).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        ui.label(
            RichText::new("Click an element on the slide to edit its Shape, Text and Build. Use + on the canvas to add text, shapes, media, video inputs or web elements.")
                .small()
                .color(theme().text_muted),
        );
        ui.add_space(6.0);
        if ui.button("Go live with this slide").clicked() {
            self.go_live(pid, idx);
        }
        if s != orig {
            self.mutate(&format!("slide{}", orig.id), |l| {
                if let Some(x) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                    *x = s;
                }
            });
        }
    }

    /// Build overview when nothing is selected: every element's Build In at a glance.
    fn inspector_slide_build(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let idx = self.sel_slide;
        let Some(slide) = pres.slides.get(idx).cloned() else { return };
        ui.label(RichText::new("Build order").strong());
        ui.label(RichText::new("Elements build in after the slide goes live.").small().color(theme().text_muted));
        ui.add_space(4.0);
        let mut s = slide.clone();
        egui::Grid::new("build_overview").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            for (i, el) in s.elements.iter_mut().enumerate().rev() {
                ui.label(&el.name);
                effect_combo(ui, ("ov_in", i), &mut el.build.build_in.effect);
                ui.end_row();
            }
            if !slide.text.trim().is_empty() {
                ui.label("T Slide text");
                effect_combo(ui, "ov_main", &mut s.text_build.build_in.effect);
                ui.end_row();
            }
        });
        if s.elements.is_empty() && slide.text.trim().is_empty() {
            ui.label(RichText::new("This slide has no elements yet.").color(theme().text_muted));
        }
        if ui.button("Preview builds").clicked() {
            self.build_preview = Some(Instant::now());
        }
        if s != slide {
            self.mutate(&format!("build{}", slide.id), |l| {
                if let Some(x) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                    *x = s;
                }
            });
        }
    }

    fn inspector_footer(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let idx = self.sel_slide;
        let Some(orig) = pres.slides.get(idx).map(|s| s.footer.clone()) else { return };
        let mut f = orig.clone();
        ui.label("Footer text");
        ui.add(egui::TextEdit::multiline(&mut f).desired_rows(2).desired_width(f32::INFINITY));
        ui.label(RichText::new("The footer uses the slide text's colour at a smaller size.").small().color(theme().text_muted));
        if f != orig {
            self.mutate(&format!("footer{idx}"), |l| {
                if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                    s.footer = f;
                }
            });
        }
    }

    fn inspector_background(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let idx = self.sel_slide;
        let Some(orig) = pres.slides.get(idx).map(|s| s.background.clone()) else { return };
        let mut bg = orig.clone();
        ui.label("Slide background");
        background_combo(ui, "bg_target", &mut bg, &self.lib.media, "Use presentation's");
        ui.label(RichText::new("Press Delete to remove the background from this slide.").small().color(theme().text_muted));
        if bg != orig {
            self.mutate("", |l| {
                if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                    s.background = bg;
                }
            });
        }
    }

    // ---- element editing helpers -------------------------------------

    /// Style of the main text: a theme slide edits its own style; other
    /// presentations edit the style shared by all their slides.
    /// The main text box style of the selected slide (its own, else the presentation's).
    fn edited_style(&self, pres: &Presentation) -> TextStyle {
        pres.slides.get(self.sel_slide).and_then(|s| s.style.clone()).unwrap_or_else(|| pres.style.clone())
    }

    /// Copy the selected slide's text box look to every slide of the presentation.
    fn apply_style_to_all(&mut self, pres: &Presentation) {
        let style = self.edited_style(pres);
        let pid = pres.id;
        let n = pres.slides.len();
        self.mutate("", |l| {
            if let Some(p) = l.presentation_mut(pid) {
                p.style = style;
                for s in &mut p.slides {
                    s.style = None;
                }
            }
        });
        self.notify(format!("Text box format applied to all {n} slides — Ctrl+Z to undo"));
    }

    fn target_style(&self, pres: &Presentation, t: Target) -> Option<TextStyle> {
        match t {
            Target::Main => Some(self.edited_style(pres)),
            Target::Extra(i) => pres.slides.get(self.sel_slide).and_then(|s| s.elements.get(i)).map(|e| e.style.clone()),
            _ => None,
        }
    }

    pub(super) fn update_target_style(&mut self, pres: &Presentation, t: Target, key: &str, f: impl FnOnce(&mut TextStyle)) {
        let Some(mut style) = self.target_style(pres, t) else { return };
        let before = style.clone();
        f(&mut style);
        if style == before {
            return;
        }
        let pid = pres.id;
        let idx = self.sel_slide;
        self.mutate(&format!("{key}{pid}_{idx}"), |l| {
            if let Some(p) = l.presentation_mut(pid) {
                match t {
                    // Only the selected slide's text box changes.
                    Target::Main => {
                        if let Some(s) = p.slides.get_mut(idx) {
                            s.style = Some(style);
                        }
                    }
                    Target::Extra(i) => {
                        if let Some(e) = p.slides.get_mut(idx).and_then(|s| s.elements.get_mut(i)) {
                            e.style = style;
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    fn update_element(&mut self, pres: &Presentation, i: usize, key: &str, f: impl FnOnce(&mut Element)) {
        let idx = self.sel_slide;
        let Some(orig) = pres.slides.get(idx).and_then(|s| s.elements.get(i)).cloned() else { return };
        let mut el = orig.clone();
        f(&mut el);
        if el == orig {
            return;
        }
        let pid = pres.id;
        self.mutate(&format!("{key}{}", orig.id), |l| {
            if let Some(e) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)).and_then(|s| s.elements.get_mut(i)) {
                *e = el;
            }
        });
    }

    // ---- Shape tab -----------------------------------------------------

    fn inspector_shape(&mut self, ui: &mut egui::Ui, pres: &Presentation, t: Target) {
        let Some(mut st) = self.target_style(pres, t) else { return };
        let size = [pres.size[0] as f32, pres.size[1] as f32];
        let mut element = match t {
            Target::Extra(i) => pres.slides.get(self.sel_slide).and_then(|s| s.elements.get(i)).cloned(),
            _ => None,
        };
        if let Some(el) = element.as_mut() {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut el.name).desired_width(f32::INFINITY));
            if let ElementKind::Shape { shape, sides } = &mut el.kind {
                ui.horizontal(|ui| {
                    ui.label("Shape");
                    egui::ComboBox::from_id_salt("shape_kind").selected_text(shape.label()).show_ui(ui, |ui| {
                        for k in ShapeKind::ALL {
                            ui.selectable_value(shape, k, k.label());
                        }
                    });
                });
                if matches!(shape, ShapeKind::Polygon | ShapeKind::Star) {
                    ui.horizontal(|ui| {
                        ui.label(if *shape == ShapeKind::Star { "Points" } else { "Sides" });
                        ui.add(egui::DragValue::new(sides).range(3..=12));
                    });
                }
            }
        } else {
            ui.label(RichText::new("Slide text box").strong());
            if pres.kind != PresentationKind::Theme {
                ui.label(RichText::new("Applies to every slide of this presentation.").small().color(theme().text_muted));
            }
        }
        section(ui, "Position & Size");
        egui::Grid::new("geom").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
            let mut px = [st.box_rect[0] * size[0], st.box_rect[1] * size[1], st.box_rect[2] * size[0], st.box_rect[3] * size[1]];
            let before = px;
            ui.label("X");
            ui.add(egui::DragValue::new(&mut px[0]).speed(1.0));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut px[1]).speed(1.0));
            ui.end_row();
            ui.label("W");
            ui.add(egui::DragValue::new(&mut px[2]).range(4.0..=20000.0).speed(1.0));
            ui.label("H");
            ui.add(egui::DragValue::new(&mut px[3]).range(4.0..=20000.0).speed(1.0));
            ui.end_row();
            if px != before {
                st.box_rect = [px[0] / size[0], px[1] / size[1], px[2] / size[0], px[3] / size[1]];
            }
        });
        let is_text_box = matches!(t, Target::Main) || element.as_ref().is_some_and(|e| matches!(e.kind, ElementKind::Text));
        ui.horizontal(|ui| {
            ui.label("Rotation");
            ui.add_enabled(!is_text_box, egui::DragValue::new(&mut st.rotation).range(-360.0..=360.0).speed(0.5).suffix("°"))
                .on_disabled_hover_text("Rotation is available for shapes and media");
        });
        ui.horizontal(|ui| {
            ui.label("Opacity");
            let mut pct = st.opacity * 100.0;
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%")).changed() {
                st.opacity = pct / 100.0;
            }
        });
        if t == Target::Main && ui.small_button("Reset text box").clicked() {
            st.box_rect = default_box();
        }
        section(ui, "Fill");
        ui.horizontal(|ui| {
            let mut on = st.box_fill.is_some();
            let mut c = st.box_fill.unwrap_or(Rgba([0, 0, 0, 230]));
            ui.checkbox(&mut on, "Fill");
            if on {
                color_edit(ui, &mut c);
            }
            st.box_fill = on.then_some(c);
        });
        section(ui, "Line");
        ui.horizontal(|ui| {
            let mut on = st.box_stroke.is_some();
            let (mut c, mut w) = st.box_stroke.unwrap_or((Rgba::rgb(255, 255, 255), 4.0));
            ui.checkbox(&mut on, "Line");
            if on {
                color_edit(ui, &mut c);
                ui.add(egui::DragValue::new(&mut w).range(0.5..=60.0).speed(0.2).suffix(" px"));
            }
            st.box_stroke = on.then_some((c, w));
        });
        let has_corner = is_text_box
            || element
                .as_ref()
                .is_some_and(|e| matches!(e.kind, ElementKind::Media { .. } | ElementKind::Shape { shape: ShapeKind::Rectangle | ShapeKind::RoundedRect, .. }));
        if has_corner {
            ui.horizontal(|ui| {
                ui.label("Corner radius");
                ui.add(egui::DragValue::new(&mut st.box_corner).range(0.0..=540.0).speed(0.5).suffix(" px"));
            });
        }
        section(ui, "Shadow");
        ui.horizontal(|ui| {
            let mut on = st.box_shadow.is_some();
            let (mut c, mut off) = st.box_shadow.unwrap_or((Rgba([0, 0, 0, 160]), [8.0, 8.0]));
            ui.checkbox(&mut on, "Shadow");
            if on {
                color_edit(ui, &mut c);
                ui.add(egui::DragValue::new(&mut off[0]).range(-200.0..=200.0).prefix("x "));
                ui.add(egui::DragValue::new(&mut off[1]).range(-200.0..=200.0).prefix("y "));
            }
            st.box_shadow = on.then_some((c, off));
        });
        if st.box_shadow.is_some() && st.box_fill.is_none() && st.box_stroke.is_none() {
            ui.label(RichText::new("The shadow shows once the element has a fill or a line.").small().color(theme().text_muted));
        }
        match (t, element) {
            (Target::Extra(i), Some(mut el)) => {
                el.style = st;
                self.update_element(pres, i, "shape", |e| *e = el);
            }
            _ => self.update_target_style(pres, t, "shape", |s| *s = st),
        }
    }

    // ---- Text tab ------------------------------------------------------

    fn inspector_text(&mut self, ui: &mut egui::Ui, pres: &Presentation, t: Target) {
        let idx = self.sel_slide;
        let Some(mut st) = self.target_style(pres, t) else { return };
        let mut text = match t {
            Target::Main => pres.slides.get(idx).map(|s| s.text.clone()).unwrap_or_default(),
            Target::Extra(i) => pres.slides.get(idx).and_then(|s| s.elements.get(i)).map(|e| e.text.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        let orig_text = text.clone();
        ui.label("Text");
        let r = ui.add(egui::TextEdit::multiline(&mut text).font(ui::font_m(15.0)).desired_rows(5).desired_width(f32::INFINITY));
        if self.edit_focus_text {
            r.request_focus();
            self.edit_focus_text = false;
        }
        if t == Target::Main && pres.kind != PresentationKind::Theme {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Formatting changes this slide only.").small().color(theme().text_muted));
                let differs = pres.slides.len() > 1 && pres.slides.iter().any(|s| s.style.as_ref().unwrap_or(&pres.style) != &st);
                if ui
                    .add_enabled(differs, egui::Button::new(RichText::new("Apply to all slides").small()))
                    .on_hover_text("Give every slide of this presentation the same text box format as this one")
                    .clicked()
                {
                    self.apply_style_to_all(pres);
                }
            });
        }
        section(ui, "Font");
        self.font_controls(ui, &mut st);
        section(ui, "Paragraph");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.align, TextAlign::Left, "Left");
            ui.selectable_value(&mut st.align, TextAlign::Center, "Center");
            ui.selectable_value(&mut st.align, TextAlign::Right, "Right");
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.valign, VAlign::Top, "Top");
            ui.selectable_value(&mut st.valign, VAlign::Center, "Middle");
            ui.selectable_value(&mut st.valign, VAlign::Bottom, "Bottom");
        });
        egui::Grid::new("para").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Padding");
            let mut pad = st.padding * 1080.0;
            if ui.add(egui::Slider::new(&mut pad, 0.0..=200.0).suffix(" px")).changed() {
                st.padding = pad / 1080.0;
            }
            ui.end_row();
        });
        ui.checkbox(&mut st.autofit, "Shrink text to fit the box");
        section(ui, "Effects");
        ui.checkbox(&mut st.shadow, "Text shadow");
        ui.horizontal(|ui| {
            let mut on = st.outline.is_some();
            let (mut c, mut w) = st.outline.unwrap_or((Rgba::rgb(0, 0, 0), 3.0));
            ui.checkbox(&mut on, "Outline");
            if on {
                color_edit(ui, &mut c);
                ui.add(egui::DragValue::new(&mut w).range(0.5..=20.0).speed(0.1).suffix(" px"));
            }
            st.outline = on.then_some((c, w));
        });
        // Write back: text first, then formatting on the updated presentation.
        if text != orig_text {
            let pid = pres.id;
            match t {
                Target::Main => {
                    let sid = pres.slides.get(idx).map(|s| s.id).unwrap_or(0);
                    self.mutate(&format!("text{sid}"), |l| {
                        if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                            s.text = text;
                        }
                    });
                }
                Target::Extra(i) => self.update_element(pres, i, "eltext", |e| e.text = text),
                _ => {}
            }
        }
        let pres_now = self.lib.presentation(pres.id).cloned().unwrap_or_else(|| pres.clone());
        self.update_target_style(&pres_now, t, "text", |s| *s = st);
    }

    // ---- Build tab -----------------------------------------------------

    fn inspector_build(&mut self, ui: &mut egui::Ui, pres: &Presentation, t: Target) {
        let idx = self.sel_slide;
        let Some(slide) = pres.slides.get(idx) else { return };
        let orig = match t {
            Target::Main => slide.text_build,
            Target::Extra(i) => match slide.elements.get(i) {
                Some(e) => e.build,
                None => return,
            },
            _ => return,
        };
        let mut b = orig;
        for (title, build, salt, show_delay) in [("Build In", &mut b.build_in, "bin", true), ("Build Out", &mut b.build_out, "bout", false)] {
            section(ui, title);
            egui::Grid::new(("build_grid", salt)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Effect");
                effect_combo(ui, salt, &mut build.effect);
                ui.end_row();
                ui.label("Duration");
                ui.add_enabled(build.effect != BuildEffect::None, egui::Slider::new(&mut build.duration, 0.1..=5.0).suffix(" s"));
                ui.end_row();
                if show_delay {
                    ui.label("Delay");
                    ui.add_enabled(build.effect != BuildEffect::None, egui::Slider::new(&mut build.delay, 0.0..=10.0).suffix(" s"));
                    ui.end_row();
                }
            });
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Build In plays when the slide goes live; Build Out plays while the next slide's transition runs.")
                .small()
                .color(theme().text_muted),
        );
        if ui.button("Preview Build In").clicked() {
            self.build_preview = Some(Instant::now());
        }
        if b != orig {
            let pid = pres.id;
            match t {
                Target::Main => {
                    let sid = slide.id;
                    self.mutate(&format!("tbuild{sid}"), |l| {
                        if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                            s.text_build = b;
                        }
                    })
                }
                Target::Extra(i) => self.update_element(pres, i, "build", |e| e.build = b),
                _ => {}
            }
        }
    }

    // ---- Media / Input / Web tab --------------------------------------

    fn inspector_source(&mut self, ui: &mut egui::Ui, pres: &Presentation, i: usize) {
        let Some(orig) = pres.slides.get(self.sel_slide).and_then(|s| s.elements.get(i)).cloned() else { return };
        let mut el = orig.clone();
        match &mut el.kind {
            ElementKind::Media { source } => {
                let current = match source {
                    MediaSource::Image(p) | MediaSource::Video(p) => p.clone(),
                    MediaSource::Background(bg) => bg.kind_label().to_owned(),
                };
                ui.label("Source");
                ui.label(RichText::new(current).small());
                ui.horizontal(|ui| {
                    if ui.button("Choose file…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Images and video", &["png", "jpg", "jpeg", "gif", "bmp", "webp", "mp4", "mov", "mkv", "webm", "avi", "m4v"])
                            .pick_file()
                        {
                            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                            let p = path.display().to_string();
                            *source = if ["mp4", "mov", "mkv", "webm", "avi", "m4v"].contains(&ext.as_str()) { MediaSource::Video(p) } else { MediaSource::Image(p) };
                        }
                    }
                    let mut pick: Option<Background> = None;
                    ui.menu_button("From media bin", |ui| {
                        for m in &self.lib.media {
                            if ui.button(&m.name).clicked() {
                                pick = Some(m.background.clone());
                                ui.close();
                            }
                        }
                    });
                    if let Some(bg) = pick {
                        *source = MediaSource::Background(bg);
                    }
                });
                if matches!(source, MediaSource::Video(_)) {
                    ui.label(RichText::new("Video playback inside slides is not included yet; a placeholder is shown.").small().color(theme().text_muted));
                }
            }
            ElementKind::VideoInput { name } => {
                ui.label("Input");
                ui.text_edit_singleline(name);
                ui.label(RichText::new("Capture devices are not included yet; a placeholder is shown.").small().color(theme().text_muted));
            }
            ElementKind::Web { url } => {
                ui.label("URL");
                ui.text_edit_singleline(url);
                ui.label(RichText::new("Web pages are not rendered in this version; a placeholder is shown.").small().color(theme().text_muted));
            }
            _ => {}
        }
        if el != orig {
            self.update_element(pres, i, "source", |e| *e = el);
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).font(ui::fonts::body_strong()).color(theme().text_primary));
}

pub(super) fn toggle_btn(ui: &mut egui::Ui, label: &str, on: bool, tip: &str) -> bool {
    let fill = if on { theme().accent_tint } else { theme().surface_hover };
    let mut text = RichText::new(label).strong();
    match label {
        "I" => text = text.italics(),
        "U" => text = text.underline(),
        "S" => text = text.strikethrough(),
        _ => {}
    }
    ui.add(egui::Button::new(text).fill(fill).min_size(vec2(26.0, 22.0))).on_hover_text(tip).clicked()
}

fn effect_combo(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, effect: &mut BuildEffect) {
    egui::ComboBox::from_id_salt(salt).selected_text(effect.label()).width(130.0).show_ui(ui, |ui| {
        for e in BuildEffect::ALL {
            ui.selectable_value(effect, e, e.label());
        }
    });
}
