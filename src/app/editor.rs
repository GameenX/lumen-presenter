//! Presentation editor (Edit), laid out like the original: slide list and
//! Objects on the left, a ruled canvas in the middle with the "+" add menu,
//! and an inspector on the right (see `editor_inspector.rs`) whose tabs depend
//! on the selection.
//!
//! Delete removes the selected element; when the slide list has focus it
//! removes the slide. Every change goes through `mutate`, so Ctrl+Z works.

use super::*;
use egui::Pos2;

/// Slide elements the editor can focus.
pub(super) const OBJ_TEXT: u8 = 0;
pub(super) const OBJ_FOOTER: u8 = 1;
pub(super) const OBJ_BACKGROUND: u8 = 2;
/// Added elements: `OBJ_EXTRA + index`.
pub(super) const OBJ_EXTRA: u8 = 10;
pub(super) const OBJ_NONE: u8 = 255;


/// What the selection points at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    None,
    Main,
    Footer,
    Background,
    Extra(usize),
}

/// What a canvas drag is doing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DragOp {
    Move,
    /// Resize from a corner: 0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left.
    Resize(u8),
}

impl PresenterApp {
    pub(super) fn target(&self, pres: &Presentation) -> Target {
        let slide = pres.slides.get(self.sel_slide);
        match self.edit_obj {
            OBJ_TEXT => Target::Main,
            OBJ_FOOTER => Target::Footer,
            OBJ_BACKGROUND => Target::Background,
            o if (OBJ_EXTRA..OBJ_NONE).contains(&o) => {
                let i = (o - OBJ_EXTRA) as usize;
                if slide.is_some_and(|s| i < s.elements.len()) { Target::Extra(i) } else { Target::None }
            }
            _ => Target::None,
        }
    }

    pub(super) fn editor(&mut self, ui: &mut egui::Ui) {
        let Some(pid) = self.sel_pres else {
            ui.centered_and_justified(|ui| ui.label("Select a presentation in Show view, then come back to Edit."));
            return;
        };
        let Some(pres) = self.lib.presentation(pid).cloned() else { return };
        if !pres.slides.is_empty() {
            self.sel_slide = self.sel_slide.min(pres.slides.len() - 1);
        }
        egui::Panel::left("edit_slides")
            .default_size(200.0)
            .min_size(150.0)
            .max_size(420.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(theme().surface_chrome))
            .show(ui, |ui| self.edit_slide_list(ui, &pres));
        egui::Panel::right("edit_inspector")
            .default_size(300.0)
            .min_size(240.0)
            .max_size(560.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(theme().surface_chrome))
            .show(ui, |ui| {
                self.edit_inspector(ui, &pres);
                self.focus_pane(ui, ui.max_rect(), Pane::EditInspector);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme().surface_chrome))
            .show(ui, |ui| {
                self.edit_canvas(ui, &pres);
                self.focus_pane(ui, ui.max_rect(), Pane::EditCanvas);
            });
    }

    // -----------------------------------------------------------------
    // Left: slides + objects
    // -----------------------------------------------------------------

