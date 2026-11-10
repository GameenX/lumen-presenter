//! Bible browser: any number of translations, side-by-side output,
//! reference entry, search, import and rename dialogs.

use super::*;

impl PresenterApp {
    pub(super) fn selected_translations(&self) -> Vec<Arc<BibleTranslation>> {
        self.lib
            .settings
            .bible_selection
            .iter()
            .filter_map(|id| self.translations.iter().find(|t| t.id == *id).cloned())
            .collect()
    }

    /// Build the scripture slides for the current selection (all chosen translations).
    pub(super) fn rebuild_scripture(&mut self) {
        let sel = self.selected_translations();
        let (Some(primary), Some((a, b))) = (sel.first(), self.bible.sel) else {
            self.bible.slides.clear();
            return;
        };
        let r = VerseRef {
            book: self.bible.book,
            chapter: self.bible.chapter,
            start: a.min(b),
            end: a.max(b),
        };
        let verses = primary.range(&r);
        let per = self.lib.settings.verses_per_slide.max(1) as usize;
        let look = self.bible_look();
        let style = look.verse.clone();
        let abbrevs: Vec<&str> = sel.iter().map(|t| t.abbrev.as_str()).collect();
        let with_version = self.lib.settings.bible_cite_version;
        let mut slides = Vec::new();
        let mut cites = Vec::new();
        for chunk in verses.chunks(per) {
            let first = chunk[0].number;
            let last = chunk[chunk.len() - 1].number;
            let join = |t: &BibleTranslation| -> String {
                (first..=last)
                    .filter_map(|v| t.verse(r.book, r.chapter, v).map(|x| (v, x)))
                    .map(|(v, x)| {
                        if per > 1 {
                            format!("{v} {x}")
                        } else {
                            x.to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let sub = VerseRef {
                start: first,
                end: last,
                ..r
            };
            let reference = sub.label(Some(primary));
            let cite = if with_version { format!("{reference} · {}", abbrevs.join(" | ")) } else { reference.clone() };
            // The theme's elements, with the cite box showing this slide's reference.
            let mut elements = look.elements.clone();
            if let Some(e) = elements.get_mut(look.cite) {
                e.text = cite;
            }
            slides.push(LiveSlide {
                text: join(primary),
                footer: String::new(),
                parallel: sel.iter().skip(1).map(|t| join(t)).collect(),
                style: style.clone(),
                notes: String::new(),
                source: Some((SCRIPTURE_SOURCE, slides.len())),
                elements,
                ..Default::default()
            });
            cites.push(reference);
        }
        self.bible.slides = slides;
        self.bible.cites = cites;
        self.bible.background = look.background;
    }

    pub(super) fn bible_panel(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        // Rebuild every time the view is drawn so edits to the scripture theme show at once.
        self.rebuild_scripture();
        let mut rebuild = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(185.0);
                rebuild |= self.translations_column(ui, avail.y);
                ui.add_space(8.0);
                rebuild |= self.passage_column(ui, avail.y);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                rebuild |= self.verses_column(ui);
            });
        });
        if rebuild {
            self.rebuild_scripture();
        }
    }

