//! Search popup (magnifier button or Ctrl+F), like the original's: a
//! "Library" field, a source switch, and a list of presentations with their
//! library folder on the right. Also searches Bible text.

use super::*;

impl PresenterApp {
    pub(super) fn search_window(&mut self, ctx: &egui::Context) {
        if !self.search_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.search_open = false;
            return;
        }
        let mut pick: Option<SearchPick> = None;
        let area = egui::Area::new(egui::Id::new("search_popup"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, -40.0])
            .show(ctx, |ui| {
                widgets::popup_frame()
                    .inner_margin(egui::Margin::same(SPACE_2 as i8))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            ui::icons::paint(ui.painter(), ir, Icon::Search, 18.0, theme().text_muted);
                            let hint = if self.search_bible { "Bible" } else { "Library" };
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .hint_text(hint)
                                    .font(ui::font_m(16.0))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(260.0),
                            );
                            if self.search_focus {
                                r.request_focus();
                                self.search_focus = false;
                            }
                            if r.changed() && self.search_bible {
                                self.start_bible_search();
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                pick = Some(SearchPick::First);
                            }
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.add_space(110.0);
                            if source_icon(ui, Icon::Slides, "Library", !self.search_bible).clicked() {
                                self.search_bible = false;
                            }
                            if source_icon(ui, Icon::Bible, "Bible text (main translation)", self.search_bible).clicked() {
                                self.search_bible = true;
                                self.start_bible_search();
                            }
                        });
                        ui.add_space(2.0);
                        egui::ScrollArea::vertical().id_salt("search_list").max_height(360.0).auto_shrink([false, false]).show(ui, |ui| {
                            if self.search_bible {
                                self.bible_results(ui, &mut pick);
                            } else {
                                self.library_results(ui, &mut pick);
                            }
                        });
                    });
            });
        // Click outside closes the popup.
        if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() {
            let over_toolbar_button = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.x < 64.0 && p.y < 76.0 && p.y > 26.0);
            if !over_toolbar_button {
                self.search_open = false;
            }
        }
        if let Some(p) = pick {
            self.apply_search_pick(p);
        }
    }

    fn library_results(&self, ui: &mut egui::Ui, pick: &mut Option<SearchPick>) {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() && row(ui, "-- Blank --", "Default", false, false).clicked() {
            *pick = Some(SearchPick::Blank);
        }
        let mut list: Vec<&Presentation> = self.lib.presentations.iter().collect();
        list.sort_by_key(|p| p.name.to_lowercase());
        for p in list {
            let title_hit = q.is_empty() || p.name.to_lowercase().contains(&q);
            let text_hit = !title_hit && p.slides.iter().any(|s| s.text.to_lowercase().contains(&q));
            if !title_hit && !text_hit {
                continue;
            }
            let folder = match p.kind {
                PresentationKind::Song => "Songs",
                PresentationKind::Presentation => "Presentations",
                PresentationKind::Scripture => "Scripture",
                PresentationKind::Theme => "Themes",
            };
            let r = row(ui, &p.name, folder, self.sel_pres == Some(p.id), true);
            r.dnd_set_drag_payload(DragPres(p.id));
            let r = if text_hit { r.on_hover_text("Matched in the slide text") } else { r };
            if r.clicked() {
                *pick = Some(SearchPick::Presentation(p.id));
            }
        }
    }

    fn bible_results(&self, ui: &mut egui::Ui, pick: &mut Option<SearchPick>) {
        let primary = self.selected_translations().first().cloned();
        if self.search_query.trim().chars().count() < 3 {
            ui.label(RichText::new("Type at least 3 letters to search the Bible.").color(theme().text_muted));
            return;
        }
        if self.search_bible_rx.is_some() {
            ui.spinner();
        }
        for (vr, text) in &self.search_bible_results {
            let label = vr.label(primary.as_deref());
            let r = row(ui, text, &label, false, false);
            if r.clicked() {
                *pick = Some(SearchPick::Verse(*vr));
            }
        }
    }

    fn start_bible_search(&mut self) {
        let q = self.search_query.trim().to_owned();
        if q.chars().count() < 3 {
            self.search_bible_results.clear();
            return;
        }
        if let Some(t) = self.selected_translations().first().cloned() {
            let (tx, rx) = crossbeam_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send(t.search(&q, 150));
            });
            self.search_bible_rx = Some(rx);
        }
    }

    /// Called every frame from `tick`.
    pub(super) fn poll_search(&mut self) {
        if let Some(rx) = &self.search_bible_rx {
            if let Ok(r) = rx.try_recv() {
                self.search_bible_results = r;
                self.search_bible_rx = None;
            }
        }
    }

    fn apply_search_pick(&mut self, p: SearchPick) {
        let p = match p {
            SearchPick::First => {
                let q = self.search_query.trim().to_lowercase();
                if self.search_bible {
                    match self.search_bible_results.first() {
                        Some((vr, _)) => SearchPick::Verse(*vr),
                        None => return,
                    }
                } else {
                    let mut list: Vec<&Presentation> = self.lib.presentations.iter().filter(|p| p.name.to_lowercase().contains(&q)).collect();
                    list.sort_by_key(|p| p.name.to_lowercase());
                    match list.first() {
                        Some(p) => SearchPick::Presentation(p.id),
                        None => return,
                    }
                }
            }
            other => other,
        };
        match p {
            SearchPick::Blank => self.new_presentation(PresentationKind::Presentation),
            SearchPick::Presentation(id) => {
                self.sel_pres = Some(id);
                self.sel_slide = 0;
                if self.mode == Mode::Bible || self.mode == Mode::Reflow {
                    self.mode = Mode::Show;
                }
            }
            SearchPick::Verse(vr) => {
                self.bible.book = vr.book;
                self.bible.chapter = vr.chapter;
                self.bible.sel = Some((vr.start, vr.end));
                self.mode = Mode::Bible;
                self.rebuild_scripture();
            }
            SearchPick::First => {}
        }
        self.search_open = false;
    }
}

#[derive(Clone, Copy)]
pub(super) enum SearchPick {
    First,
    Blank,
    Presentation(u64),
    Verse(VerseRef),
}

fn row(ui: &mut egui::Ui, left: &str, right: &str, selected: bool, draggable: bool) -> egui::Response {
    let sense = if draggable { Sense::click_and_drag() } else { Sense::click() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), sense);
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if selected {
        p.rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().accent_tint);
    } else if r.hovered() {
        p.rect_filled(rect, CornerRadius::same(RADIUS_SM as u8), theme().surface_hover);
    }
    let right_g = p.layout_no_wrap(right.to_owned(), ui::font_m(13.0), theme().text_muted);
    let rw = right_g.size().x.min(rect.width() * 0.4);
    let right_x = rect.max.x - 6.0 - rw;
    let left_clip = Rect::from_min_max(rect.min, pos2(right_x - 6.0, rect.max.y));
    p.with_clip_rect(left_clip).text(rect.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, left, ui::font_m(14.0), theme().text_primary);
    p.with_clip_rect(Rect::from_min_max(pos2(right_x, rect.min.y), rect.max)).galley(
        pos2(right_x, rect.center().y - right_g.size().y * 0.5),
        right_g,
        theme().text_muted,
    );
    r
}

fn source_icon(ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool) -> egui::Response {
    widgets::icon_button(ui, icon, tip, on, 34.0)
}
