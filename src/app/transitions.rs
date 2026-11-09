//! Transition controls (Cut / Fade / Advanced) under the slide grid and the
//! media bin, and the Advanced transition picker.

use super::*;

/// Accent colours of the two controls, as in the original.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TransTarget {
    Slides,
    Media,
}

impl PresenterApp {
    pub(super) fn trans_setting(&self, target: TransTarget) -> TransitionSetting {
        match target {
            TransTarget::Slides => self.lib.settings.slide_trans,
            TransTarget::Media => self.lib.settings.media_trans,
        }
    }

    /// Transition used for slides going live / clearing.
    pub(super) fn slide_transition(&self) -> (TransitionKind, f32) {
        self.lib.settings.slide_trans.effective()
    }

    /// Transition used for backgrounds / media.
    pub(super) fn media_transition(&self) -> (TransitionKind, f32) {
        self.lib.settings.media_trans.effective()
    }

    fn set_trans(&mut self, target: TransTarget, value: TransitionSetting, key: &str) {
        if value != self.trans_setting(target) {
            self.mutate(key, |l| match target {
                TransTarget::Slides => l.settings.slide_trans = value,
                TransTarget::Media => l.settings.media_trans = value,
            });
        }
    }

    /// `[Cut] [Fade] [Advanced]  0.3s ───○───` (or "Choose…" in Advanced).
    pub(super) fn transition_control(&mut self, ui: &mut egui::Ui, target: TransTarget) {
        let mut t = self.trans_setting(target);
        ui.spacing_mut().item_spacing.x = 6.0;
        // A segmented control: the mode in use is the tinted segment.
        let modes = [TransMode::Cut, TransMode::Fade, TransMode::Advanced];
        let anchor = ui.cursor().min;
        let current = modes.iter().position(|m| *m == t.mode).unwrap_or(0);
        let id = match target {
            TransTarget::Slides => "trans_slides",
            TransTarget::Media => "trans_media",
        };
        // Media drawer uses the bridge (purple) tokens; the slide grid keeps the accent.
        let (tint, tint_ink) = match target {
            TransTarget::Slides => (theme().accent_tint, theme().accent_text),
            TransTarget::Media => (theme().group_bridge_bar, theme().group_bridge),
        };
        if let Some(i) = widgets::segmented_tinted(
            ui,
            id,
            &[
                (Icon::Cols, "Cut — no transition"),
                (Icon::Layers, "Fade"),
                (Icon::Sliders, "Advanced — choose a custom transition"),
            ],
            current,
            tint,
            tint_ink,
        ) {
            t.mode = modes[i];
            if modes[i] == TransMode::Advanced {
                self.open_picker(target, Rect::from_min_size(pos2(anchor.x, ui.min_rect().center().y - 17.0), vec2(98.0, 34.0)));
            }
        }
        ui.add_space(SPACE_1);
        match t.mode {
            TransMode::Cut => {}
            TransMode::Fade => {
                widgets::tabular_label(ui, &format!("{:.1}s", t.secs), ui::fonts::caption(), theme().text_secondary);
                let mut secs = t.secs;
                if ui.add(egui::Slider::new(&mut secs, 0.0..=5.0).show_value(false)).on_hover_text("Transition time").changed() {
                    t.secs = (secs * 10.0).round() / 10.0;
                }
            }
            TransMode::Advanced => {
                let label = format!("{}…", t.advanced.label());
                let r = ui.add(egui::Button::new(RichText::new(label).size(12.5)).frame(false)).on_hover_text("Choose a transition");
                if r.clicked() {
                    if self.trans_picker == Some(target) {
                        self.trans_picker = None;
                    } else {
                        self.open_picker(target, r.rect);
                    }
                }
            }
        }
        let key = match target {
            TransTarget::Slides => "slide_trans",
            TransTarget::Media => "media_trans",
        };
        self.set_trans(target, t, key);
    }

    fn open_picker(&mut self, target: TransTarget, anchor: Rect) {
        self.trans_picker = Some(target);
        self.trans_anchor = anchor.left_top();
    }

