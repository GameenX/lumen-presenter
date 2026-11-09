//! "Import" window for songs (Song from Clipboard / Song from text file),
//! laid out like the original: Parsing, Presentation and Destination
//! sections, plus a Title box and a preview of the slides it will create.

use super::*;
use crate::song_import::{self, Delimiter};

const SCREEN_SIZES_COMMON: [[u32; 2]; 4] = [[1920, 1080], [1280, 720], [1024, 768], [800, 600]];

/// State of an open Import window.
pub(super) struct SongImport {
    pub text: String,
    pub title: String,
    pub delim: Delimiter,
    pub per_slide: u32,
    pub size: [u32; 2],
    pub custom_size: bool,
    pub theme: Option<ThemeRef>,
    pub kind: PresentationKind,
    pub playlist: Option<u64>,
}

impl PresenterApp {
    /// Open the Import window for some lyrics text.
    pub(super) fn open_song_import(&mut self, text: String, fallback_title: &str) {
        let parsed = song_import::parse_song(&text);
        let title = parsed.title.unwrap_or_else(|| fallback_title.to_owned());
        self.song_import = Some(SongImport {
            text,
            title,
            delim: Delimiter::Paragraph,
            per_slide: 1,
            size: [1920, 1080],
            custom_size: false,
            theme: None,
            kind: PresentationKind::Song,
            playlist: None,
        });
    }

    pub(super) fn song_import_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.song_import.take() else { return };
        let mut open = true;
        let mut do_import = false;
        let mut cancel = false;
        let mut new_theme = false;
        let parsed = song_import::parse_song_with(&st.text, st.delim, st.per_slide as usize);
        let cx = self.paint_ctx();
        egui::Window::new("Import")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(400.0)
            .show(ctx, |ui| {
                ui.set_width(400.0);
                // Title
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Title").strong());
                    let r = ui.add(egui::TextEdit::singleline(&mut st.title).hint_text("Song title").desired_width(f32::INFINITY));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !st.title.trim().is_empty() {
                        do_import = true;
                    }
                });
                ui.add_space(4.0);

