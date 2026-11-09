//! Module C — screens & outputs: output windows, the preview's output
//! selector, Screens → Configure Screens… and Screens → Edit Looks….

use super::*;

const MODES: [(&str, [u32; 2]); 11] = [
    ("720p59.94", [1280, 720]),
    ("720p60", [1280, 720]),
    ("1080p23.98", [1920, 1080]),
    ("1080p25", [1920, 1080]),
    ("1080p29.97", [1920, 1080]),
    ("1080p30", [1920, 1080]),
    ("1080p50", [1920, 1080]),
    ("1080p59.94", [1920, 1080]),
    ("1080p60", [1920, 1080]),
    ("2160p30", [3840, 2160]),
    ("2160p60", [3840, 2160]),
];

/// Draw one screen's picture into `rect` (letterboxed to its aspect ratio).
pub(super) fn paint_screen(
    p: &egui::Painter,
    avail: Rect,
    screen: &ScreenConfig,
    look: &Look,
    live: &Live,
    cx: PaintCtx,
    clock: &str,
    identify: bool,
) {
    let rect = compositor::fit_aspect(avail, screen.aspect());
    match screen.kind {
        ScreenKind::Stage => compositor::paint_stage(p, rect, live, clock),
        ScreenKind::Audience => {
            let base = if screen.keyed() {
                Color32::TRANSPARENT
            } else {
                screen.screen_color.map(|c| c.to_color()).unwrap_or(Color32::BLACK)
            };
            compositor::paint_audience(p, rect, live, cx, &look.layers(screen.id), base, live.overrides.get(&screen.id));
        }
    }
    // Colour tab adjustments.
    let pc = p.with_clip_rect(rect.intersect(p.clip_rect()));
    if screen.tint_amount > 0.0 {
        pc.rect_filled(rect, 0.0, screen.tint.to_color().gamma_multiply(screen.tint_amount.clamp(0.0, 1.0) * 0.5));
    }
    if screen.brightness < 1.0 {
        let a = ((1.0 - screen.brightness.clamp(0.0, 1.0)) * 255.0) as u8;
        pc.rect_filled(rect, 0.0, Color32::from_black_alpha(a));
    }
    if identify {
        let k = rect.height() / compositor::CANVAS_H;
        pc.rect_filled(rect.shrink(rect.height() * 0.25), 12.0 * k, Color32::from_black_alpha(200));
        pc.text(
            rect.center() - vec2(0.0, 40.0 * k),
            Align2::CENTER_CENTER,
            &screen.name,
            ui::font_m(110.0 * k),
            Color32::WHITE,
        );
        pc.text(
            rect.center() + vec2(0.0, 70.0 * k),
            Align2::CENTER_CENTER,
            format!("{} · {}×{} · {}", screen.output_name, screen.resolution[0], screen.resolution[1], screen.mode),
            ui::font_m(42.0 * k),
            Color32::from_gray(210),
        );
    }
}

impl PresenterApp {
    fn identifying(&self) -> bool {
        self.identify_until.is_some_and(|t| Instant::now() < t)
    }

    fn preview_target(&self) -> Option<ScreenConfig> {
        let s = &self.lib.settings;
        s.screens.iter().find(|x| x.id == s.preview_screen).or(s.screens.first()).cloned()
    }

    /// The right-hand preview shows whichever screen the output selector picked.
    pub(super) fn paint_preview(&self, p: &egui::Painter, rect: Rect, cx: PaintCtx) {
        p.rect_filled(rect, 0.0, Color32::BLACK);
        if self.preview_target().is_some_and(|s| s.keyed()) {
            // Keyed output: show transparency as a checkerboard.
            let r = self.preview_target().map(|s| compositor::fit_aspect(rect, s.aspect())).unwrap_or(rect);
            super::themes_ui::checkerboard(&p.with_clip_rect(r.intersect(p.clip_rect())), r);
        }
        match self.preview_target() {
            Some(screen) => paint_screen(p, rect, &screen, &self.live_look(), &self.live, cx, &clock_text(), self.identifying()),
            None => compositor::paint_audience(p, rect, &self.live, cx, &LayerSet::default(), Color32::BLACK, None),
        }
    }

