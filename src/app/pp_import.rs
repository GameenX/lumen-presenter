//! File → Import → From ProPresenter 7: pick the ProPresenter data folder,
//! scan it on a worker thread, choose what to bring over, import.

use super::*;
use crate::propresenter::{self as pp, PpItem, Scan};
use crossbeam_channel::Receiver;
use std::collections::HashMap;

pub(super) struct PpImport {
    folder: String,
    scanning: Option<Receiver<Scan>>,
    scan: Option<Scan>,
    libs: Vec<bool>,
    playlists: Vec<bool>,
    themes: Vec<bool>,
    messages: bool,
    timers: bool,
    screens: bool,
    dupes: Dupes,
}

/// What to do with presentations, themes and playlists already in the library (same name).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dupes {
    Skip,
    /// Bring the ProPresenter version in, keeping its place in playlists.
    Replace,
    Copy,
}

impl Dupes {
    fn label(self) -> &'static str {
        match self {
            Dupes::Skip => "Skip them",
            Dupes::Replace => "Replace them with the ProPresenter version",
            Dupes::Copy => "Import a second copy",
        }
    }
}

impl PpImport {
    fn new(folder: String) -> Self {
        Self {
            folder,
            scanning: None,
            scan: None,
            libs: Vec::new(),
            playlists: Vec::new(),
            themes: Vec::new(),
            messages: true,
            timers: true,
            screens: false,
            dupes: Dupes::Skip,
        }
    }

    fn start_scan(&mut self) {
        let root = PathBuf::from(self.folder.trim());
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(pp::scan(&root));
        });
        self.scanning = Some(rx);
        self.scan = None;
    }

    fn poll(&mut self) {
        let Some(rx) = &self.scanning else { return };
        let Ok(scan) = rx.try_recv() else { return };
        self.scanning = None;
        self.libs = vec![true; scan.libraries.len()];
        self.playlists = vec![true; scan.playlists.len()];
        self.themes = vec![true; scan.themes.len()];
        self.messages = !scan.config.messages.is_empty();
        self.timers = !scan.config.timers.is_empty();
        self.screens = false;
        self.scan = Some(scan);
    }
}


fn group_title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text.to_uppercase()).font(ui::fonts::section_label()).color(theme().text_muted));
}

impl PresenterApp {
    pub(super) fn open_pp_import(&mut self) {
        let folder = pp::default_folder().map(|p| p.display().to_string()).unwrap_or_default();
        let mut st = PpImport::new(folder);
        if !st.folder.is_empty() {
            st.start_scan();
        }
        self.pp_import = Some(st);
    }

    /// Test runs: open the window on a given folder and wait for the scan.
    pub(super) fn open_pp_import_at(&mut self, folder: &str) {
        let mut st = PpImport::new(folder.to_owned());
        st.start_scan();
        if let Some(rx) = &st.scanning {
            if let Ok(scan) = rx.recv() {
                let (tx, rx2) = crossbeam_channel::bounded(1);
                let _ = tx.send(scan);
                st.scanning = Some(rx2);
                st.poll();
            }
        }
        if std::env::var("LUMEN_PP_AUTO").is_ok() {
            if let Some(scan) = st.scan.take() {
                self.finish_pp_import(&st, scan);
                return;
            }
        }
        self.pp_import = Some(st);
    }

