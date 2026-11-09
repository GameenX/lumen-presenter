//! Song arrangements: the bar under the presentation header (toggled by the
//! arrangement icon). Top row: every group of the song ("Groups"). Bottom
//! row: the arrangement dropdown (Master, saved arrangements, New…, Manage…)
//! and the chips of the selected arrangement. Chips show an × on hover;
//! groups are added by dragging from the top row and can be re-ordered by
//! dragging; a yellow line shows where they will land.

use super::*;

const CHIP_H: f32 = 22.0;
const DROPDOWN_W: f32 = 150.0;

impl PresenterApp {
    pub(super) fn arrangement_bar(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let pid = pres.id;
        let full_w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(full_w, 64.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(bar, 0.0, theme().surface_chrome);
        widgets::bottom_edge(&p, bar);
        let active = pres.arrangement().cloned();
        let masters = pres.master_groups();

        // --- Row 1: Groups (drag sources) --------------------------------
        let row1_y = bar.min.y + 4.0;
        let groups_x = bar.min.x + DROPDOWN_W + 16.0;
        p.text(pos2(groups_x - 8.0, row1_y + CHIP_H * 0.5), Align2::RIGHT_CENTER, "Groups", ui::font_m(12.5), theme().text_muted);
        let mut x = groups_x;
        let mut append: Option<String> = None;
        for (g, col) in &masters {
            let w = chip_width(&p, g);
            let r = Rect::from_min_size(pos2(x, row1_y), vec2(w, CHIP_H));
            x += w + 6.0;
            if r.min.x > bar.max.x {
                break;
            }
            let resp = ui.interact(r, ui.scope_id().with(("arr_master", g.as_str())), Sense::click_and_drag());
            let dim = active.is_some() && !active.as_ref().is_some_and(|a| a.groups.contains(g));
            draw_chip(&p, r, g, col.to_color(), if dim { 0.35 } else { 1.0 }, resp.hovered());
            if resp.drag_started() {
                self.arr_drag = Some(ArrDrag::Master(g.clone()));
            }
            if resp.clicked() {
                append = Some(g.clone());
            }
            resp.on_hover_text("Drag into the arrangement below (or click to add at the end)");
        }

        // --- Row 2: dropdown + arrangement box ----------------------------
        let row2 = Rect::from_min_max(pos2(bar.min.x + 6.0, row1_y + CHIP_H + 8.0), pos2(bar.max.x - 6.0, bar.max.y - 4.0));
        let drop_rect = Rect::from_min_size(row2.min, vec2(DROPDOWN_W, row2.height()));
        let boxr = Rect::from_min_max(pos2(drop_rect.max.x + 8.0, row2.min.y), row2.max);
        p.rect(boxr, CornerRadius::same(RADIUS_SM as u8), theme().surface_inset, Stroke::new(1.0, theme().border_subtle), StrokeKind::Inside);

        let mut select: Option<Option<u64>> = None;
        let mut new_arr = false;
        let mut manage = false;
        let current_name = active.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "Master".into());
        ui.scope_builder(egui::UiBuilder::new().max_rect(drop_rect), |ui| {
            ui.spacing_mut().button_padding = vec2(6.0, 2.0);
            ui.menu_button(RichText::new(format!("{current_name:<18} ⏷")).size(13.0), |ui| {
                ui.set_min_width(190.0);
                let tick = |on: bool, name: &str| if on { format!("✔  {name}") } else { format!("     {name}") };
                if ui.button(tick(active.is_none(), "Master")).clicked() {
                    select = Some(None);
                    ui.close();
                }
                for a in &pres.arrangements {
                    if ui.button(tick(active.as_ref().is_some_and(|x| x.id == a.id), &a.name)).clicked() {
                        select = Some(Some(a.id));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("     New Arrangement…").clicked() {
                    new_arr = true;
                    ui.close();
                }
                if ui.button("     Manage Arrangements…").clicked() {
                    manage = true;
                    ui.close();
                }
            });
        });

        // Chips of the active arrangement.
        let mut chip_rects: Vec<Rect> = Vec::new();
        let mut remove: Option<usize> = None;
        match &active {
            None => {
                p.with_clip_rect(boxr).text(
                    boxr.left_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    "Master - Select an arrangement to customize presentation order",
                    ui::font_m(12.5),
                    theme().text_muted,
                );
            }
            Some(a) => {
                let mut x = boxr.min.x + 4.0;
                let y = boxr.center().y - CHIP_H * 0.5;
                for (i, g) in a.groups.iter().enumerate() {
                    let w = chip_width(&p, g) + 16.0;
                    let r = Rect::from_min_size(pos2(x, y), vec2(w, CHIP_H));
                    x += w + 6.0;
                    chip_rects.push(r);
                    let resp = ui.interact(r, ui.scope_id().with(("arr_chip", i)), Sense::click_and_drag());
                    let dragging_me = self.arr_drag == Some(ArrDrag::Chip(i));
                    draw_chip(&p.with_clip_rect(boxr), r, g, pres.group_color_of(g).to_color(), if dragging_me { 0.35 } else { 1.0 }, resp.hovered());
                    if resp.hovered() && self.arr_drag.is_none() {
                        // ⊗ remove button, only while hovering.
                        let c = pos2(r.max.x - 10.0, r.center().y);
                        p.circle_filled(c, 7.0, theme().text_secondary);
                        ui::icons::paint_weight(&p, Rect::from_center_size(c, vec2(10.0, 10.0)), Icon::X, 10.0, 3.0, theme().surface_chrome);
                        if resp.clicked() && ui.input(|i| i.pointer.interact_pos()).is_some_and(|q| q.distance(c) < 9.0) {
                            remove = Some(i);
                        }
                    }
                    if resp.drag_started() {
                        self.arr_drag = Some(ArrDrag::Chip(i));
                    }
                }
                if a.groups.is_empty() {
                    p.text(boxr.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, "Drag groups here", ui::font_m(12.5), theme().text_muted);
                }
            }
        }

        // --- Drag in progress: floating chip + insertion marker ----------
        let mut drop: Option<(ArrDrag, usize)> = None;
        if let Some(drag) = self.arr_drag.clone() {
            let pointer = ui.ctx().pointer_latest_pos();
            let insert_at = pointer.filter(|q| boxr.expand(10.0).contains(*q)).map(|q| chip_rects.iter().filter(|r| r.center().x < q.x).count());
            if let Some(idx) = insert_at {
                let x = match (chip_rects.get(idx), idx.checked_sub(1).and_then(|j| chip_rects.get(j))) {
                    (Some(r), _) => r.min.x - 3.0,
                    (None, Some(r)) => r.max.x + 3.0,
                    _ => boxr.min.x + 4.0,
                };
                p.line_segment([pos2(x, boxr.min.y + 3.0), pos2(x, boxr.max.y - 3.0)], Stroke::new(3.0, theme().accent));
            }
            if let Some(q) = pointer {
                let name = match &drag {
                    ArrDrag::Master(g) => g.clone(),
                    ArrDrag::Chip(i) => active.as_ref().and_then(|a| a.groups.get(*i).cloned()).unwrap_or_default(),
                };
                let fp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("arr_drag_chip")));
                let w = chip_width(&fp, &name);
                draw_chip(&fp, Rect::from_min_size(q + vec2(6.0, -CHIP_H * 0.5), vec2(w, CHIP_H)), &name, pres.group_color_of(&name).to_color(), 0.6, false);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                if let Some(idx) = insert_at {
                    drop = Some((drag, idx));
                }
                self.arr_drag = None;
            }
        }

        // --- Apply changes ------------------------------------------------
        if let Some(sel) = select {
            self.mutate("", |l| {
                if let Some(p) = l.presentation_mut(pid) {
                    p.active_arrangement = sel;
                }
            });
            self.live_pos = None;
        }
        if new_arr {
            self.new_arrangement(pid, Vec::new());
        }
        if manage {
            self.arr_manage = true;
        }
        if let Some(i) = remove {
            self.edit_arrangement(pid, |groups| {
                if i < groups.len() {
                    groups.remove(i);
                }
            });
        }
        if let Some(g) = append {
            if active.is_some() {
                self.edit_arrangement(pid, |groups| groups.push(g));
            }
        }
        if let Some((drag, idx)) = drop {
            match drag {
                ArrDrag::Master(g) => {
                    if active.is_some() {
                        self.edit_arrangement(pid, |groups| groups.insert(idx.min(groups.len()), g));
                    } else {
                        // Dropping on Master starts a new arrangement with that group.
                        self.new_arrangement(pid, vec![g]);
                    }
                }
                ArrDrag::Chip(from) => self.edit_arrangement(pid, |groups| {
                    if from < groups.len() {
                        let g = groups.remove(from);
                        let to = if idx > from { idx - 1 } else { idx };
                        groups.insert(to.min(groups.len()), g);
                    }
                }),
            }
        }
    }