    /// Advanced transition picker: Favorites, Recents and All on the left,
    /// a live preview with the star and the duration on the right.
    pub(super) fn transition_picker(&mut self, ctx: &egui::Context) {
        let Some(target) = self.trans_picker else { return };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.trans_picker = None;
            return;
        }
        let mut t = self.trans_setting(target);
        let mut favorites = self.lib.settings.transition_favorites.clone();
        let mut recents = self.lib.settings.transition_recents.clone();
        let phase = (self.start.elapsed().as_secs_f32() / 2.2).fract();
        let size = vec2(900.0, 340.0);
        let screen = ctx.content_rect();
        let pos = pos2(
            (self.trans_anchor.x - 330.0).clamp(screen.min.x + 4.0, screen.max.x - size.x - 4.0),
            (self.trans_anchor.y - size.y - 6.0).max(screen.min.y + 80.0),
        );
        let mut picked: Option<TransitionKind> = None;
        let area = egui::Area::new(egui::Id::new("trans_picker")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme().surface_raised)
                .stroke(Stroke::new(1.0, over(theme().surface_raised, theme().border_strong)))
                .shadow(widgets::popup_shadow())
                .show(ui, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        // Left: lists
                        ui.vertical(|ui| {
                            ui.set_width(520.0);
                            ui.horizontal(|ui| {
                                ui.add_space(270.0);
                                ui.spacing_mut().item_spacing.x = 8.0;
                                egui::ComboBox::from_id_salt("trans_cat").selected_text(self.trans_cat).width(70.0).show_ui(ui, |ui| {
                                    for c in ["All", "Fades", "Wipes", "Moves", "Zooms"] {
                                        ui.selectable_value(&mut self.trans_cat, c, c);
                                    }
                                });
                                ui.add(egui::TextEdit::singleline(&mut self.trans_filter).hint_text("Filter…").desired_width(140.0));
                            });
                            let filter = self.trans_filter.to_lowercase();
                            let cat = self.trans_cat;
                            let visible = |k: &TransitionKind| {
                                (cat == "All" || k.category() == cat) && (filter.is_empty() || k.label().to_lowercase().contains(&filter))
                            };
                            egui::ScrollArea::vertical().id_salt("trans_lists").max_height(size.y - 30.0).auto_shrink([false, false]).show(ui, |ui| {
                                section_bar(ui, "Favorites", None);
                                let favs: Vec<TransitionKind> = favorites.iter().copied().filter(|k| visible(k)).collect();
                                if favs.is_empty() {
                                    empty_note(ui, "No Favorite Transitions", Some("Click the star to favorite a transition"));
                                } else {
                                    thumb_grid(ui, &favs, t.advanced, phase, &mut picked);
                                }
                                if section_bar(ui, "Recents", Some("Clear")) {
                                    recents.clear();
                                }
                                let rec: Vec<TransitionKind> = recents.iter().copied().filter(|k| visible(k)).collect();
                                if rec.is_empty() {
                                    empty_note(ui, "No Recent Transitions", None);
                                } else {
                                    thumb_grid(ui, &rec, t.advanced, phase, &mut picked);
                                }
                                section_bar(ui, "All", None);
                                let all: Vec<TransitionKind> = TransitionKind::ALL.iter().copied().filter(|k| visible(k)).collect();
                                thumb_grid(ui, &all, t.advanced, phase, &mut picked);
                            });
                        });
                        ui.painter().line_segment(
                            [ui.cursor().min, ui.cursor().min + vec2(0.0, size.y)],
                            Stroke::new(1.0, theme().border_strong),
                        );
                        // Right: preview + settings
                        ui.vertical(|ui| {
                            ui.set_width(size.x - 520.0);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let w = ui.available_width();
                                let fav = favorites.contains(&t.advanced);
                                ui.add_space(w * 0.5 - 50.0);
                                ui.label(RichText::new(t.advanced.label()).size(15.0).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(10.0);
                                    if widgets::icon_button(ui, Icon::Star, if fav { "Favorite. Click to remove" } else { "Add to favorites" }, fav, 30.0).clicked() {
                                        if fav {
                                            favorites.retain(|k| *k != t.advanced);
                                        } else {
                                            favorites.push(t.advanced);
                                        }
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            let w = ui.available_width() - 40.0;
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), Sense::hover());
                                compositor::paint_transition_demo(ui.painter(), rect, t.advanced, phase);
                            });
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                ui.label("Duration");
                                ui.add(egui::Slider::new(&mut t.secs, 0.1..=5.0).suffix(" s").fixed_decimals(1));
                            });
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let which = match target {
                                    TransTarget::Slides => "slides",
                                    TransTarget::Media => "media (backgrounds and video)",
                                };
                                ui.label(RichText::new(format!("Applies to {which}.")).size(11.5).color(theme().text_muted));
                            });
                        });
                    });
                });
        });
        if let Some(k) = picked {
            t.advanced = k;
            t.mode = TransMode::Advanced;
            recents.retain(|x| *x != k);
            recents.insert(0, k);
            recents.truncate(8);
        }
        let key = match target {
            TransTarget::Slides => "slide_trans",
            TransTarget::Media => "media_trans",
        };
        self.set_trans(target, t, key);
        if favorites != self.lib.settings.transition_favorites || recents != self.lib.settings.transition_recents {
            self.mutate("trans_lists", |l| {
                l.settings.transition_favorites = favorites;
                l.settings.transition_recents = recents;
            });
        }
        // Click outside closes (but not on the control that opened it).
        if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() {
            let near_anchor = ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| Rect::from_min_size(self.trans_anchor - vec2(90.0, 6.0), vec2(220.0, 30.0)).contains(p));
            if !near_anchor {
                self.trans_picker = None;
            }
        }
        ctx.request_repaint();
    }
}


