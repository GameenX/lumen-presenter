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
        // Drag-and-drop re-ordering: the slide being dragged, where it would
        // land (a position in the playing order) and whether a drag began.
        let dragging = self.slide_drag;
        let mut drag_start: Option<usize> = None;
        let mut insert_at: Option<usize> = None;
        if self.pres_view != PresView::Grid {
            self.list_views(ui, &pres, &order, grid_h, live_src, &mut clicked, &mut action, &mut drag_start, &mut insert_at);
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
                            let mut cells: Vec<Rect> = Vec::with_capacity(order.len());
                            for (pos, &i) in order.iter().enumerate() {
                                let slide = &pres.slides[i];
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(tw, th + bar_h), Sense::click_and_drag());
                                cells.push(rect);
                                let show_group = slide.group != prev_group;
                                prev_group = slide.group.clone();
                                if resp.drag_started() {
                                    drag_start = Some(i);
                                }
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
                                if dragging == Some(i) {
                                    // The slide being moved stays in place, faded.
                                    p.rect_filled(rect, ring, t.surface_app.gamma_multiply(0.7));
                                }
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
                            if dragging.is_some() {
                                insert_at = drop_marker(ui, &cells, gap, SPACE_3_5);
                            }
                        });
                    });
            });
        }
        if let Some(i) = drag_start {
            self.slide_drag = Some(i);
        }
        if let Some(from) = self.slide_drag {
            self.slide_drag_ghost(ui.ctx(), &pres, from, tw.min(180.0));
            let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if cancel {
                self.slide_drag = None;
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.slide_drag = None;
                if let Some(to) = insert_at.and_then(|k| reorder_target(&order, pres.slides.len(), from, k)) {
                    action = Some(SlideAction::Reorder(from, to));
                }
            }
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
        drag_start: &mut Option<usize>,
        insert_at: &mut Option<usize>,
    ) {
        let t = theme();
        let dragging = self.slide_drag;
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
                            let mut cells: Vec<Rect> = Vec::with_capacity(order.len());
                            for (pos, &i) in order.iter().enumerate() {
                                let slide = &pres.slides[i];
                                let text_h = 18.0 + 17.0 * slide.text.lines().count().max(2) as f32 * scale.min(1.3);
                                let (rect, r) = ui.allocate_exact_size(vec2(w, text_h + 28.0), Sense::click_and_drag());
                                cells.push(rect);
                                if r.drag_started() {
                                    *drag_start = Some(i);
                                }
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
                                if dragging == Some(i) {
                                    p.rect_filled(rect, ring, t.surface_app.gamma_multiply(0.7));
                                }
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
                            if dragging.is_some() {
                                *insert_at = drop_marker(ui, &cells, gap, SPACE_3_5);
                            }
                        });
                    });
                }
                PresView::Table | PresView::Grid => {
                    let row_h = (150.0 * scale).max(60.0);
                    let thumb_w = (row_h - 2.0 * SPACE_2) * 16.0 / 9.0;
                    let mut rows: Vec<Rect> = Vec::with_capacity(order.len());
                    for (pos, &i) in order.iter().enumerate() {
                        let slide = &pres.slides[i];
                        let w = ui.available_width();
                        let (rect, r) = ui.allocate_exact_size(vec2(w, row_h), Sense::click_and_drag());
                        rows.push(rect);
                        if r.drag_started() {
                            *drag_start = Some(i);
                        }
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
                        if dragging == Some(i) {
                            p.rect_filled(rect, 0.0, t.surface_app.gamma_multiply(0.7));
                        }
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
                    if dragging.is_some() {
                        *insert_at = drop_marker_rows(ui, &rows);
                    }
                }
            }
        });
    }

    /// Thumbnail of the dragged slide following the pointer.
    fn slide_drag_ghost(&self, ctx: &egui::Context, pres: &Presentation, i: usize, w: f32) {
        let (Some(q), Some(slide)) = (ctx.pointer_latest_pos(), pres.slides.get(i)) else {
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let t = theme();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("slide_drag_ghost")));
        let r = Rect::from_min_size(q + vec2(12.0, 10.0), vec2(w, w * 9.0 / 16.0));
        t.shadow_card_selected.paint_drop(&p, r, RADIUS_MD);
        let bg = slide.background.clone().or_else(|| pres.background.clone()).unwrap_or_else(|| self.lib.settings.default_background.clone());
        compositor::paint_gradient_mesh(&p, r, &bg, 0.9, self.paint_ctx().time);
        if let Some(ls) = self.live_slide_of(pres, i) {
            compositor::paint_slide(&p.with_clip_rect(r), r, &ls, 0.9, 1.0, Vec2::ZERO);
        }
        p.rect_stroke(r, CornerRadius::same(RADIUS_MD as u8), Stroke::new(2.0, t.accent), StrokeKind::Outside);
    }

    pub(super) fn apply_slide_action(&mut self, pid: u64, a: SlideAction) {
        let mut new_sel = None;
        let reorder = match a {
            SlideAction::Reorder(from, to) => Some((from, to)),
            _ => None,
        };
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
                SlideAction::Reorder(from, to) => {
                    if from < p.slides.len() && to < p.slides.len() && from != to {
                        let s = p.slides.remove(from);
                        p.slides.insert(to, s);
                        new_sel = Some(to);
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
        // Slide indices shifted: keep the live slide pointing at the same slide.
        if let Some((from, to)) = reorder.filter(|_| new_sel.is_some()) {
            let remap = |k: usize| {
                if k == from {
                    to
                } else if from < k && k <= to {
                    k - 1
                } else if to <= k && k < from {
                    k + 1
                } else {
                    k
                }
            };
            for ls in [self.live.slide.current.as_mut(), self.live.slide.previous.as_mut()].into_iter().flatten() {
                if let Some((lp, li)) = ls.source.as_mut() {
                    if *lp == pid {
                        *li = remap(*li);
                    }
                }
            }
            if let Some(Some((lp, li))) = self.live.slide.current.as_ref().map(|s| s.source) {
                if lp == pid {
                    self.live_pos = self.lib.presentation(pid).and_then(|p| p.order().iter().position(|&i| i == li));
                }
            }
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
        let Some(pres) = self.lib.presentation(pid).cloned() else {
            return;
        };
        if self.reflow_for != Some(pid) {
            self.reflow = to_reflow(&pres);
            self.reflow_for = Some(pid);
            self.reflow_sel = None;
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
                    let new = reflow_slides(&parsed, &old, |text, group| lib.new_slide(text, group));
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
        // Right: live preview of the slides the text will make.
        let body_w = ui.available_width();
        egui::Panel::right("reflow_preview")
            .resizable(true)
            .default_size((body_w * 0.5).max(280.0))
            .min_size(240.0)
            .max_size((body_w - 240.0).max(260.0))
            .frame(egui::Frame::new().fill(theme().surface_app))
            .show(ui, |ui| {
                self.reflow_preview(ui, &pres);
                self.focus_pane(ui, ui.max_rect(), Pane::ReflowPreview);
            });
        // Left: the editable lyrics.
        let text_rect = ui.available_rect_before_wrap();
        egui::ScrollArea::vertical()
            .id_salt("reflow")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.reflow)
                        .font(ui::font(15.0, Weight::Regular))
                        .desired_width(f32::INFINITY)
                        .desired_rows(30),
                );
            });
        self.focus_pane(ui, text_rect, Pane::ReflowText);
    }

    /// Thumbnails of the slides the reflow text makes, with a zoom slider.
    fn reflow_preview(&mut self, ui: &mut egui::Ui, pres: &Presentation) {
        let t = theme();
        let parsed = parse_reflow(&self.reflow);
        let mut preview = pres.clone();
        preview.slides = reflow_slides(&parsed, &pres.slides, |text, group| Slide {
            id: 0,
            text: text.to_owned(),
            group: group.to_owned(),
            group_color: group_color(group),
            notes: String::new(),
            footer: String::new(),
            parallel: Vec::new(),
            background: None,
            enabled: true,
            style: None,
            elements: Vec::new(),
            text_build: BuildPair::default(),
        });
        if self.reflow_sel.is_some_and(|i| i >= preview.slides.len()) {
            self.reflow_sel = None;
        }
        let cx = self.paint_ctx();
        let full = ui.max_rect();
        let bar_h = 34.0;
        let grid_rect = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - bar_h));
        let mut clicked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(grid_rect), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("reflow_grid")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let pad = SPACE_3;
                    let gap = SPACE_3;
                    let avail = ui.available_width() - 2.0 * pad - ui.spacing().scroll.bar_width;
                    let target = self.reflow_zoom.clamp(100.0, 480.0);
                    let cols = ((avail + gap) / (target + gap)).floor().max(1.0);
                    let tw = ((avail - gap * (cols - 1.0)) / cols).max(80.0);
                    let th = tw * 9.0 / 16.0;
                    let strip_h = 28.0;
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(pad as i8))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(gap, gap);
                            ui.horizontal_wrapped(|ui| {
                                let mut prev_group = String::new();
                                for (i, slide) in preview.slides.iter().enumerate() {
                                    let first_of_group = slide.group != prev_group;
                                    prev_group = slide.group.clone();
                                    let (rect, resp) = ui.allocate_exact_size(vec2(tw, th + strip_h), Sense::click());
                                    if !ui.is_rect_visible(rect) {
                                        continue;
                                    }
                                    // Same card as the Show grid: rounded, shadowed, group-colour bar.
                                    let p = ui.painter();
                                    let thumb = Rect::from_min_size(rect.min, vec2(tw, th));
                                    t.shadow_card.paint_drop(p, rect, RADIUS_LG);
                                    let bg = slide
                                        .background
                                        .clone()
                                        .or_else(|| preview.background.clone())
                                        .unwrap_or_else(|| self.lib.settings.default_background.clone());
                                    compositor::paint_gradient_mesh(p, thumb, &bg, 1.0, cx.time);
                                    if let Some(ls) = self.live_slide_of(&preview, i) {
                                        compositor::paint_slide(&p.with_clip_rect(thumb), thumb, &ls, 1.0, 1.0, Vec2::ZERO);
                                    }
                                    widgets::corner_mask(p, thumb, RADIUS_LG, t.surface_app, true, false);
                                    let (wash, ink) = group_bar(slide.group_color.to_color());
                                    let strip = Rect::from_min_max(pos2(rect.min.x, thumb.max.y), rect.max);
                                    let strip_r = CornerRadius { nw: 0, ne: 0, sw: RADIUS_LG as u8, se: RADIUS_LG as u8 };
                                    p.rect_filled(strip, strip_r, t.surface_card);
                                    p.rect_filled(strip, strip_r, wash);
                                    let num = widgets::tabular_text(p, strip.left_center() + vec2(SPACE_2_5, 0.0), Align2::LEFT_CENTER, &format!("{}", i + 1), ui::fonts::slide_number(), ink);
                                    if first_of_group {
                                        let g = widgets::elided(p, &slide.group, ui::fonts::slide_label(), ink, strip.max.x - SPACE_2_5 - num.max.x - 7.0);
                                        p.galley(pos2(num.max.x + 7.0, strip.center().y - g.size().y * 0.5), g, ink);
                                        let letter: String = slide.group.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                                        let badge = Rect::from_min_size(thumb.min + vec2(SPACE_1_5, SPACE_1_5), vec2(19.0, 19.0));
                                        p.rect_filled(badge, CornerRadius::same(RADIUS_XS as u8), t.accent);
                                        p.text(badge.center(), Align2::CENTER_CENTER, letter, ui::font(10.0, Weight::Bold), t.on_accent);
                                    }
                                    let ring = CornerRadius::same(RADIUS_LG as u8);
                                    if self.reflow_sel == Some(i) {
                                        p.rect_stroke(rect, ring, Stroke::new(2.0, t.text_secondary), StrokeKind::Outside);
                                    } else if resp.hovered() {
                                        p.rect_stroke(rect, ring, Stroke::new(1.0, t.border_strong), StrokeKind::Outside);
                                    } else {
                                        t.shadow_card.paint_ring(p, rect, RADIUS_LG);
                                    }
                                    if resp.clicked() {
                                        clicked = Some(i);
                                    }
                                }
                                if preview.slides.is_empty() {
                                    ui.label(RichText::new("Type lyrics on the left to see the slides here.").color(t.text_muted));
                                }
                            });
                        });
                });
        });
        if clicked.is_some() {
            self.reflow_sel = clicked;
        }
        // Bottom bar: thumbnail zoom.
        let bar = Rect::from_min_max(pos2(full.min.x, full.max.y - bar_h), full.max);
        widgets::top_edge(ui.painter(), bar);
        let inner = bar.shrink2(vec2(SPACE_3, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)), |ui| {
            let mut w = self.reflow_zoom;
            if ui
                .add(egui::Slider::new(&mut w, 100.0..=480.0).show_value(false))
                .on_hover_text("Slide size")
                .changed()
            {
                self.reflow_zoom = w;
            }
            ui.label(RichText::new(format!("{} slides", preview.slides.len())).small().color(t.text_muted));
        });
    }

    /// Delete in the reflow preview: drop the selected slide's lines from the text.
    pub(super) fn delete_reflow_slide(&mut self) {
        let Some(i) = self.reflow_sel else { return };
        let mut parsed = parse_reflow(&self.reflow);
        if i >= parsed.len() {
            return;
        }
        parsed.remove(i);
        let mut text = String::new();
        let mut last = String::from("Slide");
        for (body, group) in &parsed {
            if *group != last {
                text.push_str(&format!("[{group}]\n"));
                last = group.clone();
            }
            text.push_str(body);
            text.push_str("\n\n");
        }
        self.reflow = text;
        self.reflow_sel = if parsed.is_empty() { None } else { Some(i.min(parsed.len() - 1)) };
        self.notify("Slide removed from the reflow text — Apply to slides to keep it");
    }
}