    fn edit_arrangement(&mut self, pid: u64, f: impl FnOnce(&mut Vec<String>)) {
        self.mutate("", |l| {
            if let Some(p) = l.presentation_mut(pid) {
                let id = p.active_arrangement;
                if let Some(a) = p.arrangements.iter_mut().find(|a| Some(a.id) == id) {
                    f(&mut a.groups);
                }
            }
        });
        self.live_pos = None;
        self.update_next();
    }

    fn new_arrangement(&mut self, pid: u64, groups: Vec<String>) {
        let mut aid = 0;
        let mut name = String::new();
        self.mutate("", |l| {
            aid = l.new_id();
            if let Some(p) = l.presentation_mut(pid) {
                name = format!("Arrangement {}", p.arrangements.len() + 1);
                p.arrangements.push(Arrangement { id: aid, name: name.clone(), groups });
                p.active_arrangement = Some(aid);
            }
        });
        self.arr_rename = Some((pid, aid, name));
        self.live_pos = None;
    }

    /// "New Arrangement" name dialog and "Manage Arrangements" window.
    pub(super) fn arrangement_windows(&mut self, ctx: &egui::Context) {
        if let Some((pid, aid, mut name)) = self.arr_rename.take() {
            let mut keep = true;
            let mut save = false;
            egui::Window::new("Arrangement name").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(260.0));
                r.request_focus();
                ui.label(RichText::new("e.g. \"Chorus Only\" — then drag the groups you want into the bar.").small().color(theme().text_muted));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if save {
                let n = name.trim().to_owned();
                if !n.is_empty() {
                    self.mutate("", |l| {
                        if let Some(a) = l.presentation_mut(pid).and_then(|p| p.arrangements.iter_mut().find(|a| a.id == aid)) {
                            a.name = n;
                        }
                    });
                }
            } else if keep {
                self.arr_rename = Some((pid, aid, name));
            }
        }