    /// Output selector under the preview: screens grouped by Audience / Stage.
    pub(super) fn output_selector(&mut self, ui: &mut egui::Ui) {
        let current = self.preview_target().map(|s| s.name).unwrap_or_else(|| "No screens".into());
        let mut pick = None;
        let screens = self.lib.settings.screens.clone();
        let sel = self.lib.settings.preview_screen;
        ui.menu_button(RichText::new(current).font(ui::fonts::body_strong()), |ui| {
            ui.set_min_width(150.0);
            for (kind, title) in [(ScreenKind::Audience, "Audience"), (ScreenKind::Stage, "Stage")] {
                ui.label(RichText::new(title.to_uppercase()).font(ui::fonts::section_label()).color(theme().text_muted));
                for s in screens.iter().filter(|s| s.kind == kind) {
                    let text = if s.id == sel { format!("✔ {}", s.name) } else { format!("    {}", s.name) };
                    if ui.button(RichText::new(text).strong()).clicked() {
                        pick = Some(s.id);
                        ui.close();
                    }
                }
            }
        })
        .response
        .on_hover_text("Choose which output the preview shows");
        if let Some(id) = pick {
            self.lib.settings.preview_screen = id;
            self.mark_dirty();
        }
    }

    /// One OS window per enabled screen (audience group: Ctrl+1, stage group: Ctrl+2).
    pub(super) fn output_windows(&mut self, ctx: &egui::Context) {
        let cx = self.paint_ctx();
        let look = self.live_look();
        let clock = clock_text();
        let identify = self.identifying();
        let mut close_group: Option<ScreenKind> = None;
        for screen in self.lib.settings.screens.clone() {
            let enabled = match screen.kind {
                ScreenKind::Audience => self.audience_open,
                ScreenKind::Stage => self.stage_open,
            };
            if !enabled || matches!(screen.output, OutputKind::Ndi | OutputKind::Off) {
                continue;
            }
            let full = screen.output == OutputKind::FullScreen;
            let builder = ViewportBuilder::default()
                .with_title(format!("{} — {}", screen.name, if screen.kind == ScreenKind::Stage { "Stage" } else { "Audience" }))
                .with_inner_size(screen.size)
                .with_position(screen.pos)
                .with_decorations(!full)
                .with_fullscreen(full);
            let live = &self.live;
            let mut close = false;
            ctx.show_viewport_immediate(ViewportId::from_hash_of(("screen", screen.id)), builder, |ui, _class| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                paint_screen(ui.painter(), rect, &screen, &look, live, cx, &clock, identify);
                if ui.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            });
            if close {
                close_group = Some(screen.kind);
            }
        }
        match close_group {
            Some(ScreenKind::Audience) => self.audience_open = false,
            Some(ScreenKind::Stage) => self.stage_open = false,
            None => {}
        }
    }

    // -----------------------------------------------------------------
    // Screens → Configure Screens…
    // -----------------------------------------------------------------

    pub(super) fn screen_config_window(&mut self, ctx: &egui::Context) {
        if !self.screen_cfg_open {
            return;
        }
        let mut open = true;
        let mut settings = self.lib.settings.clone();
        if !settings.screens.iter().any(|s| s.id == self.screen_cfg_sel) {
            self.screen_cfg_sel = settings.screens.first().map(|s| s.id).unwrap_or(0);
        }
        let mut identify = false;
        let mut delete_screen: Option<u64> = None;
        let mut renamed: Option<(u64, String)> = None;
        let ndi_st = self.ndi_status(self.screen_cfg_sel);
        egui::Window::new("Screen Configuration")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([840.0, 600.0])
            .frame(egui::Frame::window(&ctx.global_style()))
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    // Left: screen lists
                    ui.vertical(|ui| {
                        ui.set_width(240.0);
                        let over_list = ui.ui_contains_pointer();
                        for (kind, title) in [(ScreenKind::Audience, "Audience"), (ScreenKind::Stage, "Stage")] {
                            ui.horizontal(|ui| {
                                let on = if kind == ScreenKind::Audience { &mut self.audience_open } else { &mut self.stage_open };
                                toggle_switch(ui, on);
                                ui.label(RichText::new(title).size(20.0).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(egui::Button::new(RichText::new("+").size(20.0)).frame(false)).on_hover_text("Add screen").clicked() {
                                        let id = settings.screens.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                                        let n = settings.screens.iter().filter(|s| s.kind == kind).count() + 1;
                                        settings.screens.push(ScreenConfig {
                                            id,
                                            name: format!("{title} {n}"),
                                            kind,
                                            ..Default::default()
                                        });
                                        self.screen_cfg_sel = id;
                                    }
                                });
                            });
                            egui::Frame::new().fill(theme().surface_inset).corner_radius(CornerRadius::same(RADIUS_MD as u8)).inner_margin(egui::Margin::same(SPACE_1 as i8)).show(ui, |ui| {
                                ui.set_min_size(vec2(240.0, 200.0));
                                for s in settings.screens.iter().filter(|s| s.kind == kind) {
                                    let sel = self.screen_cfg_sel == s.id;
                                    let (rect, r) = ui.allocate_exact_size(vec2(240.0, 44.0), Sense::click());
                                    if sel {
                                        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
                                    } else if r.hovered() {
                                        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(RADIUS_SM as u8), theme().surface_hover);
                                    }
                                    if self.rename.editing(rename::SCREEN, s.id) {
                                        let box_rect = Rect::from_min_size(rect.min + vec2(6.0, 3.0), vec2(rect.width() - 12.0, 22.0));
                                        if let Some(n) = self.rename.edit_box(ui, box_rect, rename::SCREEN, s.id, ui::font(14.0, Weight::SemiBold)) {
                                            renamed = Some((s.id, n));
                                        }
                                    } else {
                                        ui.painter().text(rect.min + vec2(10.0, 6.0), Align2::LEFT_TOP, &s.name, ui::font(14.0, Weight::SemiBold), theme().text_primary);
                                    }
                                    ui.painter().text(
                                        rect.min + vec2(10.0, 25.0),
                                        Align2::LEFT_TOP,
                                        format!("{} x {}", s.resolution[0], s.resolution[1]),
                                        ui::fonts::caption(),
                                        theme().text_muted,
                                    );
                                    if r.clicked() {
                                        // Clicking the already-selected screen renames it.
                                        self.rename.row_clicked(ui, rename::SCREEN, s.id, &s.name, sel);
                                        self.screen_cfg_sel = s.id;
                                    }
                                    if r.double_clicked() {
                                        self.rename.row_double_clicked();
                                    }
                                    if sel && over_list {
                                        self.rename.f2(ui, rename::SCREEN, s.id, &s.name);
                                    }
                                    r.context_menu(|ui| {
                                        if ui.button("Rename").clicked() {
                                            self.rename.start(rename::SCREEN, s.id, &s.name);
                                            ui.close();
                                        }
                                    });
                                }
                            });
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Identify:");
                            if ui.button("Screens").on_hover_text("Show each screen's name on its output for 4 seconds").clicked() {
                                identify = true;
                            }
                            if ui.button("Outputs").on_hover_text("Show each output's name and mode for 4 seconds").clicked() {
                                identify = true;
                            }
                        });
                    });
                    ui.separator();
                    // Right: selected screen
                    ui.vertical(|ui| {
                        let sel = self.screen_cfg_sel;
                        let Some(idx) = settings.screens.iter().position(|s| s.id == sel) else {
                            ui.label("Add a screen with +");
                            return;
                        };
                        let s = &mut settings.screens[idx];
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&s.name).size(20.0).strong());
                                ui.label(RichText::new(format!("{} x {}", s.resolution[0], s.resolution[1])).color(theme().text_muted));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                let mut c = s.screen_color.unwrap_or(Rgba::rgb(0, 0, 0)).to_color();
                                let r = ui.color_edit_button_srgba(&mut c);
                                let mut on = s.screen_color.is_some();
                                let changed = ui.checkbox(&mut on, "Screen Color").changed() | r.changed();
                                if changed || on != s.screen_color.is_some() {
                                    s.screen_color = on.then(|| Rgba::from_color(c));
                                }
                            });
                        });
                        egui::ComboBox::from_id_salt("screen_type").selected_text("Single").show_ui(ui, |ui| {
                            let _ = ui.selectable_label(true, "Single");
                            ui.add_enabled(false, egui::Button::selectable(false, "Grouped (not included yet)"));
                            ui.add_enabled(false, egui::Button::selectable(false, "Edge blend (not included yet)"));
                        });
                        // Output arrangement preview.
                        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
                        ui.painter().rect_filled(area, CornerRadius::same(RADIUS_LG as u8), theme().surface_inset);
                        let r = compositor::fit_aspect(area.shrink(14.0), s.aspect());
                        ui.painter().rect(r, CornerRadius::same(RADIUS_XS as u8), theme().surface_hover, Stroke::new(2.0, theme().text_secondary), StrokeKind::Inside);
                        let label = if s.output == OutputKind::Off { "No output".to_owned() } else { s.output_name.clone() };
                        ui.painter().text(r.center_top() + vec2(0.0, 18.0), Align2::CENTER_CENTER, label, ui::font(14.0, Weight::SemiBold), theme().text_primary);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, s.output.label(), ui::font_m(12.0), theme().text_muted);
                        ui.add_space(8.0);
                        ui.label(RichText::new(&s.output_name).font(ui::font(15.0, Weight::SemiBold)).color(theme().text_primary));
                        ui.horizontal(|ui| {
                            let w = ui.available_width();
                            ui.add_space((w - 4.0 * 82.0).max(0.0) * 0.5);
                            for (i, t) in ["Hardware", "Color", "Corner Pin", "Alpha Key"].iter().enumerate() {
                                let selected = self.screen_cfg_tab == i as u8;
                                let th = theme();
                                let b = egui::Button::new(RichText::new(*t).font(ui::font(12.0, Weight::SemiBold)).color(if selected { th.on_accent } else { th.text_muted }))
                                    .fill(if selected { th.accent } else { th.surface_tabs })
                                    .corner_radius(CornerRadius::same(RADIUS_MD as u8))
                                    .min_size(vec2(80.0, 26.0));
                                if ui.add(b).clicked() {
                                    self.screen_cfg_tab = i as u8;
                                }
                            }
                        });
                        egui::Frame::new()
                            .fill(theme().surface_chrome)
                            .stroke(Stroke::new(1.0, theme().border_subtle))
                            .corner_radius(CornerRadius::same(RADIUS_LG as u8))
                            .inner_margin(egui::Margin::same(SPACE_3 as i8))
                            .show(ui, |ui| {
                                ui.set_min_size(vec2(ui.available_width(), 180.0));
                                match self.screen_cfg_tab {
                                    0 => hardware_tab(ui, s, &ndi_st),
                                    1 => {
                                        egui::Grid::new("color_tab").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                                            ui.label("Brightness");
                                            ui.add(egui::Slider::new(&mut s.brightness, 0.1..=1.0));
                                            ui.end_row();
                                            ui.label("Tint");
                                            ui.horizontal(|ui| {
                                                let mut c = s.tint.to_color();
                                                if ui.color_edit_button_srgba(&mut c).changed() {
                                                    s.tint = Rgba::from_color(c);
                                                }
                                                ui.add(egui::Slider::new(&mut s.tint_amount, 0.0..=1.0).text("amount"));
                                            });
                                            ui.end_row();
                                        });
                                        if ui.button("Reset colour").clicked() {
                                            s.brightness = 1.0;
                                            s.tint_amount = 0.0;
                                        }
                                    }
                                    2 => {
                                        ui.label("Corner pin (keystone) warping is not included in this version.");
                                        ui.label(RichText::new("Use the projector's own keystone settings for now.").color(theme().text_muted));
                                    }
                                    _ => {
                                        alpha_tab(ui, s);
                                    }
                                }
                            });
                        ui.horizontal(|ui| {
                            ui.label("Screen name");
                            ui.text_edit_singleline(&mut s.name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Delete screen").clicked() {
                                    delete_screen = Some(sel);
                                }
                            });
                        });
                    });
                });
            });
        if identify {
            self.identify_until = Some(Instant::now() + std::time::Duration::from_secs(4));
        }
        self.rename.tick(ctx);
        if let Some((id, name)) = renamed {
            if let Some(s) = settings.screens.iter_mut().find(|s| s.id == id) {
                s.name = name;
            }
        }
        if let Some(id) = delete_screen {
            settings.screens.retain(|x| x.id != id);
        }
        if settings != self.lib.settings {
            self.mutate("screens", |l| l.settings = settings);
        }
        self.screen_cfg_open = open;
    }

    // -----------------------------------------------------------------
    // Screens → Edit Looks…
    // -----------------------------------------------------------------

    pub(super) fn looks_window(&mut self, ctx: &egui::Context) {
        if !self.looks_open {
            return;
        }
        let mut open = true;
        let mut settings = self.lib.settings.clone();
        if !settings.looks.iter().any(|l| l.id == self.looks_sel) {
            self.looks_sel = settings.live_look;
        }
        let mut identify = false;
        let mut close = false;
        egui::Window::new("Looks")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([560.0, 340.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(150.0);
                        let live_name = settings.looks.iter().find(|l| l.id == settings.live_look).map(|l| l.name.clone()).unwrap_or_default();
                        let (row, r) = ui.allocate_exact_size(vec2(150.0, 24.0), Sense::click());
                        ui.painter().rect_filled(row, CornerRadius::same(RADIUS_SM as u8), theme().surface_hover);
                        ui.painter().text(row.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, "Live", ui::fonts::body_strong(), theme().text_primary);
                        ui.painter().text(row.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, &live_name, ui::fonts::body(), theme().text_secondary);
                        if r.clicked() {
                            self.looks_sel = settings.live_look;
                        }
                        ui.horizontal(|ui| {
                            ui.label("Presets");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(egui::Button::new(RichText::new("+").size(18.0)).frame(false)).on_hover_text("New look").clicked() {
                                    let id = settings.looks.iter().map(|l| l.id).max().unwrap_or(0) + 1;
                                    settings.looks.push(Look { id, name: format!("Look {id}"), ..Default::default() });
                                    self.looks_sel = id;
                                }
                            });
                        });
                        for l in &settings.looks {
                            let r = ui.selectable_label(self.looks_sel == l.id, &l.name);
                            if r.clicked() {
                                self.looks_sel = l.id;
                            }
                            if r.double_clicked() {
                                settings.live_look = l.id;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let sel = self.looks_sel;
                        let Some(li) = settings.looks.iter().position(|l| l.id == sel) else { return };
                        let audience: Vec<(u64, String)> =
                            settings.screens.iter().filter(|s| s.kind == ScreenKind::Audience).map(|s| (s.id, s.name.clone())).collect();
                        let is_live = settings.live_look == sel;
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut settings.looks[li].name).font(ui::font_m(18.0)).desired_width(170.0));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Save").clicked() {
                                    close = true;
                                }
                                if ui.button("Enable Identify").clicked() {
                                    identify = true;
                                }
                                if ui.add_enabled(!is_live, egui::Button::new("Make Live")).clicked() {
                                    settings.live_look = sel;
                                }
                                if ui.add_enabled(settings.looks.len() > 1, egui::Button::new("Delete")).clicked() {
                                    settings.looks.remove(li);
                                    if settings.live_look == sel {
                                        settings.live_look = settings.looks[0].id;
                                    }
                                    self.looks_sel = settings.live_look;
                                }
                            });
                        });
                        if li >= settings.looks.len() {
                            return;
                        }
                        ui.add_space(6.0);
                        let look = &mut settings.looks[li];
                        egui::Grid::new("look_matrix").num_columns(audience.len() + 1).spacing([24.0, 10.0]).min_col_width(60.0).show(ui, |ui| {
                            ui.label("");
                            for (_, name) in &audience {
                                ui.label(RichText::new(name).strong());
                            }
                            ui.end_row();
                            ui.label("Mask");
                            for (sid, _) in &audience {
                                let mut layers = look.layers(*sid);
                                if let Some(v) = self.theme_button_cell(ui, ("mask", *sid), layers.mask, "Mask: a theme slide drawn over this screen, leaving its text box open") {
                                    layers.mask = v;
                                    look.screens.insert(*sid, layers);
                                }
                            }
                            ui.end_row();
                            let rows: [(&str, Option<Color32>, fn(&mut LayerSet) -> &mut bool); 5] = [
                                ("Props/Messages", None, |l| &mut l.props_messages),
                                ("Announcements", Some(theme().status_ok), |l| &mut l.announcements),
                                ("Slide", None, |l| &mut l.slide),
                                ("Media", None, |l| &mut l.media),
                                ("Video Input", None, |l| &mut l.video_input),
                            ];
                            for (i, (label, dot, field)) in rows.iter().enumerate() {
                                if i == 2 {
                                    ui.horizontal(|ui| {
                                        ui.label("Presentation");
                                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        ui::icons::paint(ui.painter(), ir, Icon::Target, 14.0, theme().accent_text);
                                    });
                                    for (sid, _) in &audience {
                                        let mut layers = look.layers(*sid);
                                        if let Some(v) = self.theme_button_cell(ui, ("pres", *sid), layers.theme, "Presentation: show every slide on this screen with this theme's look") {
                                            layers.theme = v;
                                            look.screens.insert(*sid, layers);
                                        }
                                    }
                                    ui.end_row();
                                }
                                ui.horizontal(|ui| {
                                    ui.label(*label);
                                    if let Some(c) = dot {
                                        let (dr, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 3.5, *c);
                                    }
                                });
                                for (sid, _) in &audience {
                                    let mut layers = look.layers(*sid);
                                    if ui.checkbox(field(&mut layers), "").changed() {
                                        look.screens.insert(*sid, layers);
                                    }
                                }
                                ui.end_row();
                            }
                        });
                        if audience.is_empty() {
                            ui.label("Add an audience screen in Screens → Configure Screens… first.");
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("Mask / Presentation: click to load a theme. Announcements = the timer overlay. Double-click a preset to make it live.").small().color(theme().text_muted));
                    });
                });
            });
        if identify {
            self.identify_until = Some(Instant::now() + std::time::Duration::from_secs(4));
        }
        if settings != self.lib.settings {
            self.mutate("looks", |l| l.settings = settings);
        }
        self.looks_open = open && !close;
    }
}