    fn edit_slide_list(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        ui.painter().with_clip_rect(head.shrink2(vec2(24.0, 0.0)).translate(vec2(-20.0, 0.0))).text(
            head.left_center() + vec2(6.0, 0.0),
            Align2::LEFT_CENTER,
            &pres.name,
            ui::font_m(13.0),
            theme().text_primary,
        );
        let plus = Rect::from_center_size(head.right_center() - vec2(12.0, 0.0), vec2(20.0, 20.0));
        let pr = ui.interact(plus, ui.scope_id().with("edit_add_slide"), Sense::click()).on_hover_text("New slide (Ctrl+Shift+N)");
        ui::icons::paint(ui.painter(), plus, Icon::Plus, 16.0, if pr.hovered() { theme().text_primary } else { theme().text_muted });
        if pr.clicked() {
            self.apply_slide_action(pid, SlideAction::Add);
        }
        // Slides above, Objects below — the divider between them can be dragged.
        let n_objects = self.slide_objects(pres, self.sel_slide).len().max(1) as f32;
        egui::Panel::bottom("edit_objects_pane")
            .resizable(true)
            .default_size((56.0 + n_objects * 30.0).clamp(150.0, 360.0))
            .min_size(60.0)
            .max_size((ui.available_height() - 80.0).max(80.0))
            .frame(egui::Frame::new().fill(theme().surface_chrome))
            .show(ui, |ui| {
                self.edit_objects(ui, pres);
                self.focus_pane(ui, ui.max_rect(), Pane::EditObjects);
            });
        let list_h = ui.available_height().max(60.0);
        let cx = self.paint_ctx();
        let mut select = None;
        let focus_ring = self.edit_focus_slides;
        let list_rect = egui::Frame::new().fill(theme().surface_chrome).show(ui, |ui| {
            ui.set_min_height(list_h);
            egui::ScrollArea::vertical().id_salt("edit_list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut prev = String::new();
                for (i, slide) in pres.slides.iter().enumerate() {
                    if slide.group != prev {
                        prev = slide.group.clone();
                        let (g, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                        ui.painter().rect_filled(g, 0.0, theme().surface_hover);
                        ui.painter().text(g.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, slide.group.to_uppercase(), ui::fonts::section_label(), theme().text_muted);
                    }
                    let w = ui.available_width();
                    let (row, r) = ui.allocate_exact_size(vec2(w, 100.0), Sense::click());
                    let sel = i == self.sel_slide;
                    if sel {
                        let fill = if focus_ring { theme().accent_tint } else { theme().surface_hover };
                        ui.painter().rect_filled(row, 0.0, fill);
                    } else if r.hovered() {
                        ui.painter().rect_filled(row, 0.0, theme().surface_hover);
                    }
                    let tw = (w - 24.0).min(140.0);
                    let thumb = Rect::from_min_size(row.min + vec2(12.0, 8.0), vec2(tw, tw * 9.0 / 16.0));
                    let bg = slide.background.clone().or_else(|| pres.background.clone()).unwrap_or(Background::Solid(Rgba::rgb(30, 30, 30)));
                    ui.painter().rect_filled(thumb, 0.0, Color32::from_rgb(30, 30, 30));
                    compositor::paint_gradient_mesh(ui.painter(), thumb, &bg, 1.0, cx.time);
                    if let Some(ls) = self.live_slide_of(pres, i) {
                        compositor::paint_slide(&ui.painter().with_clip_rect(thumb), thumb, &ls, 1.0, 1.0, Vec2::ZERO);
                    }
                    let border = if sel { Stroke::new(2.0, theme().accent) } else { Stroke::new(1.0, theme().border_subtle) };
                    ui.painter().rect_stroke(thumb, 0.0, border, StrokeKind::Outside);
                    ui.painter().text(pos2(row.min.x + 10.0, thumb.max.y + 10.0), Align2::LEFT_CENTER, format!("{}", i + 1), ui::fonts::slide_number(), theme().text_secondary);
                    if r.clicked() {
                        select = Some(i);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Duplicate").clicked() {
                            self.apply_slide_action(pid, SlideAction::Duplicate(i));
                        }
                        if ui.button("Move up").clicked() {
                            self.apply_slide_action(pid, SlideAction::Move(i, -1));
                        }
                        if ui.button("Move down").clicked() {
                            self.apply_slide_action(pid, SlideAction::Move(i, 1));
                        }
                        if ui.button("Delete").clicked() {
                            self.apply_slide_action(pid, SlideAction::Delete(i));
                        }
                    });
                }
            });
        }).response.rect;
        self.focus_pane(ui, Rect::from_min_max(head.min, pos2(head.max.x, list_rect.max.y)), Pane::EditSlides);
        if let Some(i) = select {
            // Clicking a slide gives the slide list focus: Delete now removes the slide.
            self.sel_slide = i;
            self.edit_focus_slides = true;
            self.edit_obj = OBJ_NONE;
        }

    }

    /// Objects pane (bottom of the editor's left column), resizable and scrollable.
    fn edit_objects(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let (oh, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        ui.painter().line_segment([oh.left_top(), oh.right_top()], Stroke::new(1.0, theme().border_subtle));
        ui.painter().text(oh.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "OBJECTS", ui::fonts::section_label(), theme().text_muted);
        let objects = self.slide_objects(pres, self.sel_slide);
        if objects.is_empty() {
            ui.label(RichText::new("  (empty slide — use + on the canvas)").small().color(theme().text_muted));
        }
        let mut arrange: Option<(usize, i32)> = None;
        let mut dup: Option<usize> = None;
        let mut del = false;
        let mut renamed: Option<(u64, String)> = None;
        let over_objects = ui.ui_contains_pointer();
        egui::ScrollArea::vertical().id_salt("objects_list").auto_shrink([false, false]).show(ui, |ui| {
            for (kind, icon, name) in objects {
                // Elements (not the text/footer/background rows) can be renamed in place.
                let el_id = (kind >= OBJ_EXTRA && kind != OBJ_NONE)
                    .then(|| pres.slides.get(self.sel_slide).and_then(|s| s.elements.get((kind - OBJ_EXTRA) as usize)).map(|e| e.id))
                    .flatten();
                if let Some(eid) = el_id.filter(|&eid| self.rename.editing(rename::OBJECT, eid)) {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                    ui.painter().rect_filled(r, 0.0, theme().accent_tint);
                    let pc = ui.painter().with_clip_rect(r);
                    ui::icons::paint(&pc, Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)), glyph_icon(icon), 16.0, theme().text_muted);
                    let box_rect = Rect::from_min_max(pos2(r.min.x + 28.0, r.min.y + 1.0), pos2(r.max.x - 4.0, r.max.y - 1.0));
                    if let Some(n) = self.rename.edit_box(ui, box_rect, rename::OBJECT, eid, ui::font_m(13.0)) {
                        renamed = Some((eid, n));
                    }
                    continue;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                if self.edit_obj == kind && !self.edit_focus_slides {
                    ui.painter().rect_filled(r, 0.0, theme().accent_tint);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, theme().surface_hover);
                }
                let pc = ui.painter().with_clip_rect(r);
                if kind == OBJ_BACKGROUND {
                    let sw = Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(16.0, 12.0));
                    pc.rect_filled(sw, 1.0, Color32::from_gray(225));
                    pc.rect_filled(Rect::from_min_size(sw.min, sw.size() * 0.5), 0.0, Color32::from_gray(150));
                    pc.rect_filled(Rect::from_min_size(sw.center(), sw.size() * 0.5), 0.0, Color32::from_gray(150));
                } else {
                    ui::icons::paint(&pc, Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)), glyph_icon(icon), 16.0, theme().text_muted);
                }
                pc.text(r.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, &name, ui::font_m(13.0), theme().text_primary);
                let resp = resp.on_hover_text("Select, then press Delete to remove it");
                if resp.clicked() {
                    let was_selected = self.edit_obj == kind && !self.edit_focus_slides;
                    self.edit_obj = kind;
                    self.edit_focus_slides = false;
                    match el_id {
                        Some(eid) => self.rename.row_clicked(ui, rename::OBJECT, eid, &name, was_selected),
                        None => self.rename.row_double_clicked(),
                    }
                }
                if resp.double_clicked() {
                    self.rename.row_double_clicked();
                }
                if let Some(eid) = el_id {
                    if over_objects && self.edit_obj == kind && !self.edit_focus_slides {
                        self.rename.f2(ui, rename::OBJECT, eid, &name);
                    }
                    let i = (kind - OBJ_EXTRA) as usize;
                    resp.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            self.rename.start(rename::OBJECT, eid, &name);
                            ui.close();
                        }
                        if ui.button("Bring Forward").clicked() {
                            arrange = Some((i, -1));
                        }
                        if ui.button("Send Backward").clicked() {
                            arrange = Some((i, 1));
                        }
                        if ui.button("Duplicate").clicked() {
                            dup = Some(i);
                        }
                        if ui.button("Delete").clicked() {
                            self.edit_obj = kind;
                            del = true;
                        }
                    });
                }
            }
        });
        self.rename.tick(ui.ctx());
        let idx = self.sel_slide;
        if let Some((eid, name)) = renamed {
            self.mutate("", |l| {
                if let Some(e) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)).and_then(|s| s.elements.iter_mut().find(|e| e.id == eid)) {
                    e.name = name;
                }
            });
        }
        if let Some((i, d)) = arrange {
            let mut new_sel = None;
            self.mutate("", |l| {
                if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                    let j = i as i32 + d;
                    if j >= 0 && (j as usize) < s.elements.len() {
                        s.elements.swap(i, j as usize);
                        new_sel = Some(j as usize);
                    }
                }
            });
            if let Some(j) = new_sel {
                self.edit_obj = OBJ_EXTRA + j as u8;
            }
        }
        if let Some(i) = dup {
            self.duplicate_element(pid, idx, i);
        }
        if del {
            self.delete_selected_element();
        }
        }

    /// Elements of a slide, front first: (kind, icon, label) like the original's Objects pane.
    pub(super) fn slide_objects(&self, pres: &Presentation, idx: usize) -> Vec<(u8, &'static str, String)> {
        let Some(slide) = pres.slides.get(idx) else { return Vec::new() };
        let mut out = Vec::new();
        let short = |t: &str| {
            let line = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            if line.chars().count() > 22 { format!("{}…", line.chars().take(21).collect::<String>()) } else { line.to_owned() }
        };
        if !slide.text.trim().is_empty() {
            out.push((OBJ_TEXT, "T", short(&slide.text)));
        }
        if !slide.footer.trim().is_empty() {
            out.push((OBJ_FOOTER, "T", short(&slide.footer)));
        }
        for (i, el) in slide.elements.iter().enumerate().take((OBJ_NONE - OBJ_EXTRA) as usize) {
            // A text box shows its text until it is given a name of its own.
            let unnamed = el.name.trim_end_matches(" copy") == "Text";
            let label = if matches!(el.kind, ElementKind::Text) && unnamed && !el.text.trim().is_empty() { short(&el.text) } else { el.name.clone() };
            out.push((OBJ_EXTRA + i as u8, el.kind.icon(), label));
        }
        let bg = slide.background.as_ref().or(pres.background.as_ref());
        if let Some(bg) = bg.filter(|b| !b.is_clear()) {
            let name = self
                .lib
                .media
                .iter()
                .find(|m| &m.background == bg)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| bg.kind_label().to_owned());
            let name = match bg {
                Background::Video { path } => std::path::Path::new(path).file_name().and_then(|f| f.to_str()).unwrap_or(&name).to_owned(),
                _ => name,
            };
            out.push((OBJ_BACKGROUND, "▦", name));
        }
        out
    }

    /// Delete the selected element of the current slide (Delete key in the editor).
    pub(super) fn delete_selected_element(&mut self) {
        let Some(pid) = self.sel_pres else { return };
        let Some(pres) = self.lib.presentation(pid).cloned() else { return };
        let idx = self.sel_slide;
        let exists = self.slide_objects(&pres, idx).iter().any(|(k, _, _)| *k == self.edit_obj);
        if !exists {
            self.notify("Select an element first, or click the slide in the list to delete the slide");
            return;
        }
        let kind = self.edit_obj;
        let what = match kind {
            OBJ_TEXT => "text".to_owned(),
            OBJ_FOOTER => "footer".to_owned(),
            OBJ_BACKGROUND => "background".to_owned(),
            k => pres.slides.get(idx).and_then(|s| s.elements.get((k - OBJ_EXTRA) as usize)).map(|e| e.name.clone()).unwrap_or_default(),
        };
        self.mutate("", |l| {
            if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                match kind {
                    OBJ_TEXT => s.text.clear(),
                    OBJ_FOOTER => s.footer.clear(),
                    // Hides the presentation's background on this slide too.
                    OBJ_BACKGROUND => s.background = Some(Background::NONE),
                    k => {
                        let i = (k - OBJ_EXTRA) as usize;
                        if i < s.elements.len() {
                            s.elements.remove(i);
                        }
                    }
                }
            }
        });
        self.edit_obj = OBJ_NONE;
        self.notify(format!("Deleted \"{what}\" — Ctrl+Z to undo"));
    }

    pub(super) fn duplicate_element(&mut self, pid: u64, idx: usize, i: usize) {
        let mut ok = false;
        self.mutate("", |l| {
            let id = l.new_id();
            if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                if let Some(mut e) = s.elements.get(i).cloned() {
                    e.id = id;
                    e.name.push_str(" copy");
                    e.style.box_rect[0] += 0.02;
                    e.style.box_rect[1] += 0.02;
                    s.elements.insert(0, e);
                    ok = true;
                }
            }
        });
        if ok {
            self.edit_obj = OBJ_EXTRA;
        }
    }

    pub(super) fn add_element(&mut self, pid: u64, mut el: Element) {
        let idx = self.sel_slide;
        let mut ok = false;
        self.mutate("", |l| {
            el.id = l.new_id();
            if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                s.elements.insert(0, el);
                ok = true;
            }
        });
        if ok {
            self.edit_obj = OBJ_EXTRA;
            self.edit_focus_slides = false;
            self.edit_tab = 0;
        } else {
            self.notify("Add a slide first");
        }
    }

    // -----------------------------------------------------------------
    // Centre: ruled canvas
    // -----------------------------------------------------------------

    fn edit_canvas(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let full = ui.available_rect_before_wrap();
        let status_h = 22.0;
        let notes_h = if self.notes_open { 90.0 } else { 0.0 };
        let ruler = 18.0;
        let area = Rect::from_min_max(full.min + vec2(ruler, ruler), pos2(full.max.x, full.max.y - status_h - notes_h));
        let (cw, ch) = (pres.size[0].max(1) as f32, pres.size[1].max(1) as f32);
        let fit = ((area.width() - 80.0) / cw).min((area.height() - 80.0) / ch).max(0.02);
        let zoom = if self.edit_zoom <= 0.0 { fit } else { self.edit_zoom };
        let canvas = Rect::from_center_size(area.center(), vec2(cw * zoom, ch * zoom));
        let p = ui.painter().clone();
        let target = self.target(pres);

        // Backdrop + canvas
        p.rect_filled(area, 0.0, theme().surface_app);
        let pa = p.with_clip_rect(area);
        let slide = pres.slides.get(self.sel_slide);
        let bg = slide.and_then(|s| s.background.clone()).or_else(|| pres.background.clone()).filter(|b| !b.is_clear());
        pa.rect_filled(canvas, 0.0, Color32::from_rgb(34, 34, 34));
        let cx = self.paint_ctx();
        if let Some(bg) = &bg {
            compositor::paint_background(&pa.with_clip_rect(canvas.intersect(area)), canvas, bg, 1.0, cx, true);
        }
        if let Some(mut ls) = self.live_slide_of(pres, self.sel_slide) {
            // "Preview" on the Build tab replays the Build In here.
            ls.shown_at = self.build_preview.filter(|t| t.elapsed().as_secs_f32() < 8.0);
            compositor::paint_slide(&pa.with_clip_rect(canvas.intersect(area)), canvas, &ls, 1.0, 1.0, Vec2::ZERO);
        }
        if self.edit_grid {
            let step = 100.0 * zoom;
            let mut x = canvas.min.x + step;
            while x < canvas.max.x {
                pa.line_segment([pos2(x, canvas.min.y), pos2(x, canvas.max.y)], Stroke::new(1.0, Color32::from_white_alpha(30)));
                x += step;
            }
            let mut y = canvas.min.y + step;
            while y < canvas.max.y {
                pa.line_segment([pos2(canvas.min.x, y), pos2(canvas.max.x, y)], Stroke::new(1.0, Color32::from_white_alpha(30)));
                y += step;
            }
        }

        // Element boxes for hit testing.
        let eff_style = slide.and_then(|s| s.style.clone()).unwrap_or_else(|| pres.style.clone());
        let main_box = compositor::text_box(canvas, &eff_style);
        let margin = canvas.width() * 0.05;
        let footer_box = Rect::from_min_max(pos2(canvas.min.x + margin, canvas.max.y - canvas.height() * 0.11), canvas.max - vec2(margin, canvas.height() * 0.01));
        let present: Vec<u8> = self.slide_objects(pres, self.sel_slide).iter().map(|(k, _, _)| *k).collect();
        let extra_boxes: Vec<Rect> = slide.map(|s| s.elements.iter().map(|e| compositor::element_rect(canvas, &e.style)).collect()).unwrap_or_default();
        let sel_box = match target {
            Target::Main => Some(main_box),
            Target::Footer if present.contains(&OBJ_FOOTER) => Some(footer_box),
            Target::Background if present.contains(&OBJ_BACKGROUND) => Some(canvas),
            Target::Extra(i) => extra_boxes.get(i).copied(),
            _ => None,
        };
        let movable = matches!(target, Target::Main | Target::Extra(_));
        let handle_rects: Vec<Rect> = match (sel_box, movable) {
            (Some(b), true) => [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom()].iter().map(|c| Rect::from_center_size(*c, vec2(10.0, 10.0))).collect(),
            _ => Vec::new(),
        };
        if let Some(b) = sel_box {
            dashed_rect(&pa, b, theme().accent);
            for h in &handle_rects {
                pa.rect_filled(*h, 1.0, Color32::WHITE);
                pa.rect_stroke(*h, 1.0, Stroke::new(1.0, theme().on_accent), StrokeKind::Inside);
            }
        }

        // Interaction
        let resp = ui.interact(area, ui.scope_id().with("edit_canvas"), Sense::click_and_drag());
        let hit_test = |pos: Pos2| -> u8 {
            if main_box.contains(pos) && present.contains(&OBJ_TEXT) {
                return OBJ_TEXT;
            }
            if footer_box.contains(pos) && present.contains(&OBJ_FOOTER) {
                return OBJ_FOOTER;
            }
            for (i, b) in extra_boxes.iter().enumerate() {
                if b.contains(pos) {
                    return OBJ_EXTRA + i as u8;
                }
            }
            if canvas.contains(pos) && present.contains(&OBJ_BACKGROUND) {
                return OBJ_BACKGROUND;
            }
            if main_box.contains(pos) {
                // Empty text box: still selectable so text can be typed.
                return OBJ_TEXT;
            }
            OBJ_NONE
        };
        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.edit_focus_slides = false;
                self.edit_dragop = if let Some(c) = handle_rects.iter().position(|h| h.expand(3.0).contains(pos)) {
                    Some(DragOp::Resize(c as u8))
                } else {
                    let hit = hit_test(pos);
                    if hit == OBJ_TEXT || (hit >= OBJ_EXTRA && hit != OBJ_NONE) {
                        self.edit_obj = hit;
                        Some(DragOp::Move)
                    } else {
                        None
                    }
                };
            }
        }
        if let (Some(op), true) = (self.edit_dragop, resp.dragged()) {
            let d = resp.drag_delta();
            if d != Vec2::ZERO {
                let (dx, dy) = (d.x / canvas.width(), d.y / canvas.height());
                let t = self.target(pres);
                self.update_target_style(pres, t, "drag", |st| {
                    let r = &mut st.box_rect;
                    match op {
                        DragOp::Move => {
                            r[0] = (r[0] + dx).clamp(-1.0, 1.5);
                            r[1] = (r[1] + dy).clamp(-1.0, 1.5);
                        }
                        DragOp::Resize(c) => {
                            let (mut x0, mut y0, mut x1, mut y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
                            match c {
                                0 => {
                                    x0 += dx;
                                    y0 += dy;
                                }
                                1 => {
                                    x1 += dx;
                                    y0 += dy;
                                }
                                2 => {
                                    x1 += dx;
                                    y1 += dy;
                                }
                                _ => {
                                    x0 += dx;
                                    y1 += dy;
                                }
                            }
                            if x1 - x0 >= 0.01 && y1 - y0 >= 0.01 {
                                *r = [x0, y0, x1 - x0, y1 - y0];
                            }
                        }
                    }
                });
            }
        }
        if resp.drag_stopped() {
            self.edit_dragop = None;
        }
        if resp.clicked() || resp.double_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.edit_obj = hit_test(pos);
                self.edit_focus_slides = false;
            }
        }
        if resp.double_clicked() {
            let editable_text = match self.target(pres) {
                Target::Main | Target::Footer => true,
                Target::Extra(i) => slide.is_some_and(|s| matches!(s.elements[i].kind, ElementKind::Text | ElementKind::Shape { .. })),
                _ => false,
            };
            if editable_text {
                self.edit_tab = 1;
                self.edit_focus_text = true;
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| if i.modifiers.command { i.smooth_scroll_delta.y } else { 0.0 });
            if scroll != 0.0 {
                self.edit_zoom = (zoom * (1.0 + scroll * 0.002)).clamp(0.05, 4.0);
            }
        }

        // "+" add menu (Text, Shape ▸, Media, Video Input, Web)
        let add = Rect::from_center_size(area.min + vec2(24.0, 24.0), vec2(32.0, 32.0));
        let ar = ui.interact(add, ui.scope_id().with("edit_plus"), Sense::click()).on_hover_text("Add an element");
        p.circle_filled(add.center(), 15.0, if ar.hovered() || self.add_menu_open { theme().accent_tint } else { theme().surface_hover });
        p.circle_stroke(add.center(), 15.0, Stroke::new(1.5, theme().border_strong));
        ui::icons::paint(&p, add, Icon::Plus, 18.0, if self.add_menu_open { theme().accent_text } else { theme().text_primary });
        if ar.clicked() {
            self.add_menu_open = !self.add_menu_open;
            self.add_menu_shapes = false;
        }
        if self.add_menu_open {
            self.add_menu(ui.ctx(), pid, add);
        }

        // Rulers
        let top = Rect::from_min_max(pos2(full.min.x + ruler, full.min.y), pos2(full.max.x, full.min.y + ruler));
        let left = Rect::from_min_max(pos2(full.min.x, full.min.y + ruler), pos2(full.min.x + ruler, area.max.y));
        p.rect_filled(Rect::from_min_size(full.min, vec2(ruler, ruler)), 0.0, theme().surface_chrome);
        draw_ruler(&p, top, canvas.min.x, zoom, true);
        draw_ruler(&p, left, canvas.min.y, zoom, false);

        // Notes editor
        if self.notes_open {
            let notes_rect = Rect::from_min_max(pos2(full.min.x, area.max.y), pos2(full.max.x, area.max.y + notes_h));
            let mut notes = slide.map(|s| s.notes.clone()).unwrap_or_default();
            let mut changed = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(notes_rect.shrink(6.0)), |ui| {
                ui.label(RichText::new("Slide Notes (shown on the stage display)").size(12.0).color(theme().text_muted));
                changed = ui.add(egui::TextEdit::multiline(&mut notes).desired_rows(3).desired_width(f32::INFINITY)).changed();
            });
            if changed {
                let idx = self.sel_slide;
                let key = format!("notes{}", slide.map(|s| s.id).unwrap_or(0));
                self.mutate(&key, |l| {
                    if let Some(s) = l.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                        s.notes = notes;
                    }
                });
            }
        }

        // Status bar: selected element geometry + zoom.
        let status = Rect::from_min_max(pos2(full.min.x, full.max.y - status_h), full.max);
        p.rect_filled(status, 0.0, theme().surface_chrome);
        widgets::top_edge(&p, status);
        let to_canvas = |v: f32| (v / zoom).round() as i32;
        let geo = match sel_box {
            Some(b) => format!(
                "X: {}    Y: {}    W: {}    H: {}",
                to_canvas(b.min.x - canvas.min.x),
                to_canvas(b.min.y - canvas.min.y),
                to_canvas(b.width()),
                to_canvas(b.height())
            ),
            None => "X: ----    Y: ----    W: ----    H: ----".to_owned(),
        };
        p.text(status.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, geo, ui::fonts::caption(), theme().text_muted);
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(status.max.x - 300.0, status.min.y), status.max)), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::icon_button(ui, Icon::Grid, "Show grid", self.edit_grid, 24.0).clicked() {
                    self.edit_grid = !self.edit_grid;
                }
                if ui.add(egui::Button::new(RichText::new("Fit").color(theme().text_secondary)).frame(false)).on_hover_text("Zoom to fit").clicked() {
                    self.edit_zoom = 0.0;
                }
                let mut z = zoom * 100.0;
                if ui.add(egui::Slider::new(&mut z, 5.0..=400.0).show_value(false)).changed() {
                    self.edit_zoom = z / 100.0;
                }
                widgets::tabular_label(ui, &format!("{:.0}%", zoom * 100.0), ui::fonts::caption(), theme().text_secondary);
            });
        });
        ui.allocate_rect(full, Sense::hover());
    }

    /// The "+" menu, like the original: Text, Shape ▸ (shape list), Media, Video Input, Web.
    fn add_menu(&mut self, ctx: &egui::Context, pid: u64, anchor: Rect) {
        let mut pick: Option<Element> = None;
        let mut pick_media = false;
        let area = egui::Area::new(egui::Id::new("edit_add_menu")).order(egui::Order::Foreground).fixed_pos(anchor.left_bottom() + vec2(4.0, -6.0)).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                add_menu_frame().show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(130.0);
                        for (i, (icon, label)) in [("T", "Text"), ("■", "Shape"), ("▣", "Media"), ("◉", "Video Input"), ("🌐", "Web")].iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(vec2(130.0, 24.0), Sense::click());
                            if resp.hovered() || (i == 1 && self.add_menu_shapes) {
                                ui.painter().rect_filled(r, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                            }
                            ui::icons::paint(ui.painter(), Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0)), glyph_icon(icon), 16.0, theme().text_secondary);
                            ui.painter().text(r.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, *label, ui::font_m(14.0), theme().text_primary);
                            if i == 1 {
                                ui::icons::paint(ui.painter(), Rect::from_center_size(r.right_center() - vec2(12.0, 0.0), vec2(14.0, 14.0)), Icon::ChevR, 14.0, theme().text_muted);
                            }
                            if resp.hovered() {
                                self.add_menu_shapes = i == 1;
                            }
                            if resp.clicked() {
                                match i {
                                    0 => pick = Some(Element { name: "Text".into(), text: "Text".into(), ..Default::default() }),
                                    1 => self.add_menu_shapes = true,
                                    2 => pick_media = true,
                                    3 => {
                                        pick = Some(Element {
                                            name: "Video Input".into(),
                                            kind: ElementKind::VideoInput { name: "Camera 1".into() },
                                            style: TextStyle { box_rect: [0.2, 0.15, 0.6, 0.6], ..TextStyle::default() },
                                            ..Default::default()
                                        })
                                    }
                                    _ => {
                                        pick = Some(Element {
                                            name: "Web".into(),
                                            kind: ElementKind::Web { url: "https://".into() },
                                            style: TextStyle { box_rect: [0.15, 0.12, 0.7, 0.7], ..TextStyle::default() },
                                            ..Default::default()
                                        })
                                    }
                                }
                            }
                        }
                    });
                });
                if self.add_menu_shapes {
                    add_menu_frame().show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            for shape in ShapeKind::ALL {
                                let (r, resp) = ui.allocate_exact_size(vec2(150.0, 22.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                                }
                                // The real shape outline as its icon.
                                let ic = Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(14.0, 14.0));
                                draw_icon_shape(ui.painter(), &compositor::shape_points(shape, 5, ic, 3.0));
                                ui.painter().text(r.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, shape.label(), ui::font_m(13.5), theme().text_primary);
                                if resp.clicked() {
                                    pick = Some(Element {
                                        name: shape.label().into(),
                                        kind: ElementKind::Shape { shape, sides: 5 },
                                        style: TextStyle {
                                            box_rect: [0.375, 0.3, 0.25, 0.4],
                                            box_fill: Some(Rgba::rgb(235, 235, 235)),
                                            color: Rgba::rgb(20, 20, 20),
                                            shadow: false,
                                            size: 56.0,
                                            ..TextStyle::default()
                                        },
                                        ..Default::default()
                                    });
                                }
                            }
                            // "Custom" (freehand path) is not part of this version.
                            let (r, _) = ui.allocate_exact_size(vec2(150.0, 22.0), Sense::hover());
                            ui.painter().text(r.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, "Custom", ui::font_m(13.5), theme().text_muted);
                        });
                    });
                }
            });
        });
        if pick_media {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Images and video", &["png", "jpg", "jpeg", "gif", "bmp", "webp", "mp4", "mov", "mkv", "webm", "avi", "m4v"])
                .pick_file()
            {
                let name = path.file_name().and_then(|f| f.to_str()).unwrap_or("Media").to_owned();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                let p = path.display().to_string();
                let source = if ["mp4", "mov", "mkv", "webm", "avi", "m4v"].contains(&ext.as_str()) { MediaSource::Video(p) } else { MediaSource::Image(p) };
                pick = Some(Element {
                    name,
                    kind: ElementKind::Media { source },
                    style: TextStyle { box_rect: [0.2, 0.15, 0.6, 0.6], ..TextStyle::default() },
                    ..Default::default()
                });
            }
        }
        if let Some(el) = pick {
            self.add_element(pid, el);
            self.add_menu_open = false;
            self.add_menu_shapes = false;
        } else if pick_media {
            self.add_menu_open = false;
        } else if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() {
            let on_plus = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|q| anchor.contains(q));
            if !on_plus {
                self.add_menu_open = false;
                self.add_menu_shapes = false;
            }
        }
    }
}