        if !self.arr_manage {
            return;
        }
        let Some(pid) = self.sel_pres else {
            self.arr_manage = false;
            return;
        };
        let Some(pres) = self.lib.presentation(pid).cloned() else { return };
        let mut open = true;
        let mut list = pres.arrangements.clone();
        let mut active = pres.active_arrangement;
        egui::Window::new(format!("Arrangements — {}", pres.name)).open(&mut open).collapsible(false).resizable(true).default_width(460.0).show(ctx, |ui| {
            if list.is_empty() {
                ui.label("No arrangements yet. Use \"New Arrangement…\" in the arrangement menu.");
            }
            let mut delete = None;
            let mut duplicate = None;
            egui::Grid::new("arr_manage").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                for (i, a) in list.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(150.0));
                    ui.label(RichText::new(if a.groups.is_empty() { "(empty)".into() } else { a.groups.join(" · ") }).small().color(theme().text_muted));
                    if ui.small_button("Duplicate").clicked() {
                        duplicate = Some(i);
                    }
                    if ui.small_button("Delete").clicked() {
                        delete = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = duplicate {
                let mut copy = list[i].clone();
                copy.name.push_str(" copy");
                copy.id = 0; // assigned below
                list.insert(i + 1, copy);
            }
            if let Some(i) = delete {
                if active == Some(list[i].id) {
                    active = None;
                }
                list.remove(i);
            }
        });
        if list != pres.arrangements || active != pres.active_arrangement {
            self.mutate("arr_manage", |l| {
                for a in list.iter_mut().filter(|a| a.id == 0) {
                    a.id = l.new_id();
                }
                if let Some(p) = l.presentation_mut(pid) {
                    p.arrangements = list;
                    p.active_arrangement = active;
                }
            });
        }
        self.arr_manage = open;
    }
}

fn chip_width(p: &egui::Painter, text: &str) -> f32 {
    p.layout_no_wrap(text.to_owned(), ui::font_m(13.0), theme().text_primary).size().x + 20.0
}

fn draw_chip(p: &egui::Painter, r: Rect, text: &str, color: Color32, alpha: f32, hovered: bool) {
    // Same treatment as a slide's group bar: a wash of the group's own colour.
    let t = theme();
    let (wash, ink) = group_bar(color);
    let radius = CornerRadius::same(RADIUS_XS as u8);
    p.rect_filled(r, radius, t.surface_card.gamma_multiply(alpha));
    p.rect_filled(r, radius, wash.gamma_multiply(alpha));
    if hovered {
        p.rect_stroke(r, radius, Stroke::new(1.0, ink.gamma_multiply(0.6)), StrokeKind::Inside);
    }
    p.text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, text, ui::fonts::slide_label(), ink.gamma_multiply(alpha.max(0.6)));
}