/// Slides for reflowed text: each new slide keeps the notes, background,
/// footer, elements, build and style of the slide that was at its position.
fn reflow_slides(parsed: &[(String, String)], old: &[Slide], mut make: impl FnMut(&str, &str) -> Slide) -> Vec<Slide> {
    parsed
        .iter()
        .enumerate()
        .map(|(i, (text, group))| {
            let mut s = make(text, group);
            if let Some(o) = old.get(i) {
                s.notes = o.notes.clone();
                s.background = o.background.clone();
                s.footer = o.footer.clone();
                s.elements = o.elements.clone();
                s.text_build = o.text_build;
                s.style = o.style.clone();
            }
            s
        })
        .collect()
}


/// Where a dragged slide would land in the grid: a position in the playing
/// order (0..=cells.len()). Paints the accent insertion line between cells.
fn drop_marker(ui: &egui::Ui, cells: &[Rect], gap_x: f32, gap_y: f32) -> Option<usize> {
    let q = ui.ctx().pointer_latest_pos()?;
    let view = ui.clip_rect();
    if !view.expand(gap_x).contains(q) || cells.is_empty() {
        return None;
    }
    drag_autoscroll(ui, q, view);
    // Row under the pointer (a row is the run of cells sharing a top edge).
    let row_of = |r: &Rect| q.y >= r.min.y - gap_y * 0.5 && q.y <= r.max.y + gap_y * 0.5;
    let (k, line_x, row) = match cells.iter().position(|r| row_of(r)) {
        Some(first) => {
            let top = cells[first].min.y;
            let last = first + cells[first..].iter().take_while(|r| r.min.y == top).count() - 1;
            match (first..=last).find(|&j| cells[j].center().x > q.x) {
                Some(j) => (j, cells[j].min.x - gap_x * 0.5, cells[j]),
                None => (last + 1, cells[last].max.x + gap_x * 0.5, cells[last]),
            }
        }
        None if q.y < cells[0].min.y => (0, cells[0].min.x - gap_x * 0.5, cells[0]),
        None if q.y > cells[cells.len() - 1].max.y => {
            let r = cells[cells.len() - 1];
            (cells.len(), r.max.x + gap_x * 0.5, r)
        }
        None => return None,
    };
    let p = ui.painter();
    let c = theme().accent;
    p.line_segment([pos2(line_x, row.min.y - 2.0), pos2(line_x, row.max.y + 2.0)], Stroke::new(3.0, c));
    p.circle_filled(pos2(line_x, row.min.y - 2.0), 4.0, c);
    p.circle_filled(pos2(line_x, row.max.y + 2.0), 4.0, c);
    Some(k)
}