    pub(super) fn pp_import_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.pp_import.take() else { return };
        st.poll();
        if st.scanning.is_some() {
            ctx.request_repaint();
        }
        let mut open = true;
        let mut cancel = false;
        let mut do_import = false;
        egui::Window::new("Import from ProPresenter 7")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Choose the ProPresenter folder (usually Documents › ProPresenter). Libraries, playlists, themes, messages and timers found there can be copied into this library.").color(theme().text_muted));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Folder").strong());
                    let r = ui.add(egui::TextEdit::singleline(&mut st.folder).hint_text("…\\Documents\\ProPresenter").desired_width(330.0));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        st.start_scan();
                    }
                    if ui.button("Choose…").clicked() {
                        let mut dlg = rfd::FileDialog::new();
                        if let Some(d) = pp::default_folder() {
                            dlg = dlg.set_directory(d);
                        }
                        if let Some(p) = dlg.pick_folder() {
                            st.folder = p.display().to_string();
                            st.start_scan();
                        }
                    }
                    if ui.add_enabled(st.scanning.is_none() && !st.folder.trim().is_empty(), egui::Button::new("Scan")).clicked() {
                        st.start_scan();
                    }
                });
                ui.separator();
                if st.scanning.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading the ProPresenter folder…");
                    });
                }
                if let Some(scan) = st.scan.take() {
                    self.pp_scan_results(ui, &mut st, &scan);
                    st.scan = Some(scan);
                } else if st.scanning.is_none() {
                    ui.label(RichText::new("No folder scanned yet.").color(theme().text_muted));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let any = st.scan.as_ref().is_some_and(|s| {
                        st.libs.iter().any(|b| *b)
                            || st.playlists.iter().any(|b| *b)
                            || st.themes.iter().any(|b| *b)
                            || (st.messages && !s.config.messages.is_empty())
                            || (st.timers && !s.config.timers.is_empty())
                            || (st.screens && !s.config.screens.is_empty())
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let imp = widgets::primary_button("Import").min_size(egui::vec2(80.0, 26.0));
                        if ui.add_enabled(any, imp).clicked() {
                            do_import = true;
                        }
                        if ui.add(egui::Button::new("Cancel").min_size(egui::vec2(80.0, 24.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if do_import {
            if let Some(scan) = st.scan.take() {
                self.finish_pp_import(&st, scan);
            }
            return;
        }
        if open && !cancel {
            self.pp_import = Some(st);
        }
    }

    fn pp_scan_results(&self, ui: &mut egui::Ui, st: &mut PpImport, scan: &Scan) {
        let total: usize = scan.libraries.iter().map(|(_, p)| p.len()).sum();
        if total == 0 && scan.playlists.is_empty() && scan.themes.is_empty() && scan.config.messages.is_empty() && scan.config.timers.is_empty() {
            ui.label(RichText::new("Nothing to import was found in this folder. Pick the ProPresenter folder that holds Libraries, Playlists and Themes.").color(theme().accent_text));
            return;
        }
        egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            if !scan.libraries.is_empty() {
                group_title(ui, "LIBRARIES");
                for (i, (name, pres)) in scan.libraries.iter().enumerate() {
                    let songs = pres.iter().filter(|p| pp::to_presentation(p, name).kind == PresentationKind::Song).count();
                    let detail = format!("{}, {}", plural(pres.len(), "presentation"), plural(songs, "song"));
                    ui.checkbox(&mut st.libs[i], format!("{name}  —  {detail}"));
                }
            }
            if !scan.playlists.is_empty() {
                group_title(ui, "PLAYLISTS");
                for (i, pl) in scan.playlists.iter().enumerate() {
                    let n = pl.items.iter().filter(|i| matches!(i, PpItem::Presentation { .. })).count();
                    ui.checkbox(&mut st.playlists[i], format!("{}  —  {}", pl.name, plural(n, "item")));
                }
            }
            if !scan.themes.is_empty() {
                group_title(ui, "THEMES");
                for (i, t) in scan.themes.iter().enumerate() {
                    ui.checkbox(&mut st.themes[i], format!("{}  —  {}", t.name, plural(t.slides.len(), "slide")));
                }
            }
            let c = &scan.config;
            if !c.messages.is_empty() || !c.timers.is_empty() || !c.screens.is_empty() {
                group_title(ui, "CONFIGURATION");
                if !c.messages.is_empty() {
                    ui.checkbox(&mut st.messages, format!("Messages  —  {}", c.messages.len()));
                }
                if !c.timers.is_empty() {
                    ui.checkbox(&mut st.timers, format!("Timers  —  {}", c.timers.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join(", ")));
                }
                if !c.screens.is_empty() {
                    let list = c.screens.iter().map(|(n, s)| format!("{n} {}×{}", s[0], s[1])).collect::<Vec<_>>().join(", ");
                    ui.checkbox(&mut st.screens, format!("Add screens  —  {list}"));
                }
            }
            if !scan.problems.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{} files could not be read and will be skipped.", scan.problems.len())).color(theme().accent_text))
                    .on_hover_text(scan.problems.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
            }
        });
        ui.add_space(4.0);
        let have = self.lib.presentations.len() + self.lib.themes.len();
        ui.add_enabled_ui(have > 0, |ui| {
            ui.horizontal(|ui| {
                ui.label("Items already in this library (same name):");
                egui::ComboBox::from_id_salt("pp_dupes").selected_text(st.dupes.label()).width(250.0).show_ui(ui, |ui| {
                    for d in [Dupes::Skip, Dupes::Replace, Dupes::Copy] {
                        ui.selectable_value(&mut st.dupes, d, d.label());
                    }
                });
            });
        });
    }

    fn finish_pp_import(&mut self, st: &PpImport, scan: Scan) {
        let dupes = st.dupes;
        let skip = dupes == Dupes::Skip;
        let replace = dupes == Dupes::Replace;
        let mut counts = [0usize; 6]; // presentations, playlists, themes, messages, timers, screens
        let mut first = None;
        // Media pointing at network shares / URLs (not local files) is left out.
        let mut dropped = 0usize;
        self.mutate("", |l| {
            let existing: HashMap<String, u64> = l.presentations.iter().map(|p| (p.name.to_lowercase(), p.id)).collect();
            // .pro file stem / name → presentation id (for playlists)
            let mut by_stem: HashMap<String, u64> = HashMap::new();
            for (i, (lib_name, pres)) in scan.libraries.iter().enumerate() {
                if !st.libs.get(i).copied().unwrap_or(false) {
                    continue;
                }
                for p in pres {
                    if skip {
                        if let Some(&id) = existing.get(&p.name.to_lowercase()) {
                            by_stem.insert(p.file_stem.to_lowercase(), id);
                            continue;
                        }
                    }
                    let mut m = pp::to_presentation(p, lib_name);
                    dropped += m.drop_non_local_media();
                    let old = if replace { existing.get(&p.name.to_lowercase()).copied() } else { None };
                    m.id = old.unwrap_or_else(|| l.new_id());
                    for s in &mut m.slides {
                        s.id = l.new_id();
                        for e in &mut s.elements {
                            e.id = l.new_id();
                        }
                    }
                    for a in &mut m.arrangements {
                        a.id = l.new_id();
                    }
                    m.active_arrangement = p.active_arrangement.as_ref().and_then(|n| m.arrangements.iter().find(|a| a.name == *n)).map(|a| a.id);
                    by_stem.insert(p.file_stem.to_lowercase(), m.id);
                    by_stem.entry(p.name.to_lowercase()).or_insert(m.id);
                    first.get_or_insert(m.id);
                    match l.presentations.iter_mut().find(|x| Some(x.id) == old) {
                        // Same id: playlists and the selection keep pointing at it.
                        Some(slot) => *slot = m,
                        None => l.presentations.push(m),
                    }
                    counts[0] += 1;
                }
            }
            for (i, pl) in scan.playlists.iter().enumerate() {
                if !st.playlists.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let items: Vec<PlaylistItem> = pl
                    .items
                    .iter()
                    .filter_map(|it| match it {
                        PpItem::Header(h) => Some(PlaylistItem::header(h.clone())),
                        PpItem::Presentation { name, stem } => by_stem
                            .get(&stem.to_lowercase())
                            .or_else(|| by_stem.get(&name.to_lowercase()))
                            .copied()
                            .or_else(|| l.presentations.iter().find(|p| p.name.eq_ignore_ascii_case(name) || p.name.eq_ignore_ascii_case(stem)).map(|p| p.id))
                            .map(PlaylistItem::Presentation),
                    })
                    .collect();
                match l.playlists.iter_mut().find(|x| replace && x.name.eq_ignore_ascii_case(&pl.name)) {
                    Some(slot) => slot.items = items,
                    None => {
                        let id = l.new_id();
                        l.playlists.push(Playlist { id, name: pl.name.clone(), items });
                    }
                }
                counts[1] += 1;
            }
            for (i, t) in scan.themes.iter().enumerate() {
                if !st.themes.get(i).copied().unwrap_or(false) || (skip && l.themes.iter().any(|x| x.name.eq_ignore_ascii_case(&t.name))) {
                    continue;
                }
                let mut m = pp::theme_to_presentation(t);
                dropped += m.drop_non_local_media();
                let old = if replace { l.themes.iter().find(|x| x.name.eq_ignore_ascii_case(&t.name)).map(|x| x.id) } else { None };
                m.id = old.unwrap_or_else(|| l.new_id());
                for s in &mut m.slides {
                    s.id = l.new_id();
                }
                match l.themes.iter_mut().find(|x| Some(x.id) == old) {
                    Some(slot) => *slot = m,
                    None => l.themes.push(m),
                }
                counts[2] += 1;
            }
            if st.messages {
                for m in &scan.config.messages {
                    if !l.messages.contains(m) {
                        l.messages.push(m.clone());
                        counts[3] += 1;
                    }
                }
            }
            if st.timers {
                for (name, secs) in &scan.config.timers {
                    if l.timers.iter().any(|t| t.name == *name) {
                        continue;
                    }
                    let id = l.new_id();
                    let kind = match secs {
                        Some(s) => TimerKind::Countdown { secs: *s },
                        None => TimerKind::Elapsed,
                    };
                    l.timers.push(Timer { id, name: name.clone(), kind, accumulated: 0.0, running_since: None });
                    counts[4] += 1;
                }
            }
            if st.screens {
                for (name, size) in &scan.config.screens {
                    let id = l.settings.screens.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                    let mode = format!("{}p60", size[1]);
                    l.settings.screens.push(ScreenConfig { id, name: name.clone(), resolution: *size, mode, ..Default::default() });
                    counts[5] += 1;
                }
            }
        });
        if let Some(id) = first {
            self.sel_pres = Some(id);
            self.sel_slide = 0;
            if let Some(lib) = self.lib.presentation(id).map(|p| p.folder.clone()) {
                self.left_sel = LeftSel::Lib(lib_key(&lib));
            }
            self.sel_item = None;
            if self.mode == Mode::Bible {
                self.mode = Mode::Show;
            }
        }
        let labels = ["presentations", "playlists", "themes", "messages", "timers", "screens"];
        let mut parts: Vec<String> = counts.iter().zip(labels).filter(|(n, _)| **n > 0).map(|(n, l)| format!("{n} {l}")).collect();
        if dropped > 0 {
            parts.push(format!("{dropped} network/web media links left out"));
        }
        if parts.is_empty() {
            self.notify("Nothing new to import from ProPresenter (everything was already here)");
        } else {
            self.notify(format!("Imported from ProPresenter: {}", parts.join(", ")));
        }
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// Stable key for a library folder name (kept in the `Copy` LeftSel).
pub(super) fn lib_key(name: &str) -> u64 {
    // FNV-1a
    let mut h: u64 = 0xcbf29ce484222325;
    for b in name.to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
