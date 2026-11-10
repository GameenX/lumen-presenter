//! Theme menu (Theme toolbar button), laid out like the original: themes on
//! the left; hovering one shows its styled slides with Edit… and Delete Theme;
//! "New Theme…" at the bottom. Clicking a theme slide applies its look to the
//! selected presentation.

use super::*;

impl PresenterApp {
    pub(super) fn theme_menu(&mut self, ctx: &egui::Context) {
        if !self.theme_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.theme_open = false;
            return;
        }
        let themes = self.lib.themes.clone();
        if self.theme_hover.is_none_or(|id| !themes.iter().any(|t| t.id == id)) {
            self.theme_hover = themes.first().map(|t| t.id);
        }
        let cx = self.paint_ctx();
        let mut action: Option<ThemeAction> = None;
        let pos = pos2(self.theme_anchor.x, self.theme_anchor.y);
        let area = egui::Area::new(egui::Id::new("theme_menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // Left: list of themes.
                menu_frame().show(ui, |ui| ui.vertical(|ui| {
                    ui.set_width(170.0);
                    for t in &themes {
                        let hovered = self.theme_hover == Some(t.id);
                        let (rect, r) = ui.allocate_exact_size(vec2(170.0, 24.0), Sense::click());
                        if hovered {
                            ui.painter().rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                        }
                        ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, &t.name, ui::font_m(14.0), theme().text_primary);
                        ui::icons::paint(ui.painter(), Rect::from_center_size(rect.right_center() - vec2(12.0, 0.0), vec2(14.0, 14.0)), Icon::ChevR, 14.0, theme().text_muted);
                        if r.hovered() || r.clicked() {
                            self.theme_hover = Some(t.id);
                        }
                    }
                    ui.add_space(2.0);
                    ui.separator();
                    let (rect, r) = ui.allocate_exact_size(vec2(170.0, 24.0), Sense::click());
                    if r.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                    }
                    ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "New Theme…", ui::font_m(14.0), theme().text_primary);
                    if r.clicked() {
                        action = Some(ThemeAction::New);
                    }
                }));
                // Right: slides of the hovered theme.
                if let Some(t) = themes.iter().find(|t| Some(t.id) == self.theme_hover) {
                    menu_frame().show(ui, |ui| ui.vertical(|ui| {
                        ui.set_width(230.0);
                        egui::ScrollArea::vertical().id_salt("theme_slides").max_height(430.0).show(ui, |ui| {
                            for (i, s) in t.slides.iter().enumerate() {
                                let (rect, r) = ui.allocate_exact_size(vec2(230.0, 66.0), Sense::click());
                                if r.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                                }
                                let thumb = Rect::from_min_size(rect.min + vec2(8.0, 5.0), vec2(100.0, 56.0));
                                paint_theme_thumb(ui.painter(), thumb, t, i, cx);
                                ui.painter().text(rect.left_center() + vec2(118.0, 0.0), Align2::LEFT_CENTER, &s.group, ui::font_m(14.0), theme().text_primary);
                                if r.clicked() {
                                    action = Some(ThemeAction::Apply(ThemeRef { theme: t.id, slide: s.id }));
                                }
                            }
                        });
                        ui.separator();
                        if menu_item(ui, "Edit…") {
                            action = Some(ThemeAction::Edit(t.id));
                        }
                        if menu_item(ui, "Delete Theme") {
                            action = Some(ThemeAction::Delete(t.id));
                        }
                    }));
                }
            });
        });
        if let Some(a) = action {
            self.apply_theme_action(a);
            self.theme_open = false;
        } else if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() {
            let on_button = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| self.theme_button.contains(p));
            if !on_button {
                self.theme_open = false;
            }
        }
    }

    pub(super) fn apply_theme_action(&mut self, a: ThemeAction) {
        match a {
            ThemeAction::Apply(r) => {
                let Some(pid) = self.sel_pres.filter(|id| self.lib.presentations.iter().any(|p| p.id == *id)) else {
                    self.notify("Select a presentation first, then pick a theme");
                    return;
                };
                let Some((style, bg)) = self.lib.theme_look(r) else { return };
                let extra: Vec<TextStyle> = self.lib.theme_text_styles(r).into_iter().skip(1).collect();
                let name = self.lib.theme_slide(r).map(|(t, s)| format!("{} · {}", t.name, s.group)).unwrap_or_default();
                self.mutate("", |l| {
                    if let Some(p) = l.presentation_mut(pid) {
                        p.style = style;
                        p.background = bg;
                        p.theme = Some(r);
                        // Theme looks apply to every slide.
                        for s in &mut p.slides {
                            s.style = None;
                            // Second, third… text boxes take the theme's next text styles.
                            apply_extra_text_styles(&mut s.elements, &extra);
                        }
                    }
                });
                self.notify(format!("Theme \"{name}\" applied"));
            }
            ThemeAction::Edit(id) => {
                self.sel_pres = Some(id);
                self.sel_slide = 0;
                self.edit_tab = 2;
                self.mode = Mode::Edit;
            }
            ThemeAction::Delete(id) => {
                let name = self.lib.themes.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default();
                self.mutate("", |l| l.themes.retain(|t| t.id != id));
                if self.sel_pres == Some(id) {
                    self.sel_pres = self.lib.presentations.first().map(|p| p.id);
                }
                self.notify(format!("Deleted theme \"{name}\" — Ctrl+Z to undo"));
            }
            ThemeAction::New => {
                let mut nid = 0;
                self.mutate("", |l| {
                    nid = l.new_id();
                    let n = l.themes.len() + 1;
                    let mut s = l.new_slide("Sample text", "Default");
                    s.style = Some(TextStyle::default());
                    l.themes.push(Presentation {
                        id: nid,
                        name: format!("Theme {n}"),
                        kind: PresentationKind::Theme,
                        background: Some(Background::Solid(Rgba::rgb(0, 0, 0))),
                        slides: vec![s],
                        ..Default::default()
                    });
                });
                self.apply_theme_action(ThemeAction::Edit(nid));
            }
        }
    }

    /// Menu of every theme slide (used by the Looks window's Mask / Presentation buttons).
    pub(super) fn theme_picker_menu(&self, ui: &mut egui::Ui, current: Option<ThemeRef>) -> Option<Option<ThemeRef>> {
        let mut out = None;
        if ui.selectable_label(current.is_none(), "None").clicked() {
            out = Some(None);
            ui.close();
        }
        ui.separator();
        for t in &self.lib.themes {
            ui.menu_button(&t.name, |ui| {
                for s in &t.slides {
                    let r = ThemeRef { theme: t.id, slide: s.id };
                    if ui.selectable_label(current == Some(r), &s.group).clicked() {
                        out = Some(Some(r));
                        ui.close();
                    }
                }
            });
        }
        out
    }

    pub(super) fn theme_ref_name(&self, r: Option<ThemeRef>) -> Option<String> {
        let r = r?;
        self.lib.theme_slide(r).map(|(t, s)| format!("{} · {}", t.name, s.group))
    }
}