/// Table View: where a dragged slide would land among the rows, with a
/// horizontal accent line between them.
pub(super) fn drop_marker_rows(ui: &egui::Ui, rows: &[Rect]) -> Option<usize> {
    let q = ui.ctx().pointer_latest_pos()?;
    let view = ui.clip_rect();
    if !view.expand(8.0).contains(q) || rows.is_empty() {
        return None;
    }
    drag_autoscroll(ui, q, view);
    let k = rows.iter().filter(|r| r.center().y < q.y).count();
    let y = rows.get(k).map_or(rows[rows.len() - 1].max.y, |r| r.min.y);
    let (x0, x1) = (rows[0].min.x + 4.0, rows[0].max.x - 4.0);
    let p = ui.painter();
    let c = theme().accent;
    p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(3.0, c));
    p.circle_filled(pos2(x0, y), 4.0, c);
    p.circle_filled(pos2(x1, y), 4.0, c);
    Some(k)
}

/// Scroll while a slide is held near the top or bottom edge of the view.
fn drag_autoscroll(ui: &egui::Ui, q: egui::Pos2, view: Rect) {
    let edge = 48.0;
    let dy = if q.y < view.min.y + edge {
        (view.min.y + edge - q.y).min(edge) * 0.4
    } else if q.y > view.max.y - edge {
        -(q.y - (view.max.y - edge)).min(edge) * 0.4
    } else {
        0.0
    };
    if dy != 0.0 {
        ui.scroll_with_delta(vec2(0.0, dy));
        ui.ctx().request_repaint();
    }
}