                section(ui, "Parsing", |ui| {
                    egui::Grid::new("imp_parse").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        right_label(ui, "Slides delimited by");
                        egui::ComboBox::from_id_salt("imp_delim").selected_text(st.delim.label()).width(170.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut st.delim, Delimiter::Paragraph, Delimiter::Paragraph.label());
                            ui.selectable_value(&mut st.delim, Delimiter::Line, Delimiter::Line.label());
                        });
                        ui.end_row();
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut st.per_slide).range(1..=20));
                            ui.label("delimiters per slide");
                        });
                        ui.end_row();
                    });
                });

                section(ui, "Presentation", |ui| {
                    egui::Grid::new("imp_pres").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        right_label(ui, "Size");
                        ui.vertical(|ui| {
                            let label = format!("{} x {}", st.size[0], st.size[1]);
                            egui::ComboBox::from_id_salt("imp_size").selected_text(label).width(170.0).show_ui(ui, |ui| {
                                ui.label(RichText::new("Screen Sizes").strong().color(theme().text_muted));
                                for s in &self.lib.settings.screens {
                                    let on = !st.custom_size && st.size == s.resolution;
                                    if ui.selectable_label(on, format!("{}: {} x {}", s.name, s.resolution[0], s.resolution[1])).clicked() {
                                        st.size = s.resolution;
                                        st.custom_size = false;
                                    }
                                }
                                ui.separator();
                                ui.label(RichText::new("Common Sizes").strong().color(theme().text_muted));
                                for s in SCREEN_SIZES_COMMON {
                                    if ui.selectable_label(!st.custom_size && st.size == s, format!("{} x {}", s[0], s[1])).clicked() {
                                        st.size = s;
                                        st.custom_size = false;
                                    }
                                }
                                ui.separator();
                                if ui.selectable_label(st.custom_size, "Custom Size…").clicked() {
                                    st.custom_size = true;
                                }
                            });
                            if st.custom_size {
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut st.size[0]).range(16..=7680).prefix("W "));
                                    ui.add(egui::DragValue::new(&mut st.size[1]).range(16..=4320).prefix("H "));
                                });
                            }
                        });
                        ui.end_row();
                        right_label(ui, "Theme");
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(96.0, 54.0), Sense::hover());
                            match st.theme.and_then(|r| self.lib.theme_slide(r).map(|(t, _)| (t.clone(), t.slides.iter().position(|s| s.id == r.slide).unwrap_or(0)))) {
                                Some((theme, idx)) => super::themes_ui::paint_theme_thumb(ui.painter(), rect, &theme, idx, cx),
                                None => {
                                    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, "DEFAULT", ui::font(10.0, Weight::Bold), theme().on_projection);
                                    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, theme().border_strong), StrokeKind::Outside);
                                }
                            }
                            let name = self.theme_ref_name(st.theme).unwrap_or_else(|| "Default".into());
                            ui.menu_button("⏷", |ui| {
                                ui.set_min_width(180.0);
                                if ui.selectable_label(st.theme.is_none(), "Default").clicked() {
                                    st.theme = None;
                                    ui.close();
                                }
                                ui.separator();
                                for t in &self.lib.themes {
                                    ui.menu_button(&t.name, |ui| {
                                        for (i, s) in t.slides.iter().enumerate() {
                                            let r = ThemeRef { theme: t.id, slide: s.id };
                                            let row = ui.horizontal(|ui| {
                                                let (th, _) = ui.allocate_exact_size(vec2(64.0, 36.0), Sense::hover());
                                                super::themes_ui::paint_theme_thumb(ui.painter(), th, t, i, cx);
                                                ui.selectable_label(st.theme == Some(r), &s.group)
                                            });
                                            if row.inner.clicked() {
                                                st.theme = Some(r);
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                                ui.separator();
                                if ui.button("New Theme…").clicked() {
                                    new_theme = true;
                                    ui.close();
                                }
                            })
                            .response
                            .on_hover_text(format!("Theme: {name}"));
                        });
                        ui.end_row();
                    });
                });

                section(ui, "Destination", |ui| {
                    egui::Grid::new("imp_dest").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        right_label(ui, "Library");
                        let lib_name = |k: PresentationKind| match k {
                            PresentationKind::Song => "Songs",
                            PresentationKind::Scripture => "Scripture",
                            _ => "Presentations",
                        };
                        egui::ComboBox::from_id_salt("imp_lib").selected_text(lib_name(st.kind)).width(170.0).show_ui(ui, |ui| {
                            for k in [PresentationKind::Song, PresentationKind::Presentation, PresentationKind::Scripture] {
                                ui.selectable_value(&mut st.kind, k, lib_name(k));
                            }
                        });
                        ui.end_row();
                        right_label(ui, "Playlist");
                        let pl_name = st.playlist.and_then(|id| self.lib.playlists.iter().find(|p| p.id == id)).map(|p| p.name.clone()).unwrap_or_else(|| "None".into());
                        egui::ComboBox::from_id_salt("imp_pl").selected_text(pl_name).width(170.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut st.playlist, None, "None");
                            for p in &self.lib.playlists {
                                ui.selectable_value(&mut st.playlist, Some(p.id), p.name.as_str());
                            }
                        });
                        ui.end_row();
                    });
                });

                // Preview of what will be created.
                let groups: Vec<String> = {
                    let mut g: Vec<String> = Vec::new();
                    for (_, name) in &parsed.slides {
                        if !g.contains(name) {
                            g.push(name.clone());
                        }
                    }
                    g
                };
                ui.label(RichText::new(format!("{} slides · {}", parsed.slides.len(), groups.join(", "))).small().color(theme().text_muted));
                egui::Frame::new().fill(theme().surface_inset).corner_radius(CornerRadius::same(RADIUS_MD as u8)).inner_margin(egui::Margin::same(SPACE_2 as i8)).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("imp_preview").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (i, (text, group)) in parsed.slides.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(6.0, 16.0), Sense::hover());
                                ui.painter().rect_filled(r, 1.0, group_color(group).to_color());
                                ui.label(RichText::new(format!("{} {}", i + 1, group)).small().color(theme().text_muted));
                                ui.label(RichText::new(text.replace('\n', " / ")).small());
                            });
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = !parsed.slides.is_empty() && !st.title.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Import").min_size(vec2(80.0, 24.0))).clicked() {
                            do_import = true;
                        }
                        if ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 24.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if new_theme {
            // Keeps this window open while the new theme is edited.
            self.apply_theme_action(super::themes_ui::ThemeAction::New);
        }
        if do_import && !parsed.slides.is_empty() && !st.title.trim().is_empty() {
            self.finish_song_import(&st, parsed.slides);
            return;
        }
        if open && !cancel {
            self.song_import = Some(st);
        }
    }

    fn finish_song_import(&mut self, st: &SongImport, slides: Vec<(String, String)>) {
        let name = st.title.trim().to_owned();
        let look = st.theme.and_then(|r| self.lib.theme_look(r));
        let (kind, size, theme, playlist) = (st.kind, st.size, st.theme, st.playlist);
        let n = slides.len();
        let mut nid = 0;
        self.mutate("", |l| {
            nid = l.new_id();
            let slides = slides.iter().map(|(t, g)| l.new_slide(t, g)).collect();
            let mut p = Presentation { id: nid, name: name.clone(), kind, slides, size, theme, ..Default::default() };
            if let Some((style, bg)) = look {
                p.style = style;
                p.background = bg;
            }
            l.presentations.push(p);
            if let Some(pl) = playlist.and_then(|id| l.playlists.iter_mut().find(|p| p.id == id)) {
                pl.items.push(PlaylistItem::Presentation(nid));
            }
        });
        self.sel_pres = Some(nid);
        self.sel_slide = 0;
        if matches!(self.mode, Mode::Bible | Mode::Edit) {
            self.mode = Mode::Show;
        }
        let where_ = playlist.and_then(|id| self.lib.playlists.iter().find(|p| p.id == id)).map(|p| format!(" and added to \"{}\"", p.name)).unwrap_or_default();
        self.notify(format!("Imported \"{name}\" — {n} slides{where_}"));
    }
}

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong());
    egui::Frame::new().fill(theme().surface_hover).inner_margin(egui::Margin::same(SPACE_2 as i8)).corner_radius(CornerRadius::same(RADIUS_MD as u8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn right_label(ui: &mut egui::Ui, text: &str) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(text);
    });
}