fn add_menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme().surface_raised)
        .stroke(Stroke::new(1.0, over(theme().surface_raised, theme().border_strong)))
        .inner_margin(egui::Margin::same(3))
        .shadow(widgets::popup_shadow())
}

fn draw_icon_shape(p: &egui::Painter, pts: &[Pos2]) {
    if pts.len() < 3 {
        return;
    }
    let c = pts.iter().fold(Vec2::ZERO, |a, q| a + q.to_vec2()) / pts.len() as f32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c.to_pos2(), theme().text_secondary);
    for q in pts {
        mesh.colored_vertex(*q, theme().text_secondary);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn draw_ruler(p: &egui::Painter, rect: Rect, origin: f32, zoom: f32, horizontal: bool) {
    p.rect_filled(rect, 0.0, theme().surface_chrome);
    let pr = p.with_clip_rect(rect);
    // Choose a label step that keeps labels ~70 px apart.
    let steps = [10.0, 25.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
    let major = steps.iter().copied().find(|s| s * zoom >= 70.0).unwrap_or(1000.0);
    let minor = major / 10.0;
    let (start, end) = if horizontal { (rect.min.x, rect.max.x) } else { (rect.min.y, rect.max.y) };
    let first = ((start - origin) / zoom / minor).floor() as i64;
    let last = ((end - origin) / zoom / minor).ceil() as i64;
    for i in first..=last {
        let v = i as f32 * minor;
        let pos = origin + v * zoom;
        let is_major = (v / major).fract().abs() < 1e-3;
        let len = if is_major { rect.height().min(rect.width()) * 0.9 } else { 4.0 };
        let col = theme().text_disabled;
        if horizontal {
            pr.line_segment([pos2(pos, rect.max.y - len), pos2(pos, rect.max.y)], Stroke::new(1.0, col));
            if is_major {
                pr.text(pos2(pos + 2.0, rect.min.y + 1.0), Align2::LEFT_TOP, format!("{}", v as i64), ui::font_m(10.0), theme().text_muted);
            }
        } else {
            pr.line_segment([pos2(rect.max.x - len, pos), pos2(rect.max.x, pos)], Stroke::new(1.0, col));
            if is_major {
                let g = pr.layout_no_wrap(format!("{}", v as i64), ui::font_m(10.0), theme().text_muted);
                pr.add(egui::epaint::TextShape::new(pos2(rect.min.x + 1.0, pos - 2.0), g, theme().text_muted).with_angle(-std::f32::consts::FRAC_PI_2));
            }
        }
    }
}

fn dashed_rect(p: &egui::Painter, r: Rect, color: Color32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.5, color), 6.0, 4.0));
}

/// The painted icon for an element kind's marker (see `ElementKind::icon`).
fn glyph_icon(marker: &str) -> Icon {
    match marker {
        "T" => Icon::Text,
        "■" => Icon::Square,
        "◉" => Icon::Camera,
        "🌐" => Icon::Globe,
        _ => Icon::Media,
    }
}