/// Section header bar; returns true when the optional right-hand link is clicked.
fn section_bar(ui: &mut egui::Ui, title: &str, link: Option<&str>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme().surface_inset);
    ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, title, ui::font_m(14.0), theme().text_primary);
    let Some(link) = link else { return false };
    let lr = Rect::from_min_max(pos2(rect.max.x - 50.0, rect.min.y), rect.max);
    let r = ui.interact(lr, ui.scope_id().with(("section_link", title)), Sense::click());
    ui.painter().text(lr.center(), Align2::CENTER_CENTER, link, ui::font_m(12.0), if r.hovered() { theme().text_primary } else { theme().text_muted });
    r.clicked()
}

fn empty_note(ui: &mut egui::Ui, title: &str, sub: Option<&str>) {
    let h = if sub.is_some() { 64.0 } else { 42.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().text(rect.center_top() + vec2(0.0, 20.0), Align2::CENTER_CENTER, title, ui::font_m(14.0), theme().text_muted);
    if let Some(s) = sub {
        ui.painter().text(rect.center_top() + vec2(0.0, 44.0), Align2::CENTER_CENTER, s, ui::font_m(12.0), theme().text_muted);
    }
}

fn thumb_grid(ui: &mut egui::Ui, kinds: &[TransitionKind], selected: TransitionKind, phase: f32, picked: &mut Option<TransitionKind>) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
        ui.add_space(6.0);
        for k in kinds {
            let (rect, r) = ui.allocate_exact_size(vec2(112.0, 82.0), Sense::click());
            let thumb = Rect::from_min_size(rect.min, vec2(112.0, 63.0));
            // Thumbnails animate only while hovered or selected, like a live preview.
            let ph = if r.hovered() || *k == selected { phase } else { 0.5 };
            compositor::paint_transition_demo(ui.painter(), thumb, *k, ph);
            if *k == selected {
                ui.painter().rect_stroke(thumb, 0.0, Stroke::new(2.0, theme().accent), StrokeKind::Outside);
            }
            ui.painter().text(pos2(rect.min.x, thumb.max.y + 10.0), Align2::LEFT_CENTER, k.label(), ui::font_m(12.5), theme().text_primary);
            if r.clicked() {
                *picked = Some(*k);
            }
        }
    });
    ui.add_space(6.0);
}