    fn translations_column(&mut self, ui: &mut egui::Ui, height: f32) -> bool {
        let top = ui.cursor().min;
        section_header(ui, "TRANSLATIONS");
        // Dropdown showing the translations in use; the full picker lives in its popup.
        let current = {
            let sel = self.selected_translations();
            if sel.is_empty() {
                "None selected".to_owned()
            } else {
                sel.iter()
                    .enumerate()
                    .map(|(i, t)| if i == 0 { format!("{} ★", t.abbrev) } else { t.abbrev.clone() })
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
        };
        let button = ui
            .add_sized(
                [180.0, 26.0],
                egui::Button::new(RichText::new(format!("{current}  ⏷")).strong()).truncate(),
            )
            .on_hover_text("Choose translations, import a Bible");
        let changed = egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(260.0)
            .show(|ui| self.translations_menu(ui, height))
            .map_or(false, |r| r.inner);
        let bottom = ui.cursor().min.y;
        self.focus_pane(ui, pane_rect(ui, top.y, bottom), Pane::BibleTranslations);
        changed
    }

    /// Contents of the translations dropdown: tickable list, import button and help text.
    fn translations_menu(&mut self, ui: &mut egui::Ui, height: f32) -> bool {
        ui.set_width(260.0);
        ui.label(
            RichText::new(
                "Tick any number to show them side by side. The first ticked (★) is the main one.",
            )
            .small()
            .color(theme().text_muted),
        );
        ui.add_space(4.0);
        let mut toggle: Option<i64> = None;
        let mut delete: Option<i64> = None;
        let mut make_primary: Option<i64> = None;
        let mut rename: Option<(i64, String, String)> = None;
        let mut picked: Option<i64> = None;
        let tr_sel = self.bible.tr_sel;
        // Row whose options are open, shown inline: a context menu inside this
        // popup would close the popup itself. The bool is "delete armed".
        let opts_id = ui.make_persistent_id("tr_row_options");
        let mut opts: Option<(i64, bool)> = ui.data(|d| d.get_temp(opts_id));
        egui::ScrollArea::vertical()
            .id_salt("tr")
            .max_height(height * 0.55)
            .show(ui, |ui| {
                for t in &self.translations {
                    let pos = self
                        .lib
                        .settings
                        .bible_selection
                        .iter()
                        .position(|&s| s == t.id);
                    let mut on = pos.is_some();
                    // Row fill painted behind the row once its size is known.
                    let fill = ui.painter().add(egui::Shape::Noop);
                    let row = ui.horizontal(|ui| {
                        if ui.checkbox(&mut on, "").changed() {
                            toggle = Some(t.id);
                            picked = Some(t.id);
                        }
                        let label = match pos {
                            Some(0) => RichText::new(format!("{} ★", t.abbrev))
                                .strong()
                                .color(theme().accent_text),
                            Some(_) => RichText::new(&t.abbrev).strong(),
                            None => RichText::new(&t.abbrev),
                        };
                        let r = ui
                            .add(egui::Label::new(label).sense(Sense::click()))
                            .on_hover_text(format!(
                                "{}\n{} books · {} verses\nRight-click for options",
                                t.name,
                                t.books.len(),
                                t.verse_count()
                            ));
                        if r.clicked() || r.secondary_clicked() {
                            picked = Some(t.id);
                        }
                        if r.secondary_clicked() {
                            opts = match opts {
                                Some((id, _)) if id == t.id => None,
                                _ => Some((t.id, false)),
                            };
                        }
                        ui.add(
                            egui::Label::new(RichText::new(&t.name).small().color(theme().text_muted))
                                .truncate(),
                        );
                    });
                    if tr_sel == Some(t.id) {
                        ui.painter().set(fill, egui::Shape::rect_filled(row.response.rect.expand2(vec2(2.0, 1.0)), 3.0, theme().surface_hover));
                    }
                    if let Some((id, armed)) = opts.filter(|(id, _)| *id == t.id) {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(22.0);
                            if pos != Some(0) && ui.small_button("Make main").clicked() {
                                make_primary = Some(id);
                                opts = None;
                            }
                            if ui.small_button("Rename…").clicked() {
                                rename = Some((id, t.name.clone(), t.abbrev.clone()));
                                opts = None;
                            }
                            if armed {
                                let b = egui::Button::new(RichText::new("Confirm delete").small().color(egui::Color32::WHITE))
                                    .fill(egui::Color32::from_rgb(170, 45, 45));
                                if ui.add(b).clicked() {
                                    delete = Some(id);
                                    opts = None;
                                }
                                if ui.small_button("Cancel").clicked() {
                                    opts = Some((id, false));
                                }
                            } else if ui.small_button("Delete").clicked() {
                                opts = Some((id, true));
                            }
                        });
                        ui.add_space(2.0);
                    }
                }
                if self.translations.is_empty() {
                    ui.label("Loading…");
                }
            });
        ui.data_mut(|d| match opts {
            Some(o) => {
                d.insert_temp(opts_id, o);
            }
            None => d.remove::<(i64, bool)>(opts_id),
        });
        if picked.is_some() {
            self.bible.tr_sel = picked;
        }
        let mut changed = false;
        if let Some(id) = toggle {
            let sel = &mut self.lib.settings.bible_selection;
            if let Some(i) = sel.iter().position(|&s| s == id) {
                sel.remove(i);
            } else {
                sel.push(id);
            }
            changed = true;
        }
        if let Some(id) = make_primary {
            let sel = &mut self.lib.settings.bible_selection;
            sel.retain(|&s| s != id);
            sel.insert(0, id);
            changed = true;
        }
        if changed {
            self.mark_dirty();
        }
        if rename.is_some() {
            self.bible.rename = rename;
        }
        if let Some(id) = delete {
            self.store.send(StoreCmd::DeleteTranslation(id));
        }
        ui.add_space(6.0);
        if ui
            .add_sized(
                [ui.available_width(), 28.0],
                egui::Button::new(RichText::new("Import Bible…").strong()),
            )
            .clicked()
        {
            if let Some(paths) = rfd::FileDialog::new()
                .set_title("Choose Bible file(s) — several USFM files make one translation")
                .add_filter(
                    "Bible files",
                    &["txt", "tsv", "csv", "xml", "osis", "usfm", "sfm", "ptx"],
                )
                .add_filter("All files", &["*"])
                .pick_files()
            {
                if !paths.is_empty() {
                    self.bible.import = Some(ImportDialog::from_paths(paths));
                }
            }
        }
        ui.label(
            RichText::new("Plain text (Book 1:1 text, columns or chapter blocks), TSV/CSV, Zefania, OpenSong, OSIS and USFM.")
                .small()
                .color(theme().text_muted),
        );
        changed
    }

    fn passage_column(&mut self, ui: &mut egui::Ui, height: f32) -> bool {
        let mut rebuild = false;
        let top = ui.cursor().min.y;
        section_header(ui, "BOOKS");
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.bible.reference)
                .hint_text("e.g. John 3:16-17 then Enter")
                .desired_width(165.0),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let t = self
                .selected_translations()
                .first()
                .cloned()
                .or_else(|| self.translations.first().cloned());
            if let Some(t) = t {
                match bible::parse_reference(&self.bible.reference, &t) {
                    Some(vr) => {
                        self.bible.book = vr.book;
                        self.bible.chapter = vr.chapter;
                        let last = t
                            .book(vr.book)
                            .and_then(|b| b.chapter(vr.chapter))
                            .map(|c| c.last_verse())
                            .unwrap_or(1);
                        self.bible.sel = Some((vr.start, vr.end.min(last.max(vr.start))));
                        rebuild = true;
                    }
                    None => self.notify("Reference not recognised"),
                }
            }
        }
        ui.add_space(4.0);
        let primary = self.selected_translations().first().cloned();
        egui::ScrollArea::vertical()
            .id_salt("books")
            .max_height(height * 0.4)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let numbers: Vec<(u16, String)> = match &primary {
                    Some(t) if !t.books.is_empty() => {
                        t.books.iter().map(|b| (b.number, b.name.clone())).collect()
                    }
                    _ => (1..=66u16)
                        .map(|n| (n, bible::canonical_name(n).to_owned()))
                        .collect(),
                };
                for (n, name) in numbers {
                    if ui.selectable_label(self.bible.book == n, name).clicked() {
                        self.bible.book = n;
                        self.bible.chapter = primary
                            .as_ref()
                            .and_then(|t| t.book(n))
                            .and_then(|b| b.chapters.first())
                            .map(|c| c.number)
                            .unwrap_or(1);
                        self.bible.sel = None;
                        rebuild = true;
                    }
                }
            });
        ui.add_space(4.0);
        let split = ui.cursor().min.y;
        self.focus_pane(ui, pane_rect(ui, top, split - 2.0), Pane::BibleBooks);
        section_header(ui, "CHAPTER");
        let chapters: Vec<u16> = primary
            .as_ref()
            .and_then(|t| t.book(self.bible.book))
            .map(|b| b.chapters.iter().map(|c| c.number).collect())
            .unwrap_or_default();
        // Scrolls once the chapter grid is taller than the space left in the column.
        egui::ScrollArea::vertical()
            .id_salt("chapters")
            .max_height((ui.available_height() - 4.0).max(60.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for c in chapters {
                        let b = egui::Button::new(c.to_string())
                            .selected(c == self.bible.chapter)
                            .min_size(vec2(30.0, 22.0));
                        if ui.add(b).clicked() {
                            self.bible.chapter = c;
                            self.bible.sel = None;
                            rebuild = true;
                        }
                    }
                });
            });
        let bottom = ui.max_rect().max.y;
        self.focus_pane(ui, pane_rect(ui, split + 2.0, bottom), Pane::BibleChapters);
        rebuild
    }

    fn verses_column(&mut self, ui: &mut egui::Ui) -> bool {
        let mut rebuild = false;
        let primary = self.selected_translations().first().cloned();
        let title = VerseRef {
            book: self.bible.book,
            chapter: self.bible.chapter,
            start: 1,
            end: u16::MAX,
        }
        .label(primary.as_deref());
        // ---- Verses: chapter text, selection and word search ----
        let top = ui.cursor().min.y;
        section_header(ui, "VERSES");
        ui.label(RichText::new(title).size(17.0).strong());
        let results_h = if self.bible.results.is_empty() { 0.0 } else { 116.0 };
        let list_h = (ui.available_height() - 400.0 - results_h).max(120.0);
        let shift = ui.input(|i| i.modifiers.shift);
        let mut show_now = false;
        egui::ScrollArea::vertical()
            .id_salt("verses")
            .max_height(list_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let chapter = primary
                    .as_ref()
                    .and_then(|t| t.book(self.bible.book))
                    .and_then(|b| b.chapter(self.bible.chapter));
                match chapter {
                    Some(ch) => {
                        for v in &ch.verses {
                            let in_sel = self
                                .bible
                                .sel
                                .is_some_and(|(a, b)| v.number >= a.min(b) && v.number <= a.max(b));
                            let r = ui.add(
                                egui::Button::selectable(
                                    in_sel,
                                    RichText::new(format!("{}  {}", v.number, v.text)).size(14.0),
                                )
                                .wrap_mode(egui::TextWrapMode::Wrap),
                            );
                            if r.clicked() {
                                self.bible.sel = match (shift, self.bible.sel) {
                                    (true, Some((a, _))) => Some((a, v.number)),
                                    _ => Some((v.number, v.number)),
                                };
                                rebuild = true;
                            }
                            if r.double_clicked() {
                                show_now = true;
                            }
                        }
                    }
                    None => {
                        ui.label("This translation has no text for this chapter.");
                    }
                }
            });
        if show_now {
            self.rebuild_scripture();
            self.go_live_scripture(0);
        }
        ui.label(
            RichText::new("Click a verse · Shift+click for a range · double-click to show · Delete clears the selection")
                .small()
                .color(theme().text_muted),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.bible.search)
                    .hint_text("Search words in the main translation")
                    .desired_width(ui.available_width() - 70.0),
            );
            let go = ui.button("Search").clicked()
                || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if go {
                if let Some(t) = primary.clone() {
                    let (tx, rx) = crossbeam_channel::bounded(1);
                    let q = self.bible.search.clone();
                    // Search runs off the UI thread.
                    std::thread::spawn(move || {
                        let _ = tx.send(t.search(&q, 200));
                    });
                    self.bible.search_rx = Some(rx);
                }
            }
            if self.bible.search_rx.is_some() {
                ui.spinner();
            }
        });
        if !self.bible.results.is_empty() {
            let mut pick = None;
            egui::ScrollArea::vertical()
                .id_salt("results")
                .max_height(110.0)
                .show(ui, |ui| {
                    for (vr, text) in &self.bible.results {
                        let label = format!("{} — {}", vr.label(primary.as_deref()), text);
                        if ui
                            .add(
                                egui::Button::selectable(false, label)
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                            )
                            .clicked()
                        {
                            pick = Some(*vr);
                        }
                    }
                });
            if let Some(vr) = pick {
                self.bible.book = vr.book;
                self.bible.chapter = vr.chapter;
                self.bible.sel = Some((vr.start, vr.end));
                rebuild = true;
            }
        }
        ui.add_space(6.0);
        let split = ui.cursor().min.y;
        self.focus_pane(ui, pane_rect(ui, top, split - 2.0), Pane::BibleVerses);

        // ---- Output: how the passage is laid out and shown ----
        ui.add_space(6.0);
        section_header(ui, "OUTPUT");
        ui.horizontal(|ui| {
            let mut per = self.lib.settings.verses_per_slide;
            if ui
                .add(egui::DragValue::new(&mut per).range(1..=6))
                .changed()
            {
                self.lib.settings.verses_per_slide = per;
                self.mark_dirty();
                rebuild = true;
            }
            ui.label("Verses per slide");
        });
        ui.horizontal(|ui| {
            let n = self.bible.slides.len();
            let show = widgets::primary_button("Show on screen");
            if ui.add_enabled(n > 0, show).clicked() {
                self.go_live_scripture(0);
            }
            if ui
                .add_enabled(n > 0, egui::Button::new("Save as presentation"))
                .clicked()
            {
                self.save_scripture_presentation();
            }
            ui.label(RichText::new(format!("{n} slide(s)")).color(theme().text_muted));
        });
        rebuild |= self.bible_theme_row(ui);
        if let Some(s) = self.bible.slides.first() {
            let w = ui.available_width().min(380.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), Sense::hover());
            let p = ui.painter().with_clip_rect(rect);
            let bg = self
                .bible
                .background
                .clone()
                .or_else(|| self.live.background.current.clone())
                .unwrap_or_else(|| self.lib.settings.default_background.clone());
            compositor::paint_gradient_mesh(&p, rect, &bg, 1.0, 0.0);
            compositor::paint_slide(&p, rect, s, 1.0, 1.0, Vec2::ZERO);
            widgets::corner_mask(ui.painter(), rect, RADIUS_LG, theme().surface_app, true, true);
            theme().shadow_preview.paint_ring(ui.painter(), rect, RADIUS_LG);
        }
        let bottom = ui.max_rect().max.y;
        self.focus_pane(ui, pane_rect(ui, split + 2.0, bottom), Pane::BibleOutput);
        rebuild
    }

    fn save_scripture_presentation(&mut self) {
        let slides = self.bible.slides.clone();
        let name = match (self.bible.cites.first(), self.bible.cites.last()) {
            (Some(a), Some(b)) if a != b => format!("{a} – {b}"),
            (Some(a), _) => a.clone(),
            _ => "Scripture".into(),
        };
        let look = self.bible_look();
        let theme = self.lib.settings.bible_theme;
        let pl = self.sel_playlist;
        let mut nid = 0;
        self.mutate("", |lib| {
            nid = lib.new_id();
            let mut out = Vec::new();
            for s in &slides {
                let mut sl = lib.new_slide(&s.text, "Scripture");
                sl.parallel = s.parallel.clone();
                sl.elements = s.elements.clone();
                for e in &mut sl.elements {
                    e.id = lib.new_id();
                }
                out.push(sl);
            }
            lib.presentations.push(Presentation {
                id: nid,
                name: name.clone(),
                kind: PresentationKind::Scripture,
                author: String::new(),
                copyright: String::new(),
                style: look.verse.clone(),
                background: look.background.clone(),
                theme,
                slides: out,
                ..Default::default()
            });
            if let Some(p) = pl.and_then(|id| lib.playlists.iter_mut().find(|p| p.id == id)) {
                p.items.push(PlaylistItem::Presentation(nid));
            }
        });
        self.notify(format!("Saved \"{name}\" to the library"));
    }

    pub(super) fn bible_dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut do_import = false;
        if let Some(d) = &mut self.bible.import {
            let mut remove: Option<usize> = None;
            egui::Window::new("Import Bible")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    egui::ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() * 0.6)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (i, e) in d.entries.iter_mut().enumerate() {
                                if import_entry_ui(ui, i, e) {
                                    remove = Some(i);
                                }
                                ui.add_space(4.0);
                            }
                        });
                    ui.add_space(4.0);
                    let missing = d.missing();
                    if let Some(why) = &missing {
                        ui.label(RichText::new(why).small().color(theme().text_muted));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                missing.is_none(),
                                egui::Button::new(RichText::new("Import").strong()),
                            )
                            .clicked()
                        {
                            do_import = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            if let Some(i) = remove {
                d.entries.remove(i);
                if d.entries.is_empty() {
                    close = true;
                }
            }
        }
        if do_import {
            if let Some(d) = self.bible.import.take() {
                for e in d.entries {
                    let Ok((mut t, format)) = e.parsed else {
                        continue;
                    };
                    if let Some(lang) = e.lang {
                        bible::apply_book_names(&mut t, lang);
                    }
                    self.store.send(StoreCmd::ImportTranslation {
                        translation: Box::new(t),
                        format,
                        name: e.name.trim().to_owned(),
                        abbrev: e.abbrev.trim().to_owned(),
                    });
                    self.imports_pending += 1;
                }
            }
        }
        if close {
            self.bible.import = None;
        }

        let mut done = false;
        let mut save: Option<(i64, String, String)> = None;
        if let Some((id, name, abbrev)) = &mut self.bible.rename {
            egui::Window::new("Rename translation")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::Grid::new("ren").num_columns(2).show(ui, |ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(name);
                        ui.end_row();
                        ui.label("Short name");
                        ui.text_edit_singleline(abbrev);
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            save = Some((*id, name.clone(), abbrev.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            done = true;
                        }
                    });
                });
        }
        if let Some((id, name, abbrev)) = save {
            self.store.send(StoreCmd::RenameTranslation {
                id,
                name: name.clone(),
                abbrev: abbrev.clone(),
            });
            if let Some(t) = self.translations.iter_mut().find(|t| t.id == id) {
                let mut nt = (**t).clone();
                nt.name = name;
                nt.abbrev = abbrev;
                *t = Arc::new(nt);
            }
            self.rebuild_scripture();
            done = true;
        }
        if done {
            self.bible.rename = None;
        }
    }
}