impl PresenterApp {
    /// A Looks-matrix button showing ⊘ or the chosen theme slide; opens a theme menu.
    fn theme_button_cell(&self, ui: &mut egui::Ui, salt: (&str, u64), current: Option<ThemeRef>, tip: &str) -> Option<Option<ThemeRef>> {
        let label = match current.and_then(|r| self.lib.theme_slide(r)) {
            Some((_, s)) => {
                let mut n: String = s.group.chars().take(9).collect();
                if s.group.chars().count() > 9 {
                    n.push('…');
                }
                n
            }
            None => "None".to_owned(),
        };
        let mut picked = None;
        ui.push_id(salt, |ui| {
            let r = ui.menu_button(RichText::new(label), |ui| {
                ui.set_min_width(160.0);
                if let Some(v) = self.theme_picker_menu(ui, current) {
                    picked = Some(v);
                }
            });
            let full = self.theme_ref_name(current).unwrap_or_else(|| "None".into());
            r.response.on_hover_text(format!("{tip}\nCurrent: {full}"));
        });
        picked
    }
}

fn alpha_tab(ui: &mut egui::Ui, s: &mut ScreenConfig) {
    if s.output != OutputKind::Ndi {
        ui.label("Alpha keying is available for NDI outputs. Set Output to NDI on the Hardware tab.");
        return;
    }
    ui.checkbox(&mut s.alpha_key, "Enable");
    ui.add_space(6.0);
    ui.add_enabled_ui(s.alpha_key, |ui| {
        egui::ComboBox::from_id_salt("alpha_mode").selected_text(s.alpha_mode.label()).width(180.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.alpha_mode, AlphaMode::Straight, "Straight");
            ui.selectable_value(&mut s.alpha_mode, AlphaMode::Premultiplied, "Premultiplied");
        });
    });
    ui.add_space(8.0);
    let note = if !s.alpha_key {
        "Off: the background is sent black."
    } else if s.alpha_mode == AlphaMode::Straight {
        "The background is transparent. Straight: colour (RGB) and transparency (alpha) are sent as separate channels."
    } else {
        "The background is transparent. Premultiplied: transparency is applied into the colour (RGB) channels."
    };
    ui.label(RichText::new(note).color(theme().text_muted));
    if s.alpha_key && s.screen_color.is_some() {
        ui.label(RichText::new("Screen Color is ignored while the alpha key is on.").small().color(theme().text_muted));
    }
}

