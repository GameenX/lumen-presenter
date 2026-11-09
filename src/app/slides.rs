//! Slide grid (show mode), slide editor and reflow editor.

use super::*;

impl PresenterApp {
    pub(super) fn slide_grid(&mut self, ui: &mut egui::Ui) {
        let t = theme();
        ui.spacing_mut().item_spacing.y = 0.0;
        let slides_focused = self.show_focus == ShowFocus::Slides;
        let Some(pid) = self.sel_pres else {
            ui.centered_and_justified(|ui| ui.label(RichText::new("Select a presentation from the library").color(t.text_muted)));
            return;
        };
        let Some(pres) = self.lib.presentation(pid).cloned() else {
            return;
        };
        // Header (h-header): document title, slide count, quick actions.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), H_HEADER), Sense::hover());
        let title = match pres.arrangement() {
            Some(a) => format!("{} - [ {} ]", pres.name, a.name),
            None => pres.name.clone(),
        };
        let actions_w = 5.0 * 34.0 + 4.0 * SPACE_1 + SPACE_6;
        let hp = ui.painter().with_clip_rect(Rect::from_min_max(head.min, pos2(head.max.x - actions_w, head.max.y)));
        let tg = hp.layout_no_wrap(title, ui::fonts::title_doc(), t.text_primary);
        let mut x = head.min.x + SPACE_6;
        let tw_title = tg.size().x;
        hp.galley(pos2(x, head.center().y - tg.size().y * 0.5), tg, t.text_primary);
        x += tw_title + SPACE_3;
        let n = pres.slides.len();
        let count = if n == 1 { "1 slide".to_owned() } else { format!("{n} slides") };
        let cg = hp.layout_no_wrap(count, ui::font(12.5, Weight::Medium), t.text_muted);
        let cw = cg.size().x;
        hp.galley(pos2(x, head.center().y - cg.size().y * 0.5 + 1.5), cg, t.text_muted);
        x += cw + SPACE_3;
        if !pres.copyright.is_empty() {
            hp.text(pos2(x, head.center().y + 1.5), Align2::LEFT_CENTER, &pres.copyright, ui::fonts::caption(), t.text_muted);
        }
        let mut head_action: Option<u8> = None;
        // Right to left.
        let actions: [(Icon, &str); 5] = [
            (Icon::Edit, "Edit slides"),
            (Icon::Reflow, "Reflow text"),
            (Icon::Theme, "Theme"),
            (Icon::Target, "Go live with first slide"),
            (Icon::Stack, "Arrangements"),
        ];
        for (i, (icon, tip)) in actions.into_iter().enumerate() {
            let r = Rect::from_center_size(
                pos2(head.max.x - SPACE_6 - 17.0 - i as f32 * (34.0 + SPACE_1), head.center().y),
                vec2(34.0, 34.0),
            );
            let pressed = i == 4 && self.arr_open;
            if widgets::icon_button_at(ui, r, ("grid_head", i), icon, 18.0, tip, pressed).clicked() {
                head_action = Some(i as u8);
            }
        }
        if self.arr_open && pres.kind != PresentationKind::Theme {
            self.arrangement_bar(ui, &pres);
        }
        let order = pres.order();

        let cx = self.paint_ctx();
        let live_src = self.live.slide.current.as_ref().and_then(|s| s.source);
        // Which copy is live when an arrangement repeats a slide.
        let live_pos = self
            .live_pos
            .filter(|&q| live_src.is_some_and(|(lp, li)| lp == pid && order.get(q) == Some(&li)))
            .or_else(|| live_src.filter(|s| s.0 == pid).and_then(|(_, li)| order.iter().position(|&i| i == li)));
        let grid_h = (ui.available_height() - H_BOTTOMBAR).max(80.0);
        // Leave room for the side padding and the scroll bar.
        let avail_w = ui.available_width() - 2.0 * SPACE_6 - ui.spacing().scroll.bar_width - 4.0;
        // Columns: as many as fit at the chosen size, then stretch to fill.
        let target = self.lib.settings.slide_thumb.max(120.0);
        let gap = SPACE_4;
        let cols = ((avail_w + gap) / (target + gap)).floor().max(1.0);
        let tw = ((avail_w - gap * (cols - 1.0)) / cols).max(100.0);
        let th = tw * 9.0 / 16.0;
        let bar_h = 28.0;
        let mut clicked: Option<usize> = None;
        let mut edit: Option<usize> = None;
        let mut action: Option<SlideAction> = None;
        if self.pres_view != PresView::Grid {
            self.list_views(ui, &pres, &order, grid_h, live_src, &mut clicked, &mut action);
        } else {
        egui::ScrollArea::vertical()
            .id_salt("grid")
            .max_height(grid_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin { left: SPACE_6 as i8, right: SPACE_6 as i8, top: SPACE_5 as i8, bottom: SPACE_5 as i8 })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(gap, SPACE_3_5);
                        ui.horizontal_wrapped(|ui| {
                            let mut prev_group = String::new();
                            for (pos, &i) in order.iter().enumerate() {
                                let slide = &pres.slides[i];
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(tw, th + bar_h), Sense::click());
                                let show_group = slide.group != prev_group;
                                prev_group = slide.group.clone();
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                let label = if slide.group.is_empty() { format!("Slide {}", pos + 1) } else { format!("Slide {}, {}", pos + 1, slide.group) };
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                                let is_live = live_src == Some((pid, i)) && live_pos == Some(pos);
                                let thumb = Rect::from_min_size(rect.min, vec2(tw, th));
                                let p = ui.painter();
                                if is_live {
                                    t.shadow_card_selected.paint_drop(p, rect, RADIUS_LG);
                                } else {
                                    t.shadow_card.paint_drop(p, rect, RADIUS_LG);
                                }
                                // The thumbnail is the projected slide: painted as it will
                                // look on screen, the same in both themes.
                                let bg = slide
                                    .background
                                    .clone()
                                    .or_else(|| pres.background.clone())
                                    .unwrap_or_else(|| {
                                        self.lib.settings.default_background.clone()
                                    });
                                compositor::paint_gradient_mesh(p, thumb, &bg, 1.0, cx.time);
                                if let Some(ls) = self.live_slide_of(&pres, i) {
                                    compositor::paint_slide(
                                        &p.with_clip_rect(thumb),
                                        thumb,
                                        &ls,
                                        1.0,
                                        1.0,
                                        Vec2::ZERO,
                                    );
                                }
                                if !slide.enabled {
                                    p.rect_filled(thumb, 0.0, t.scrim);
                                }
                                widgets::corner_mask(p, thumb, RADIUS_LG, t.surface_app, true, false);
                                // Group bar: a wash of the group's colour (the user's own
                                // choice is kept) with a readable tint of it as ink.
                                let (wash, ink) = group_bar(slide.group_color.to_color());
                                let strip =
                                    Rect::from_min_max(pos2(rect.min.x, thumb.max.y), rect.max);
                                let strip_r = CornerRadius { nw: 0, ne: 0, sw: RADIUS_LG as u8, se: RADIUS_LG as u8 };
                                p.rect_filled(strip, strip_r, t.surface_card);
                                p.rect_filled(strip, strip_r, wash);
                                let num = widgets::tabular_text(p, strip.left_center() + vec2(SPACE_2_5, 0.0), Align2::LEFT_CENTER, &format!("{}", pos + 1), ui::fonts::slide_number(), ink);
                                let mut right = strip.max.x - SPACE_2_5;
                                if !slide.notes.is_empty() {
                                    let nr = Rect::from_center_size(pos2(right - 7.0, strip.center().y), vec2(14.0, 14.0));
                                    ui::icons::paint(p, nr, Icon::Note, 14.0, ink);
                                    right -= 14.0 + SPACE_1_5;
                                }
                                if show_group {
                                    let g = widgets::elided(p, &slide.group, ui::fonts::slide_label(), ink, right - num.max.x - 7.0);
                                    p.galley(pos2(num.max.x + 7.0, strip.center().y - g.size().y * 0.5), g, ink);
                                }
                                // Group letter badge (top-left) on the first slide of a group.
                                if show_group {
                                    let letter: String = slide
                                        .group
                                        .chars()
                                        .next()
                                        .map(|c| c.to_uppercase().collect())
                                        .unwrap_or_default();
                                    let badge = Rect::from_min_size(
                                        thumb.min + vec2(SPACE_1_5, SPACE_1_5),
                                        vec2(19.0, 19.0),
                                    );
                                    p.rect_filled(badge, CornerRadius::same(RADIUS_XS as u8), t.accent);
                                    p.text(
                                        badge.center(),
                                        Align2::CENTER_CENTER,
                                        letter,
                                        ui::font(10.0, Weight::Bold),
                                        t.on_accent,
                                    );
                                }
                                // On screen: accent ring + shadow. Keyboard position: neutral ring.
                                let ring = CornerRadius::same(RADIUS_LG as u8);
                                if is_live {
                                    t.shadow_card_selected.paint_ring(p, rect, RADIUS_LG);
                                } else if slides_focused && self.sel_slide == i {
                                    p.rect_stroke(rect, ring, Stroke::new(2.0, t.text_secondary), StrokeKind::Outside);
                                } else if resp.hovered() {
                                    p.rect_stroke(rect, ring, Stroke::new(1.0, t.border_strong), StrokeKind::Outside);
                                } else {
                                    t.shadow_card.paint_ring(p, rect, RADIUS_LG);
                                }
                                if resp.clicked() {
                                    clicked = Some(pos);
                                }
                                if resp.double_clicked() {
                                    edit = Some(i);
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Edit").clicked() {
                                        edit = Some(i);
                                    }
                                    ui.menu_button("Group", |ui| {
                                        for g in GROUP_PRESETS {
                                            if ui.button(g).clicked() {
                                                action = Some(SlideAction::Group(i, g.to_owned()));
                                            }
                                        }
                                    });
                                    if ui.button("Duplicate").clicked() {
                                        action = Some(SlideAction::Duplicate(i));
                                    }
                                    if ui
                                        .button(if slide.enabled { "Disable" } else { "Enable" })
                                        .clicked()
                                    {
                                        action = Some(SlideAction::Toggle(i));
                                    }
                                    if ui.button("Move left").clicked() {
                                        action = Some(SlideAction::Move(i, -1));
                                    }
                                    if ui.button("Move right").clicked() {
                                        action = Some(SlideAction::Move(i, 1));
                                    }
                                    if ui.button("Delete").clicked() {
                                        action = Some(SlideAction::Delete(i));
                                    }
                                });
                            }
                        });
                    });
            });
        }
        // Bottom bar (h-bottombar): add slide, transition, view and size.
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(H_BOTTOMBAR)), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, t.surface_chrome);
        widgets::top_edge(ui.painter(), bar);
        let inner = Rect::from_min_max(pos2(bar.min.x + SPACE_4, bar.min.y), pos2(bar.max.x - SPACE_4, bar.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = SPACE_2;
            if widgets::icon_button(ui, Icon::Plus, "Add slide", false, 34.0).clicked() {
                action = Some(SlideAction::Add);
            }
            ui.add(egui::Separator::default().vertical().spacing(SPACE_2));
            self.transition_control(ui, TransTarget::Slides);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut w = self.lib.settings.slide_thumb;
                if ui
                    .add(egui::Slider::new(&mut w, 120.0..=420.0).show_value(false))
                    .on_hover_text("Thumbnail size")
                    .changed()
                {
                    self.lib.settings.slide_thumb = w;
                    self.mark_dirty();
                }
                ui.add_space(SPACE_2);
                let views = [PresView::Grid, PresView::Easy, PresView::Table];
                let current = views.iter().position(|v| *v == self.pres_view).unwrap_or(0);
                if let Some(i) = widgets::segmented(
                    ui,
                    "pres_view",
                    &[(Icon::Grid, "Grid View"), (Icon::Text, "Easy View — plain text"), (Icon::List, "Table View")],
                    current,
                ) {
                    self.pres_view = views[i];
                }
            });
        });
        match head_action {
            Some(0) => self.mode = Mode::Edit,
            Some(1) => self.mode = Mode::Reflow,
            Some(2) => self.theme_open = true,
            Some(3) => self.go_live_at(pid, 0),
            Some(_) => self.arr_open = !self.arr_open,
            None => {}
        }
        if let Some(pos) = clicked {
            self.go_live_at(pid, pos);
            self.show_focus = ShowFocus::Slides;
        }
        if let Some(i) = edit {
            self.sel_slide = i;
            self.mode = Mode::Edit;
        }
        if let Some(a) = action {
            self.apply_slide_action(pid, a);
        }
    }

    /// Easy View (plain text cards) and Table View (rows with thumbnail + text).
    fn list_views(
        &mut self,
        ui: &mut egui::Ui,
        pres: &Presentation,
        order: &[usize],
        height: f32,
        live_src: Option<(u64, usize)>,
        clicked: &mut Option<usize>,
        action: &mut Option<SlideAction>,
    ) {
        let t = theme();
        let slides_focused = self.show_focus == ShowFocus::Slides;
        let pid = pres.id;
        let cx = self.paint_ctx();
        let scale = (self.lib.settings.slide_thumb / 220.0).clamp(0.6, 1.9);
        let list_live_pos = self
            .live_pos
            .filter(|&q| live_src.is_some_and(|(lp, li)| lp == pid && order.get(q) == Some(&li)))
            .or_else(|| live_src.filter(|s| s.0 == pid).and_then(|(_, li)| order.iter().position(|&i| i == li)));
        egui::ScrollArea::vertical().id_salt(("list_view", self.pres_view as u8)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            match self.pres_view {
                PresView::Easy => {
                    egui::Frame::new().inner_margin(egui::Margin { left: SPACE_6 as i8, right: SPACE_6 as i8, top: SPACE_5 as i8, bottom: SPACE_5 as i8 }).show(ui, |ui| {
                        let gap = SPACE_4;
                        let target = 260.0 * scale;
                        let avail = ui.available_width() - ui.spacing().scroll.bar_width;
                        let cols = ((avail + gap) / (target + gap)).floor().max(1.0);
                        let w = ((avail - gap * (cols - 1.0)) / cols).max(120.0);
                        ui.spacing_mut().item_spacing = vec2(gap, SPACE_3_5);
                        ui.horizontal_wrapped(|ui| {
                            for (pos, &i) in order.iter().enumerate() {
                                let slide = &pres.slides[i];
                                let text_h = 18.0 + 17.0 * slide.text.lines().count().max(2) as f32 * scale.min(1.3);
                                let (rect, r) = ui.allocate_exact_size(vec2(w, text_h + 28.0), Sense::click());
                                let p = ui.painter();
                                let live = live_src == Some((pid, i)) && list_live_pos == Some(pos);
                                let ring = CornerRadius::same(RADIUS_LG as u8);
                                if live {
                                    t.shadow_card_selected.paint_drop(p, rect, RADIUS_LG);
                                } else {
                                    t.shadow_card.paint_drop(p, rect, RADIUS_LG);
                                }
                                p.rect_filled(rect, ring, t.surface_card);
                                let strip = Rect::from_min_size(pos2(rect.min.x, rect.max.y - 28.0), vec2(w, 28.0));
                                let (wash, ink) = group_bar(slide.group_color.to_color());
                                p.rect_filled(strip, CornerRadius { nw: 0, ne: 0, sw: RADIUS_LG as u8, se: RADIUS_LG as u8 }, wash);
                                let num = widgets::tabular_text(p, strip.left_center() + vec2(SPACE_2_5, 0.0), Align2::LEFT_CENTER, &format!("{}", pos + 1), ui::fonts::slide_number(), ink);
                                let g = widgets::elided(p, &slide.group, ui::fonts::slide_label(), ink, strip.max.x - SPACE_2_5 - num.max.x - 7.0);
                                p.galley(pos2(num.max.x + 7.0, strip.center().y - g.size().y * 0.5), g, ink);
                                let body = Rect::from_min_max(rect.min + vec2(SPACE_3, SPACE_2), pos2(rect.max.x - SPACE_3, strip.min.y - SPACE_1));
                                let g = p.layout(slide.text.clone(), ui::font(14.0 * scale.min(1.4), Weight::Medium), t.text_primary, body.width());
                                p.with_clip_rect(body).galley(body.min, g, t.text_primary);
                                if live {
                                    t.shadow_card_selected.paint_ring(p, rect, RADIUS_LG);
                                } else if slides_focused && self.sel_slide == i {
                                    p.rect_stroke(rect, ring, Stroke::new(2.0, t.text_secondary), StrokeKind::Outside);
                                } else if r.hovered() {
                                    p.rect_stroke(rect, ring, Stroke::new(1.0, t.border_strong), StrokeKind::Outside);
                                } else {
                                    t.shadow_card.paint_ring(p, rect, RADIUS_LG);
                                }
                                if r.clicked() {
                                    *clicked = Some(pos);
                                }
                                if r.double_clicked() {
                                    self.sel_slide = i;
                                    self.mode = Mode::Edit;
                                }
                            }
                        });
                    });
                }
                PresView::Table | PresView::Grid => {
                    let row_h = (150.0 * scale).max(60.0);
                    let thumb_w = (row_h - 2.0 * SPACE_2) * 16.0 / 9.0;
                    for (pos, &i) in order.iter().enumerate() {
                        let slide = &pres.slides[i];
                        let w = ui.available_width();
                        let (rect, r) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let p = ui.painter();
                        let live = live_src == Some((pid, i)) && list_live_pos == Some(pos);
                        // On screen: accent tint. Keyboard position / hover: neutral.
                        let bg = if live {
                            Some(t.accent_tint)
                        } else if (slides_focused && self.sel_slide == i) || r.hovered() {
                            Some(t.surface_hover)
                        } else {
                            None
                        };
                        if let Some(bg) = bg {
                            p.rect_filled(rect, 0.0, bg);
                        }
                        let (wash, ink) = group_bar(slide.group_color.to_color());
                        let bar = Rect::from_min_size(rect.min, vec2(34.0, row_h));
                        p.rect_filled(bar, 0.0, wash);
                        widgets::tabular_text(p, bar.center(), Align2::CENTER_CENTER, &format!("{}", pos + 1), ui::fonts::slide_number(), ink);
                        let thumb = Rect::from_min_size(pos2(bar.max.x + SPACE_3, rect.min.y + SPACE_2), vec2(thumb_w, row_h - 2.0 * SPACE_2));
                        let bgd = slide.background.clone().or_else(|| pres.background.clone()).unwrap_or_else(|| self.lib.settings.default_background.clone());
                        compositor::paint_gradient_mesh(p, thumb, &bgd, 1.0, cx.time);
                        if let Some(ls) = self.live_slide_of(pres, i) {
                            compositor::paint_slide(&p.with_clip_rect(thumb), thumb, &ls, 1.0, 1.0, Vec2::ZERO);
                        }
                        if live {
                            p.rect_stroke(thumb, 0.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
                        } else {
                            p.rect_stroke(thumb, 0.0, Stroke::new(1.0, t.border_subtle), StrokeKind::Outside);
                        }
                        let tx = thumb.max.x + SPACE_4;
                        let text_area = Rect::from_min_max(pos2(tx, rect.min.y + SPACE_2), pos2(rect.max.x - SPACE_3, rect.max.y - SPACE_1_5));
                        let pc = p.with_clip_rect(text_area);
                        pc.text(text_area.min, Align2::LEFT_TOP, &slide.group, ui::fonts::slide_label(), if live { t.accent_text } else { t.text_muted });
                        let g = pc.layout(slide.text.clone(), ui::font(15.0, Weight::Medium), t.text_primary, text_area.width());
                        pc.galley(text_area.min + vec2(0.0, 20.0), g, t.text_primary);
                        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, t.border_subtle));
                        if r.clicked() {
                            *clicked = Some(pos);
                        }
                        if r.double_clicked() {
                            self.sel_slide = i;
                            self.mode = Mode::Edit;
                        }
                        r.context_menu(|ui| {
                            if ui.button("Duplicate").clicked() {
                                *action = Some(SlideAction::Duplicate(i));
                            }
                            if ui.button("Delete").clicked() {
                                *action = Some(SlideAction::Delete(i));
                            }
                        });
                    }
                }
            }
        });
    }

    pub(super) fn apply_slide_action(&mut self, pid: u64, a: SlideAction) {
        let mut new_sel = None;
        self.mutate("", |lib| {
            let new_slide = lib.new_slide("New slide", "Slide");
            let dup_id = lib.new_id();
            let Some(p) = lib.presentation_mut(pid) else {
                return;
            };
            match a {
                SlideAction::Add => {
                    let mut s = new_slide;
                    if let Some(last) = p.slides.last() {
                        s.group = last.group.clone();
                        s.group_color = last.group_color;
                    }
                    p.slides.push(s);
                    new_sel = Some(p.slides.len() - 1);
                }
                SlideAction::Duplicate(i) => {
                    if let Some(mut s) = p.slides.get(i).cloned() {
                        s.id = dup_id;
                        p.slides.insert(i + 1, s);
                        new_sel = Some(i + 1);
                    }
                }
                SlideAction::Delete(i) => {
                    if i < p.slides.len() {
                        p.slides.remove(i);
                    }
                }
                SlideAction::Toggle(i) => {
                    if let Some(s) = p.slides.get_mut(i) {
                        s.enabled = !s.enabled;
                    }
                }
                SlideAction::Move(i, d) => {
                    let j = i as isize + d;
                    if j >= 0 && (j as usize) < p.slides.len() {
                        p.slides.swap(i, j as usize);
                        new_sel = Some(j as usize);
                    }
                }
                SlideAction::Group(i, g) => {
                    if let Some(s) = p.slides.get_mut(i) {
                        s.group_color = group_color(&g);
                        s.group = g;
                    }
                }
            }
        });
        if let Some(s) = new_sel {
            self.sel_slide = s;
        }
        let len = self
            .lib
            .presentation(pid)
            .map(|p| p.slides.len())
            .unwrap_or(0);
        self.sel_slide = self.sel_slide.min(len.saturating_sub(1));
    }

    // -----------------------------------------------------------------
    // Slide editor
    // -----------------------------------------------------------------

    pub(super) fn reflow_editor(&mut self, ui: &mut egui::Ui) {
        let Some(pid) = self.sel_pres else {
            ui.label("Select a presentation to reflow");
            return;
        };
        let Some(pres) = self.lib.presentation(pid) else {
            return;
        };
        if self.reflow_for != Some(pid) {
            self.reflow = to_reflow(pres);
            self.reflow_for = Some(pid);
        }
        let name = pres.name.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Reflow — {name}")).font(ui::fonts::title_doc()).color(theme().text_primary));
            ui.add_space(SPACE_2);
            widgets::hint(ui, "Blank line = new slide · [Verse 1] / [Chorus] lines start a group");
        });
        ui.horizontal(|ui| {
            if ui.add(widgets::primary_button("Apply to slides")).clicked() {
                let parsed = parse_reflow(&self.reflow);
                self.mutate("", |lib| {
                    let old = lib
                        .presentation(pid)
                        .map(|p| p.slides.clone())
                        .unwrap_or_default();
                    let mut new: Vec<Slide> = Vec::new();
                    for (i, (text, group)) in parsed.iter().enumerate() {
                        let mut s = lib.new_slide(text, group);
                        if let Some(o) = old.get(i) {
                            s.notes = o.notes.clone();
                            s.background = o.background.clone();
                            s.footer = o.footer.clone();
                            s.elements = o.elements.clone();
                            s.text_build = o.text_build;
                            s.style = o.style.clone();
                        }
                        new.push(s);
                    }
                    if let Some(p) = lib.presentation_mut(pid) {
                        p.slides = new;
                    }
                });
                self.notify(format!("{} slides created", parsed.len()));
                self.mode = Mode::Show;
            }
            if ui.button("Revert").clicked() {
                self.reflow_for = None;
            }
        });
        ui.add_space(SPACE_2);
        egui::ScrollArea::vertical()
            .id_salt("reflow")
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.reflow)
                        .font(ui::font(15.0, Weight::Regular))
                        .desired_width(f32::INFINITY)
                        .desired_rows(30),
                );
            });
    }
}