pub(super) enum ThemeAction {
    Apply(ThemeRef),
    Edit(u64),
    Delete(u64),
    New,
}

fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme().surface_raised)
        .stroke(Stroke::new(1.0, over(theme().surface_raised, theme().border_strong)))
        .inner_margin(egui::Margin::same(4))
        .shadow(widgets::popup_shadow())
}

fn menu_item(ui: &mut egui::Ui, label: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
    }
    ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, label, ui::font_m(14.0), theme().text_primary);
    r.clicked()
}

/// A theme slide thumbnail: background (checkerboard when transparent) + styled sample text.
pub(super) fn paint_theme_thumb(p: &egui::Painter, rect: Rect, theme: &Presentation, idx: usize, cx: PaintCtx) {
    let Some(slide) = theme.slides.get(idx) else { return };
    let pc = p.with_clip_rect(rect.intersect(p.clip_rect()));
    match slide.background.as_ref().or(theme.background.as_ref()) {
        Some(bg) => compositor::paint_gradient_mesh(&pc, rect, bg, 1.0, cx.time),
        None => checkerboard(&pc, rect),
    }
    let ls = LiveSlide {
        text: slide.text.clone(),
        footer: String::new(),
        parallel: Vec::new(),
        style: slide.style.clone().unwrap_or_else(|| theme.style.clone()),
        notes: String::new(),
        source: None,
        elements: slide.elements.clone(),
        ..Default::default()
    };
    compositor::paint_slide(&pc, rect, &ls, 1.0, 1.0, Vec2::ZERO);
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, ui::theme().border_strong), StrokeKind::Outside);
}

pub(super) fn checkerboard(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 0.0, theme().surface_hover);
    let s = 6.0;
    let mut y = rect.min.y;
    let mut row = 0;
    while y < rect.max.y {
        let mut x = rect.min.x + if row % 2 == 0 { 0.0 } else { s };
        while x < rect.max.x {
            p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(s, s)).intersect(rect), 0.0, theme().surface_hover);
            x += s * 2.0;
        }
        y += s;
        row += 1;
    }
}