/// Rectangle of a pane inside a Bible column, from `top` to `bottom`,
/// with a little air so the highlight does not touch the content.
fn pane_rect(ui: &egui::Ui, top: f32, bottom: f32) -> Rect {
    let col = ui.max_rect();
    Rect::from_min_max(pos2(col.min.x - 5.0, top - 4.0), pos2(col.max.x + 5.0, bottom.max(top + 20.0)))
}

impl ImportDialog {
    /// Parse the chosen files up front so names and book languages can be reviewed.
    /// USFM files (usually one per book) are joined into a single translation;
    /// every other file becomes its own translation.
    fn from_paths(paths: Vec<PathBuf>) -> Self {
        use crate::bible::BibleImporter as _;
        let mut entries = Vec::new();
        let mut usfm: Vec<(PathBuf, String)> = Vec::new();
        for p in paths {
            let text = match std::fs::read(&p) {
                Ok(bytes) => bible::decode_text(&bytes),
                Err(err) => {
                    entries.push(ImportEntry::new(&p, file_label(&p), Err(err.to_string())));
                    continue;
                }
            };
            if bible::UsfmImporter.sniff(&text) {
                usfm.push((p, text));
            } else {
                let parsed = bible::import_any(&text).map_err(|e| e.to_string());
                entries.push(ImportEntry::new(&p, file_label(&p), parsed));
            }
        }
        if let Some((first, _)) = usfm.first() {
            let label = if usfm.len() == 1 {
                file_label(first)
            } else {
                format!("{} USFM files", usfm.len())
            };
            let joined = usfm
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let parsed = bible::import_any(&joined).map_err(|e| e.to_string());
            // Several per-book files: the folder usually names the translation.
            let name_from = match first.parent() {
                Some(dir) if usfm.len() > 1 => dir.to_path_buf(),
                _ => first.clone(),
            };
            entries.insert(0, ImportEntry::new(&name_from, label, parsed));
        }
        ImportDialog { entries }
    }