/// Index slide `from` must move to so it sits at position `k` of the
/// playing order (before the slide shown there, or after the last one).
/// None when the drop leaves it where it is.
fn reorder_target(order: &[usize], len: usize, from: usize, k: usize) -> Option<usize> {
    let before = match order.get(k) {
        Some(&j) => j,
        None => order.last().map_or(len, |&j| j + 1),
    };
    let to = if before > from { before - 1 } else { before };
    (to != from && to < len).then_some(to)
}

#[cfg(test)]
mod reorder_tests {
    use super::reorder_target;

    #[test]
    fn master_order_drops_between_slides() {
        let order: Vec<usize> = (0..5).collect();
        // Slide 0 dropped between 2 and 3 (position 3) ends at index 2.
        assert_eq!(reorder_target(&order, 5, 0, 3), Some(2));
        // Slide 4 dropped between 0 and 1 ends at index 1.
        assert_eq!(reorder_target(&order, 5, 4, 1), Some(1));
        // Dropped at the very end / start.
        assert_eq!(reorder_target(&order, 5, 1, 5), Some(4));
        assert_eq!(reorder_target(&order, 5, 3, 0), Some(0));
        // Dropped next to itself: no move.
        assert_eq!(reorder_target(&order, 5, 2, 2), None);
        assert_eq!(reorder_target(&order, 5, 2, 3), None);
    }

    #[test]
    fn arrangement_order_uses_master_neighbour() {
        // Arrangement shows slides 3,4 then 0,1.
        let order = [3, 4, 0, 1];
        // Slide 1 dropped before slide 0 (position 2) → master index 0.
        assert_eq!(reorder_target(&order, 5, 1, 2), Some(0));
        // Slide 3 dropped after the last shown (slide 1) → master index 2.
        assert_eq!(reorder_target(&order, 5, 3, 4), Some(2));
    }
}