fn hardware_tab(ui: &mut egui::Ui, s: &mut ScreenConfig, st: &super::ndi_out::NdiStatus) {
    ui.columns(2, |c| {
        c[0].label("Output");
        egui::ComboBox::from_id_salt("hw_output").selected_text(s.output.label()).width(c[0].available_width()).show_ui(&mut c[0], |ui| {
            for k in OutputKind::ALL {
                ui.selectable_value(&mut s.output, k, k.label());
            }
        });
        c[1].label("Output Target");
        egui::ComboBox::from_id_salt("hw_target").selected_text("Full").width(c[1].available_width()).show_ui(&mut c[1], |ui| {
            let _ = ui.selectable_label(true, "Full");
        });
    });
    ui.add_space(8.0);
    egui::Grid::new("hw_grid").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
        ui.label("Name:");
        ui.add(egui::TextEdit::singleline(&mut s.output_name).desired_width(210.0));
        ui.end_row();
        ui.label("Mode:");
        egui::ComboBox::from_id_salt("hw_mode").selected_text(s.mode.clone()).show_ui(ui, |ui| {
            for (m, res) in MODES {
                if ui.selectable_label(s.mode == m, m).clicked() {
                    s.mode = m.to_owned();
                    s.resolution = res;
                }
            }
        });
        ui.end_row();
        if matches!(s.output, OutputKind::Window | OutputKind::FullScreen) {
            ui.label("Position:");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.pos[0]).prefix("x "));
                ui.add(egui::DragValue::new(&mut s.pos[1]).prefix("y "));
                ui.label(RichText::new("(x = 1920 → second 1080p display)").small().color(theme().text_muted));
            });
            ui.end_row();
            ui.label("Size:");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut s.size[0]).range(160.0..=7680.0).prefix("w "));
                ui.add(egui::DragValue::new(&mut s.size[1]).range(90.0..=4320.0).prefix("h "));
            });
            ui.end_row();
        }
    });
    if s.output == OutputKind::Ndi {
        ui.add_space(6.0);
        match crate::ndi::runtime() {
            Err(_) => {
                ui.label(RichText::new("NDI Runtime not found").color(theme().status_live).strong());
                ui.label(RichText::new("Install the free NDI Runtime or NDI Tools from ndi.video, then restart Lumen Presenter.").color(theme().text_muted));
            }
            Ok(lib) => {
                ui.label(RichText::new(format!("NDI Runtime {}", lib.version)).small().color(theme().text_muted));
                if let Some(e) = &st.error {
                    ui.label(RichText::new(format!("Error: {e}")).color(theme().status_live));
                } else if st.running && st.cleared {
                    ui.label(
                        RichText::new(format!("\"{}\" is cleared (screen off) · still connected to {} receiver(s)", s.output_name, st.connections))
                            .color(theme().accent_text),
                    );
                    ui.label(RichText::new("Turning the screen off clears this NDI output instead of stopping it, so receivers stay connected.").small().color(theme().text_muted));
                } else if st.running {
                    let who = match st.connections {
                        0 => "no receivers yet".to_owned(),
                        1 => "1 receiver connected".to_owned(),
                        n => format!("{n} receivers connected"),
                    };
                    ui.label(RichText::new(format!("Streaming \"{}\" · {who} · {} frames sent", s.output_name, st.frames)).color(theme().text_primary));
                } else {
                    let key = if s.kind == ScreenKind::Stage { "Stage (Ctrl+2)" } else { "Audience (Ctrl+1)" };
                    ui.label(RichText::new(format!("Turn on {key} to start streaming this screen.")).color(theme().text_muted));
                }
            }
        }
    }
}

/// iOS-style on/off switch.
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let bg = if *on { theme().accent } else { over(theme().surface_raised, theme().border_strong) };
    ui.painter().rect_filled(rect, 10.0, bg);
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, if *on { theme().on_accent } else { Color32::WHITE });
    widgets::focus_ring(ui, &r, rect, 10.0);
    r.on_hover_text(if *on { "Enabled — click to disable" } else { "Disabled — click to enable" })
}