    /// What still needs filling in before Import can run (None = ready).
    fn missing(&self) -> Option<String> {
        if !self.entries.iter().any(|e| e.parsed.is_ok()) {
            return Some("None of the files can be imported.".into());
        }
        let mut need: Vec<&str> = Vec::new();
        for e in self.entries.iter().filter(|e| e.parsed.is_ok()) {
            if e.name.trim().is_empty() && !need.contains(&"a name") {
                need.push("a name");
            }
            if e.abbrev.trim().is_empty() && !need.contains(&"a short name") {
                need.push("a short name");
            }
            if e.needs_language()
                && e.lang.is_none()
                && !need.contains(&"a book names language")
            {
                need.push("a book names language");
            }
        }
        if need.is_empty() {
            None
        } else {
            Some(format!("Still missing: {}.", need.join(", ")))
        }
    }
}

impl ImportEntry {
    fn new(
        name_from: &std::path::Path,
        label: String,
        parsed: Result<(BibleTranslation, &'static str), String>,
    ) -> Self {
        let stem = name_from
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Bible")
            .to_owned();
        let abbrev: String = stem
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(5)
            .collect::<String>()
            .to_uppercase();
        let name = match &parsed {
            Ok((t, _)) if !t.name.trim().is_empty() => t.name.trim().to_owned(),
            _ => stem,
        };
        ImportEntry {
            label,
            parsed,
            name,
            abbrev,
            lang: None,
        }
    }

    fn needs_language(&self) -> bool {
        matches!(&self.parsed, Ok((t, _)) if t.generic_names)
    }
}

fn file_label(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

/// One file's card in the import dialog. Returns true when it should be removed.
fn import_entry_ui(ui: &mut egui::Ui, idx: usize, e: &mut ImportEntry) -> bool {
    let mut remove = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(&e.label).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("✕")
                    .on_hover_text("Leave this file out")
                    .clicked()
                {
                    remove = true;
                }
            });
        });
        let (books, verses, format) = match &e.parsed {
            Ok((t, f)) => (t.books.len(), t.verse_count(), *f),
            Err(err) => {
                ui.label(
                    RichText::new(format!("Can't be imported ({err}); it will be skipped."))
                        .small()
                        .color(theme().status_live),
                );
                return;
            }
        };
        ui.label(
            RichText::new(format!("{format} · {books} books · {verses} verses"))
                .small()
                .color(theme().text_muted),
        );
        let needs_lang = e.needs_language();
        egui::Grid::new(("imp", idx)).num_columns(2).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(300.0));
            ui.end_row();
            ui.label("Short name");
            ui.add(egui::TextEdit::singleline(&mut e.abbrev).desired_width(300.0));
            ui.end_row();
            if needs_lang {
                ui.label("Book names");
                egui::ComboBox::from_id_salt(("imp_lang", idx))
                    .width(300.0)
                    .selected_text(e.lang.map(|l| l.label()).unwrap_or("Choose a language…"))
                    .show_ui(ui, |ui| {
                        for l in bible::BookLanguage::ALL {
                            ui.selectable_value(&mut e.lang, Some(l), l.label());
                        }
                    });
                ui.end_row();
            }
        });
        if needs_lang {
            ui.label(
                RichText::new("This file numbers its books instead of naming them.")
                    .small()
                    .color(theme().text_muted),
            );
        }
    });
    remove
}
