//! Menu bar, icon toolbar, library/playlist column, live column and the
//! separate output windows.

use super::*;

impl PresenterApp {
    // -----------------------------------------------------------------
    // Menu bar
    // -----------------------------------------------------------------

    pub(super) fn open_bin(&mut self, tab: BinTab) {
        self.bin = tab;
        self.bin_open = true;
        if self.mode == Mode::Bible {
            self.mode = Mode::Show;
        }
    }

    // -----------------------------------------------------------------
    // Icon toolbar
    // -----------------------------------------------------------------

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        use widgets::{ToolState, tool_button, toolbar_divider};
        widgets::bottom_edge(ui.painter(), ui.max_rect().expand2(vec2(SPACE_4, SPACE_2_5)));
        let pressed = |on: bool| if on { ToolState::Pressed } else { ToolState::Default };
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_1;
            if tool_button(ui, Icon::Search, "Search", pressed(self.search_open)).clicked() {
                self.search_open = !self.search_open;
                self.search_focus = true;
            }
            if tool_button(ui, Icon::Text, "Text", ToolState::Default).clicked() {
                self.mode = Mode::Edit;
            }
            let theme_btn = tool_button(ui, Icon::Theme, "Theme", pressed(self.theme_open));
            self.theme_button = theme_btn.rect;
            if theme_btn.clicked() {
                self.theme_open = !self.theme_open;
                self.theme_anchor = theme_btn.rect.left_bottom() + vec2(0.0, SPACE_1);
            }
            toolbar_divider(ui);
            // The view in use is the one accent-filled button of the toolbar.
            for (m, icon, label) in [
                (Mode::Show, Icon::Play, "Show"),
                (Mode::Edit, Icon::Edit, "Edit"),
                (Mode::Reflow, Icon::Reflow, "Reflow"),
                (Mode::Bible, Icon::Bible, "Bible"),
            ] {
                let state = if self.mode == m { ToolState::Primary } else { ToolState::Default };
                if tool_button(ui, icon, label, state).clicked() {
                    self.mode = m;
                }
            }
            if tool_button(ui, Icon::More, "More", pressed(self.bin_open && self.bin == BinTab::Screens)).clicked() {
                self.open_bin(BinTab::Screens);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = SPACE_1;
                let media_on = self.bin_open && self.bin == BinTab::Media;
                if tool_button(ui, Icon::Media, "Media", pressed(media_on)).clicked() {
                    if media_on {
                        self.bin_open = false;
                    } else {
                        self.open_bin(BinTab::Media);
                    }
                }
                if tool_button(ui, Icon::Cast, "Screens", pressed(self.screen_cfg_open)).clicked() {
                    self.screen_cfg_open = !self.screen_cfg_open;
                }
                toolbar_divider(ui);
                // Right-to-left, so listed in reverse.
                for (t, icon, label) in [
                    (BinTab::Stage, Icon::Monitor, "Stage"),
                    (BinTab::Props, Icon::Cube, "Props"),
                    (BinTab::Messages, Icon::Send, "Messages"),
                    (BinTab::Timers, Icon::Clock, "Timers"),
                ] {
                    let on = self.bin_open && self.bin == t;
                    if tool_button(ui, icon, label, pressed(on)).clicked() {
                        if on {
                            self.bin = BinTab::Media;
                        } else {
                            self.open_bin(t);
                        }
                    }
                }
            });
        });
    }

    pub(super) fn new_presentation(&mut self, kind: PresentationKind) {
        let mut new_id = 0;
        self.mutate("", |lib| {
            let id = lib.new_id();
            new_id = id;
            let (name, group, text) = match kind {
                PresentationKind::Song => ("New Song", "Verse 1", "First line\nSecond line"),
                _ => ("New Presentation", "Slide", "Title"),
            };
            let slide = lib.new_slide(text, group);
            lib.presentations.push(Presentation {
                id,
                name: name.into(),
                kind,
                author: String::new(),
                copyright: String::new(),
                style: TextStyle::default(),
                background: None,
                slides: vec![slide],
                ..Default::default()
            });
        });
        self.sel_pres = Some(new_id);
        self.sel_slide = 0;
        self.mode = if kind == PresentationKind::Song {
            Mode::Reflow
        } else {
            Mode::Edit
        };
    }

    // -----------------------------------------------------------------
    // Left column: library folders, playlists, items
    // -----------------------------------------------------------------

    pub(super) fn left_panel(&mut self, ui: &mut egui::Ui) {
        use widgets::{Lead, Row, RowState, Tile};
        let t = theme();
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut picked_item: Option<Option<usize>> = None;
        let mut action: Option<LibAction> = None;
        let mut renamed: Option<(u8, u64, String)> = None;
        let over_left = ui.ui_contains_pointer();
        let mut dropped_on: Option<String> = None;

        if widgets::section_header(ui, "Library", true).on_hover_text("New presentation").clicked() {
            action = Some(LibAction::NewPresentation);
        }
        let folders: [(Option<PresentationKind>, &str); 4] = [
            (None, "Default"),
            (Some(PresentationKind::Song), "Songs"),
            (Some(PresentationKind::Presentation), "Presentations"),
            (Some(PresentationKind::Scripture), "Scripture"),
        ];
        for (kind, name) in folders {
            let sel = self.left_sel == LeftSel::Folder(kind);
            // Songs and Scripture show the same icon as the items listed inside them.
            let icon = match kind {
                Some(PresentationKind::Song) => Icon::Music,
                Some(PresentationKind::Scripture) => Icon::Bible,
                _ => Icon::Slides,
            };
            if Row::new(Lead::Tile(Tile::Brand, icon), name).selected(sel).show(ui).clicked() {
                self.rename.row_double_clicked();
                self.left_sel = LeftSel::Folder(kind);
                self.sel_item = None;
                self.show_focus = ShowFocus::None;
            }
        }

        // Libraries brought in from elsewhere (e.g. ProPresenter) by folder name.
        let mut libs: Vec<&str> = Vec::new();
        for p in &self.lib.presentations {
            if !p.folder.is_empty() && !libs.contains(&p.folder.as_str()) {
                libs.push(&p.folder);
            }
        }
        libs.sort_by_key(|n| n.to_lowercase());
        let mut picked_lib = None;
        for name in libs {
            let key = pp_import::lib_key(name);
            let lead = Lead::Tile(Tile::Brand, Icon::Slides);
            let sel = self.left_sel == LeftSel::Lib(key);
            if self.rename.editing(rename::LIBRARY, key) {
                let r = Row::new(lead, "").selected(true).editing(true).show(ui);
                if let Some(n) = self.rename.edit_box(ui, Row::label_rect(lead, r.rect), rename::LIBRARY, key, ui::fonts::body()) {
                    renamed = Some((rename::LIBRARY, key, n));
                }
                continue;
            }
            let r = Row::new(lead, name).selected(sel).show(ui);
            if r.clicked() {
                self.rename.row_clicked(ui, rename::LIBRARY, key, name, sel);
                picked_lib = Some(key);
            }
            if r.double_clicked() {
                self.rename.row_double_clicked();
            }
            if sel && over_left {
                self.rename.f2(ui, rename::LIBRARY, key, name);
            }
            r.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    self.rename.start(rename::LIBRARY, key, name);
                    ui.close();
                }
            });
        }
        if let Some(key) = picked_lib {
            self.left_sel = LeftSel::Lib(key);
            self.sel_item = None;
            self.show_focus = ShowFocus::None;
        }

        if widgets::section_header(ui, "Playlist", true).on_hover_text("New playlist").clicked() {
            action = Some(LibAction::NewPlaylist);
        }
        for pl in &self.lib.playlists {
            let sel = self.left_sel == LeftSel::Playlist(pl.id);
            let lead = Lead::Tile(Tile::Blue, Icon::List);
            if self.rename.editing(rename::PLAYLIST, pl.id) {
                let r = Row::new(lead, "").selected(true).editing(true).show(ui);
                if let Some(n) = self.rename.edit_box(ui, Row::label_rect(lead, r.rect), rename::PLAYLIST, pl.id, ui::fonts::body()) {
                    renamed = Some((rename::PLAYLIST, pl.id, n));
                }
                continue;
            }
            let dragging_pres = egui::DragAndDrop::has_payload_of_type::<DragPres>(ui.ctx());
            let hover_rect = ui.available_rect_before_wrap();
            let over = dragging_pres && ui.rect_contains_pointer(Rect::from_min_size(hover_rect.min, vec2(hover_rect.width(), 34.0)));
            let r = Row::new(lead, &pl.name).selected(sel).drop_target(over).show(ui);
            if let Some(d) = r.dnd_release_payload::<DragPres>() {
                action = Some(LibAction::AddToPlaylist(pl.id, d.0));
                dropped_on = Some(pl.name.clone());
            }
            if r.clicked() {
                self.rename.row_clicked(ui, rename::PLAYLIST, pl.id, &pl.name, sel);
                action = Some(LibAction::SelectPlaylist(pl.id));
            }
            if r.double_clicked() {
                self.rename.row_double_clicked();
            }
            if sel && over_left {
                self.rename.f2(ui, rename::PLAYLIST, pl.id, &pl.name);
            }
            r.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    self.rename.start(rename::PLAYLIST, pl.id, &pl.name);
                    ui.close();
                }
                if ui.button("Delete playlist").clicked() {
                    action = Some(LibAction::DeletePlaylist(pl.id));
                }
            });
        }

        let filter = self.filter.to_lowercase();
        let matches = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
        let live_pid = self
            .live
            .slide
            .current
            .as_ref()
            .and_then(|s| s.source)
            .map(|s| s.0);
        let items: Vec<(Option<usize>, PlaylistItem)> = match self.left_sel {
            LeftSel::Folder(kind) => self
                .lib
                .presentations
                .iter()
                .filter(|p| kind.is_none_or(|k| p.kind == k) && matches(&p.name))
                .map(|p| (None, PlaylistItem::Presentation(p.id)))
                .collect(),
            LeftSel::Lib(key) => self
                .lib
                .presentations
                .iter()
                .filter(|p| !p.folder.is_empty() && pp_import::lib_key(&p.folder) == key && matches(&p.name))
                .map(|p| (None, PlaylistItem::Presentation(p.id)))
                .collect(),
            LeftSel::Playlist(id) => self
                .lib
                .playlists
                .iter()
                .find(|p| p.id == id)
                .map(|p| {
                    p.items
                        .iter()
                        .enumerate()
                        .filter(|(_, it)| match it {
                            PlaylistItem::Presentation(pid) => self
                                .lib
                                .presentation(*pid)
                                .is_some_and(|p| matches(&p.name)),
                            PlaylistItem::Header(_) => filter.is_empty(),
                        })
                        .map(|(i, it)| (Some(i), it.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        };
        let count = items
            .iter()
            .filter(|(_, i)| matches!(i, PlaylistItem::Presentation(_)))
            .count();
        if widgets::section_header(ui, &format!("{count} items"), true).on_hover_text("New presentation").clicked() {
            action = Some(LibAction::NewPresentation);
        }
        // The filter bar (h-bottombar) is pinned under the list.
        let list_h = (ui.available_height() - H_BOTTOMBAR).max(60.0);
        let playlist_id = match self.left_sel {
            LeftSel::Playlist(id) => Some(id),
            _ => None,
        };
        // Header rubrics without a colour of their own take the three section colours in turn.
        let section_colors = [t.section_preshow, t.section_music, t.section_presentation];
        let mut header_n = 0usize;
        let dragging_header = egui::DragAndDrop::payload::<DragHeader>(ui.ctx()).filter(|d| Some(d.playlist) == playlist_id);
        let mut row_rects: Vec<(usize, Rect)> = Vec::new();
        let mut header_drop: Option<usize> = None;
        let mut color_pick: Option<(usize, egui::Pos2)> = None;
        ui.allocate_ui(vec2(ui.available_width(), list_h), |ui| {
            ui.set_min_height(list_h);
            egui::ScrollArea::vertical()
                .id_salt("items")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (idx, item) in &items {
                        let r = match item {
                            PlaylistItem::Header(h) => {
                                let color = h.color.map_or(section_colors[header_n % section_colors.len()], header_color);
                                header_n += 1;
                                let Some((pl, i)) = playlist_id.zip(*idx) else {
                                    widgets::group_header(ui, &h.name, color);
                                    continue;
                                };
                                let sel = self.sel_item == Some(i) && self.show_focus == ShowFocus::Items;
                                let editing = self.rename.editing(rename::HEADER, i as u64);
                                let r = widgets::GroupHeader { title: &h.name, color, selected: sel || editing, editing, draggable: !editing }.show(ui);
                                row_rects.push((i, r.rect));
                                if editing {
                                    let font = ui::fonts::section_label();
                                    if let Some(n) = self.rename.edit_box(ui, widgets::GroupHeader::label_rect(r.rect), rename::HEADER, i as u64, font) {
                                        renamed = Some((rename::HEADER, i as u64, n));
                                    }
                                    continue;
                                }
                                if r.drag_started() {
                                    egui::DragAndDrop::set_payload(ui.ctx(), DragHeader { playlist: pl, index: i, name: h.name.clone() });
                                }
                                if r.clicked() {
                                    self.rename.row_clicked(ui, rename::HEADER, i as u64, &h.name, sel);
                                    picked_item = Some(Some(i));
                                }
                                if r.double_clicked() {
                                    self.rename.row_double_clicked();
                                }
                                if sel && over_left {
                                    self.rename.f2(ui, rename::HEADER, i as u64, &h.name);
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Rename").clicked() {
                                        self.rename.start(rename::HEADER, i as u64, &h.name);
                                        ui.close();
                                    }
                                    if ui.button("Change Color…").clicked() {
                                        color_pick = Some((i, r.rect.left_bottom() + vec2(SPACE_4, 0.0)));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Move up").clicked() {
                                        action = Some(LibAction::MoveItem(pl, i, -1));
                                    }
                                    if ui.button("Move down").clicked() {
                                        action = Some(LibAction::MoveItem(pl, i, 1));
                                    }
                                    if ui.button("Remove from playlist").clicked() {
                                        action = Some(LibAction::RemoveItem(pl, i));
                                    }
                                });
                                continue;
                            }
                            PlaylistItem::Presentation(pid) => {
                                let Some(p) = self.lib.presentation(*pid) else {
                                    continue;
                                };
                                let live = live_pid == Some(p.id);
                                let row_selected = self.sel_pres == Some(p.id)
                                    && (idx.is_none() || self.sel_item.is_none() || self.sel_item == *idx);
                                let r = Row::new(Lead::Icon(kind_icon(p.kind)), &p.name)
                                    .state(if row_selected { RowState::Active } else { RowState::Default })
                                    .live(live)
                                    .draggable(true)
                                    .show(ui);
                                if let Some(i) = idx {
                                    row_rects.push((*i, r.rect));
                                }
                                r.dnd_set_drag_payload(DragPres(p.id));
                                if self.scroll_to_pres == Some(p.id) {
                                    r.scroll_to_me(Some(egui::Align::Center));
                                    self.scroll_to_pres = None;
                                }
                                if r.clicked() {
                                    picked_item = Some(*idx);
                                    action = Some(LibAction::Select(p.id));
                                }
                                r
                            }
                        };
                        let pid = match item {
                            PlaylistItem::Presentation(pid) => Some(*pid),
                            _ => None,
                        };
                        r.context_menu(|ui| {
                            if let (Some(pl), Some(i)) = (playlist_id, idx) {
                                if ui.button("Move up").clicked() {
                                    action = Some(LibAction::MoveItem(pl, *i, -1));
                                }
                                if ui.button("Move down").clicked() {
                                    action = Some(LibAction::MoveItem(pl, *i, 1));
                                }
                                if ui.button("Remove from playlist").clicked() {
                                    action = Some(LibAction::RemoveItem(pl, *i));
                                }
                            } else if let Some(pid) = pid {
                                for pl in &self.lib.playlists {
                                    if ui.button(format!("Add to \"{}\"", pl.name)).clicked() {
                                        action = Some(LibAction::AddToPlaylist(pl.id, pid));
                                    }
                                }
                            }
                            if let (Some(pid), Some(_)) = (pid, playlist_id) {
                                ui.separator();
                                if ui.button("Locate in Library").clicked() {
                                    action = Some(LibAction::Locate(pid));
                                    ui.close();
                                }
                            }
                            if let Some(pid) = pid {
                                ui.separator();
                                if ui.button("Duplicate").clicked() {
                                    action = Some(LibAction::Duplicate(pid));
                                }
                                if ui.button("Delete from library").clicked() {
                                    action = Some(LibAction::Delete(pid));
                                }
                            }
                        });
                    }
                    // A header held over the list: accent line where it would land.
                    if dragging_header.is_some() {
                        let rects: Vec<Rect> = row_rects.iter().map(|r| r.1).collect();
                        if let Some(k) = super::slides::drop_marker_rows(ui, &rects) {
                            header_drop = Some(row_rects.get(k).map_or(usize::MAX, |r| r.0));
                        }
                    }
                    if let Some(pl) = playlist_id {
                        ui.add_space(SPACE_2);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = SPACE_1_5;
                            ui.add_space(SPACE_4);
                            if let Some(sp) = self.sel_pres {
                                if ui.button("Add selected").clicked() {
                                    action = Some(LibAction::AddToPlaylist(pl, sp));
                                }
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_header)
                                    .hint_text("Header")
                                    .desired_width(84.0),
                            );
                            if widgets::icon_button(ui, Icon::Plus, "Add header", false, 24.0).clicked()
                                && !self.new_header.trim().is_empty()
                            {
                                action = Some(LibAction::AddHeader(pl));
                            }
                        });
                        ui.add_space(SPACE_2);
                    }
                });
        });
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(H_BOTTOMBAR)), Sense::hover());
        widgets::top_edge(ui.painter(), bar);
        let field = Rect::from_center_size(bar.center(), vec2(bar.width() - 2.0 * SPACE_3, 34.0));
        let r = ui
            .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| widgets::filter_field(ui, &mut self.filter, "Filter", Icon::Filter))
            .inner;
        if self.focus_filter {
            r.request_focus();
            self.focus_filter = false;
        }
        if let Some(item) = picked_item {
            // A song / presentation row (or a header) now has the focus (not its slides).
            self.sel_item = item;
            self.show_focus = ShowFocus::Items;
        }
        if let (Some(d), Some(to)) = (&dragging_header, header_drop) {
            if ui.input(|i| i.pointer.any_released()) {
                action = Some(LibAction::MoveItemTo(d.playlist, d.index, to));
                egui::DragAndDrop::clear_payload(ui.ctx());
            }
        }
        if let (Some(pl), Some((i, at))) = (playlist_id, color_pick) {
            self.header_color_pick = Some((pl, i, at));
        }
        self.header_color_popup(ui.ctx());
        self.rename.tick(ui.ctx());
        match renamed {
            Some((rename::HEADER, i, name)) => {
                if let Some(pl) = playlist_id {
                    self.mutate("", |lib| {
                        if let Some(PlaylistItem::Header(h)) = lib.playlists.iter_mut().find(|p| p.id == pl).and_then(|p| p.items.get_mut(i as usize)) {
                            h.name = name;
                        }
                    });
                }
            }
            Some((rename::PLAYLIST, id, name)) => self.mutate("", |lib| {
                if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == id) {
                    p.name = name;
                }
            }),
            Some((rename::LIBRARY, key, name)) => {
                self.mutate("", |lib| {
                    for p in lib.presentations.iter_mut().filter(|p| !p.folder.is_empty() && pp_import::lib_key(&p.folder) == key) {
                        p.folder = name.clone();
                    }
                });
                self.left_sel = LeftSel::Lib(pp_import::lib_key(&name));
            }
            _ => {}
        }
        if let Some(a) = action {
            self.apply_lib_action(a);
        }
        if let Some(name) = dropped_on {
            self.notify(format!("Added to \"{name}\""));
        }
    }

    /// The header selected in the open playlist: (playlist, item index).
    pub(super) fn selected_header(&self) -> Option<(u64, usize)> {
        let (LeftSel::Playlist(pl), Some(i)) = (self.left_sel, self.sel_item) else { return None };
        let p = self.lib.playlists.iter().find(|p| p.id == pl)?;
        matches!(p.items.get(i), Some(PlaylistItem::Header(_))).then_some((pl, i))
    }

    /// "Change Color…" on a playlist header: a small palette under it.
    fn header_color_popup(&mut self, ctx: &egui::Context) {
        let Some((pl, i, at)) = self.header_color_pick else { return };
        let current = match self.lib.playlists.iter().find(|p| p.id == pl).and_then(|p| p.items.get(i)) {
            Some(PlaylistItem::Header(h)) => h.color,
            _ => {
                self.header_color_pick = None;
                return;
            }
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.header_color_pick = None;
            return;
        }
        let t = theme();
        let mut picked: Option<Option<HeaderColor>> = None;
        const SW: f32 = 22.0;
        const COLS: usize = 6;
        let area = egui::Area::new(egui::Id::new("header_color_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                widgets::popup_frame().inner_margin(SPACE_3).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(SPACE_1_5, SPACE_1_5);
                    ui.label(egui::RichText::new("HEADER COLOR").font(ui::fonts::section_label()).color(t.text_muted));
                    // `None` first: back to the automatic section colour.
                    let opts: Vec<Option<HeaderColor>> = std::iter::once(None).chain(HeaderColor::ALL.iter().copied().map(Some)).collect();
                    for row in opts.chunks(COLS) {
                        ui.horizontal(|ui| {
                            for &c in row {
                                let (rect, r) = ui.allocate_exact_size(vec2(SW, SW), Sense::click());
                                let p = ui.painter();
                                let center = rect.center();
                                if c == current {
                                    p.circle_stroke(center, SW * 0.5, Stroke::new(2.0, t.text_primary));
                                } else if r.hovered() {
                                    p.circle_stroke(center, SW * 0.5, Stroke::new(1.5, t.border_strong));
                                }
                                match c {
                                    Some(c) => {
                                        p.circle_filled(center, SW * 0.5 - 4.0, header_color(c));
                                    }
                                    None => {
                                        // Automatic: a hollow ring with a slash.
                                        let rad = SW * 0.5 - 4.5;
                                        p.circle_stroke(center, rad, Stroke::new(1.5, t.text_muted));
                                        let d = rad * std::f32::consts::FRAC_1_SQRT_2;
                                        p.line_segment([center + vec2(-d, d), center + vec2(d, -d)], Stroke::new(1.5, t.text_muted));
                                    }
                                }
                                let r = r.on_hover_text(c.map_or("Automatic", HeaderColor::label));
                                if r.clicked() {
                                    picked = Some(c);
                                }
                            }
                        });
                    }
                });
            });
        if let Some(c) = picked {
            self.mutate("", |lib| {
                if let Some(PlaylistItem::Header(h)) = lib.playlists.iter_mut().find(|p| p.id == pl).and_then(|p| p.items.get_mut(i)) {
                    h.color = c;
                }
            });
            self.header_color_pick = None;
        } else if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() {
            self.header_color_pick = None;
        }
    }

    /// While a presentation (from the library list or the search popup), a
    /// playlist header or a media playlist is being dragged, its name follows the pointer.
    pub(super) fn drag_ghost(&self, ctx: &egui::Context) {
        let name = if let Some(d) = egui::DragAndDrop::payload::<DragPres>(ctx) {
            self.lib.presentation(d.0).map(|p| p.name.clone())
        } else if let Some(d) = egui::DragAndDrop::payload::<DragHeader>(ctx) {
            Some(d.name.to_uppercase())
        } else if let Some(d) = egui::DragAndDrop::payload::<super::bin::DragMediaPlaylist>(ctx) {
            self.lib.media_playlists.iter().find(|p| p.id == d.0).map(|p| p.name.clone())
        } else {
            return;
        };
        let (Some(pos), Some(name)) = (ctx.pointer_hover_pos(), name) else {
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let t = theme();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_ghost")));
        let g = painter.layout_no_wrap(name, ui::fonts::body(), t.text_primary);
        let rect = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(2.0 * SPACE_2_5, 2.0 * SPACE_1_5));
        painter.rect_filled(rect, CornerRadius::same(RADIUS_MD as u8), t.surface_hover);
        painter.rect_stroke(rect, CornerRadius::same(RADIUS_MD as u8), egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        painter.galley(rect.min + vec2(SPACE_2_5, SPACE_1_5), g, t.text_primary);
    }

    pub(super) fn apply_lib_action(&mut self, a: LibAction) {
        match a {
            LibAction::Select(id) => {
                self.sel_pres = Some(id);
                self.sel_slide = 0;
                if self.mode == Mode::Bible {
                    self.mode = Mode::Show;
                }
            }
            LibAction::Locate(id) => {
                let Some(p) = self.lib.presentation(id) else { return };
                self.left_sel = if p.folder.is_empty() {
                    LeftSel::Folder(Some(p.kind))
                } else {
                    LeftSel::Lib(pp_import::lib_key(&p.folder))
                };
                self.filter.clear();
                self.sel_pres = Some(id);
                self.sel_slide = 0;
                self.sel_item = None;
                self.show_focus = ShowFocus::Items;
                self.scroll_to_pres = Some(id);
            }
            LibAction::SelectPlaylist(id) => {
                self.sel_playlist = Some(id);
                self.left_sel = LeftSel::Playlist(id);
                self.sel_item = None;
                self.show_focus = ShowFocus::Playlists;
            }
            LibAction::NewPresentation => self.new_presentation(PresentationKind::Song),
            LibAction::AddToPlaylist(pl, id) => self.mutate("", |lib| {
                if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == pl) {
                    p.items.push(PlaylistItem::Presentation(id));
                }
            }),
            LibAction::Duplicate(id) => self.mutate("", |lib| {
                if let Some(mut copy) = lib.presentation(id).cloned() {
                    copy.id = lib.new_id();
                    copy.name.push_str(" (copy)");
                    for s in &mut copy.slides {
                        s.id = lib.new_id();
                    }
                    lib.presentations.push(copy);
                }
            }),
            LibAction::Delete(id) => {
                self.mutate("", |lib| {
                    lib.presentations.retain(|p| p.id != id);
                    for pl in &mut lib.playlists {
                        pl.items.retain(|i| *i != PlaylistItem::Presentation(id));
                    }
                });
                if self.sel_pres == Some(id) {
                    self.sel_pres = self.lib.presentations.first().map(|p| p.id);
                }
                self.notify("Deleted — Ctrl+Z to undo");
            }
            LibAction::DeletePlaylist(id) => {
                self.mutate("", |lib| lib.playlists.retain(|p| p.id != id));
                if self.left_sel == LeftSel::Playlist(id) {
                    self.left_sel = LeftSel::Folder(None);
                }
            }
            LibAction::MoveItem(pl, i, d) => {
                let mut moved = None;
                self.mutate("", |lib| {
                    if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == pl) {
                        let j = i as isize + d;
                        if j >= 0 && (j as usize) < p.items.len() {
                            p.items.swap(i, j as usize);
                            moved = Some(j as usize);
                        }
                    }
                });
                // The selection follows the row it was on.
                if moved.is_some() && self.sel_item == Some(i) {
                    self.sel_item = moved;
                }
            }
            LibAction::MoveItemTo(pl, from, to) => {
                // `to` is the index the item goes in front of (`usize::MAX`: the end).
                let mut landed = None;
                self.mutate("", |lib| {
                    if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == pl) {
                        if from < p.items.len() {
                            let to = to.min(p.items.len());
                            let dest = if to > from { to - 1 } else { to };
                            if dest != from {
                                let it = p.items.remove(from);
                                p.items.insert(dest, it);
                            }
                            landed = Some(dest);
                        }
                    }
                });
                if landed.is_some() {
                    self.sel_item = landed;
                    self.show_focus = ShowFocus::Items;
                }
            }
            LibAction::RemoveItem(pl, i) => self.mutate("", |lib| {
                if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == pl) {
                    if i < p.items.len() {
                        p.items.remove(i);
                    }
                }
            }),
            LibAction::AddHeader(pl) => {
                let h = std::mem::take(&mut self.new_header);
                self.mutate("", |lib| {
                    if let Some(p) = lib.playlists.iter_mut().find(|p| p.id == pl) {
                        p.items.push(PlaylistItem::header(h.trim()));
                    }
                });
            }
            LibAction::NewPlaylist => {
                let mut nid = 0;
                self.mutate("", |lib| {
                    nid = lib.new_id();
                    let n = lib.playlists.len() + 1;
                    lib.playlists.push(Playlist {
                        id: nid,
                        name: format!("Playlist {n}"),
                        items: Vec::new(),
                    });
                });
                self.sel_playlist = Some(nid);
                self.left_sel = LeftSel::Playlist(nid);
            }
        }
    }

    // -----------------------------------------------------------------
    // Right column: outputs, preview, clear strip, audio
    // -----------------------------------------------------------------

    pub(super) fn right_panel(&mut self, ui: &mut egui::Ui) {
        let t = theme();
        let cx = self.paint_ctx();
        ui.spacing_mut().item_spacing.y = 0.0;
        let pad = SPACE_4;
        let on_air = !self.live.is_clear();

        // Screen groups (chips) and whether anything is on screen.
        ui.add_space(SPACE_3);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_2;
            ui.add_space(pad);
            let tip = |name: &str, on: bool, key: &str| {
                format!("{name} screens are {}. Click to turn them {} ({key})", if on { "on" } else { "off" }, if on { "off" } else { "on" })
            };
            if widgets::status_chip(ui, "Audience", t.status_live, self.audience_open)
                .on_hover_text(tip("Audience", self.audience_open, "Ctrl+1"))
                .clicked()
            {
                self.audience_open = !self.audience_open;
            }
            if widgets::status_chip(ui, "Stage", t.status_ok, self.stage_open)
                .on_hover_text(tip("Stage", self.stage_open, "Ctrl+2"))
                .clicked()
            {
                self.stage_open = !self.stage_open;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(pad);
                let (word, ink) = if on_air { ("Live", t.text_primary) } else { ("Clear", t.text_disabled) };
                let font = ui::font(11.5, Weight::SemiBold);
                let w = ui.painter().layout_no_wrap(word.to_owned(), font.clone(), ink).size().x;
                let (rect, _) = ui.allocate_exact_size(vec2(16.0 + SPACE_1_5 + w, 26.0), Sense::hover());
                let icon = Rect::from_center_size(pos2(rect.min.x + 8.0, rect.center().y), vec2(16.0, 16.0));
                ui::icons::paint(ui.painter(), icon, Icon::Live, 16.0, if on_air { t.status_live } else { t.text_disabled });
                ui.painter().text(pos2(icon.max.x + SPACE_1_5, rect.center().y), Align2::LEFT_CENTER, word, font, ink);
            });
        });
        ui.add_space(SPACE_3);

        // Level meter + output preview.
        let full_w = ui.available_width();
        let meter_w = 10.0;
        let prev_w = (full_w - 2.0 * pad - meter_w - SPACE_2).max(80.0);
        let prev_h = prev_w * 9.0 / 16.0;
        let (row, _) = ui.allocate_exact_size(vec2(full_w, prev_h), Sense::hover());
        let meter = Rect::from_min_size(pos2(row.min.x + pad, row.min.y), vec2(meter_w, prev_h));
        let preview = Rect::from_min_size(pos2(meter.max.x + SPACE_2, row.min.y), vec2(prev_w, prev_h));

        // Real peaks from the audio callback.
        let playing = self
            .audio
            .shared
            .playing
            .load(std::sync::atomic::Ordering::Relaxed);
        let peaks = if playing {
            self.audio.shared.peaks()
        } else {
            [0.0; 2]
        };
        for c in 0..2 {
            self.meter[c] = peaks[c].max(self.meter[c] * 0.88);
            let bar = Rect::from_min_size(
                meter.min + vec2(c as f32 * 6.0, 0.0),
                vec2(4.0, meter.height()),
            );
            ui.painter().rect_filled(bar, 2.0, t.surface_inset);
            let h = bar.height() * self.meter[c].clamp(0.0, 1.0);
            let lvl = Rect::from_min_max(pos2(bar.min.x, bar.max.y - h), bar.max);
            let col = if self.meter[c] > 0.9 {
                t.status_live
            } else if self.meter[c] > 0.6 {
                t.accent
            } else {
                t.status_ok
            };
            ui.painter().rect_filled(lvl, 2.0, col);
        }

        // The preview is the projected picture: never themed, only framed.
        t.shadow_preview.paint_drop(ui.painter(), preview, RADIUS_2XL);
        self.paint_preview(&ui.painter().with_clip_rect(preview), preview, cx);
        widgets::corner_mask(ui.painter(), preview, RADIUS_2XL, t.surface_chrome, true, true);
        if on_air {
            ui.painter().rect_stroke(preview, CornerRadius::same(RADIUS_2XL as u8), Stroke::new(2.0, t.status_live), StrokeKind::Outside);
        } else {
            t.shadow_preview.paint_ring(ui.painter(), preview, RADIUS_2XL);
        }
        // Clear everything: a scrim button over the picture.
        let clear = Rect::from_center_size(preview.right_top() + vec2(-SPACE_2 - 15.0, SPACE_2 + 15.0), vec2(30.0, 30.0));
        let r = ui
            .interact(clear, ui.id().with("clear_all"), Sense::click())
            .on_hover_text("Clear everything (F1)");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear All"));
        ui.painter().circle_filled(clear.center(), 15.0, if r.hovered() { t.status_live } else { t.scrim });
        ui::icons::paint(ui.painter(), clear, Icon::X, 16.0, if r.hovered() { t.on_accent } else { t.on_projection });
        widgets::focus_ring(ui, &r, clear, 15.0);
        if r.clicked() {
            self.clear_all();
        }

        ui.add_space(SPACE_2_5);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_0_5;
            ui.add_space(pad);
            self.output_selector(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(pad - 2.0);
                self.clear_buttons(ui);
            });
        });
        ui.add_space(SPACE_3);
        self.audio_section(ui);
    }

    /// One clear button per layer; a `status-live` dot marks layers on screen.
    fn clear_buttons(&mut self, ui: &mut egui::Ui) {
        let t = theme();
        // Right-to-left, so listed in reverse.
        let buttons: [(Icon, &str, &str, u8); 6] = [
            (Icon::Video, "Clear media / video (F2)", "Video", 2),
            (Icon::Media, "Clear background (F2)", "Background", 2),
            (Icon::Slides, "Clear slide (F3)", "Slide", 3),
            (Icon::Cube, "Clear props (F4)", "Props", 4),
            (Icon::Send, "Clear messages (F6)", "Messages", 6),
            (Icon::Music, "Clear audio (F5)", "Audio", 5),
        ];
        for (i, (icon, tip, layer, which)) in buttons.into_iter().enumerate() {
            let active = match which {
                5 => self.audio_playing_id.is_some(),
                6 => self.live.message.is_some(),
                4 => !self.live.props.is_empty(),
                3 => self.live.slide.current.is_some(),
                _ => self.live.background.current.is_some(),
            };
            let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            let tip = if active { format!("{layer} on screen. {tip}") } else { tip.to_owned() };
            let r = widgets::icon_button_at(ui, rect, ("clear", i), icon, 18.0, &tip, false);
            if active {
                if !r.hovered() {
                    ui::icons::paint(ui.painter(), rect, icon, 18.0, t.text_primary);
                }
                widgets::badge_dot(ui.painter(), rect, t.status_live, t.surface_chrome);
            }
            if r.clicked() {
                match which {
                    5 => self.stop_audio(),
                    6 => self.live.message = None,
                    4 => self.live.props.clear(),
                    3 => self.clear_slide(),
                    _ => self.clear_background(),
                }
            }
        }
    }

    /// Audio transport card + audio bin (right column).
    fn audio_section(&mut self, ui: &mut egui::Ui) {
        let t = theme();
        let sh = self.audio.shared.clone();
        let playing = sh.playing.load(std::sync::atomic::Ordering::Relaxed);
        let (pos, dur) = (sh.position_secs(), sh.duration_secs());
        let title = self.audio.title();
        let mut restart: Option<AudioItem> = None;
        egui::Frame::new()
            .fill(t.surface_raised)
            .corner_radius(CornerRadius::same(RADIUS_3XL as u8))
            .stroke(Stroke::new(1.0, t.border_subtle))
            .inner_margin(egui::Margin { left: SPACE_4 as i8, right: SPACE_4 as i8, top: SPACE_3_5 as i8, bottom: SPACE_3 as i8 })
            .outer_margin(egui::Margin::symmetric(SPACE_4 as i8, 0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let w = ui.available_width();
                // Title.
                let (tr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                let (text, ink) = if title.is_empty() { ("No audio playing".to_owned(), t.text_muted) } else { (title.clone(), t.text_secondary) };
                let g = widgets::elided(ui.painter(), &text, ui::font(12.0, Weight::SemiBold), ink, w);
                ui.painter().galley(pos2(tr.center().x - g.size().x * 0.5, tr.center().y - g.size().y * 0.5), g, ink);
                // Progress.
                let (sr, _) = ui.allocate_exact_size(vec2(w, 4.0 + 14.0 + 8.0), Sense::hover());
                let track = Rect::from_min_size(pos2(sr.min.x, sr.min.y + 14.0), vec2(w, 4.0));
                ui.painter().rect_filled(track, 2.0, t.border_strong);
                let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
                if dur > 0.0 {
                    let fill = Rect::from_min_size(track.min, vec2(w * frac, 4.0));
                    ui.painter().rect_filled(fill, 2.0, t.accent);
                    let knob = pos2(track.min.x + w * frac, track.center().y);
                    ui.painter().circle_filled(knob, 7.0, Color32::WHITE);
                    ui.painter().circle_stroke(knob, 7.0, Stroke::new(1.0, t.border_strong));
                }
                // Times (tabular figures).
                let (mr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                widgets::tabular_text(ui.painter(), mr.left_center(), Align2::LEFT_CENTER, &fmt_secs(pos as f64), ui::fonts::caption(), t.text_muted);
                widgets::tabular_text(ui.painter(), mr.right_center(), Align2::RIGHT_CENTER, &fmt_secs(dur as f64), ui::fonts::caption(), t.text_muted);
                // Controls: restart, play / pause, stop, volume.
                let (cr, _) = ui.allocate_exact_size(vec2(w, 48.0 + SPACE_1_5), Sense::hover());
                let cy = cr.max.y - 24.0;
                let play_rect = Rect::from_center_size(pos2(cr.center().x, cy), vec2(48.0, 48.0));
                let back = Rect::from_center_size(pos2(play_rect.min.x - SPACE_3_5 - 19.0, cy), vec2(38.0, 38.0));
                let stop = Rect::from_center_size(pos2(play_rect.max.x + SPACE_3_5 + 19.0, cy), vec2(38.0, 38.0));
                let round_button = |ui: &egui::Ui, rect: Rect, id: &str, icon: Icon, label: &str| {
                    let r = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_text(label);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                    if r.hovered() {
                        ui.painter().circle_filled(rect.center(), rect.width() * 0.5, t.surface_hover);
                    }
                    ui::icons::paint(ui.painter(), rect, icon, 20.0, if r.hovered() { t.text_primary } else { t.text_secondary });
                    widgets::focus_ring(ui, &r, rect, rect.width() * 0.5);
                    r
                };
                if round_button(ui, back, "audio_restart", Icon::SkipBack, "Restart").clicked() {
                    restart = self
                        .audio_playing_id
                        .and_then(|id| self.lib.audio.iter().find(|a| a.id == id))
                        .cloned();
                }
                if round_button(ui, stop, "audio_stop", Icon::Square, "Stop").clicked() {
                    self.stop_audio();
                }
                let label = if playing { "Pause" } else { "Play" };
                let pr = ui.interact(play_rect, ui.id().with("audio_play"), Sense::click()).on_hover_text(label);
                pr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                t.shadow_play.paint_drop(ui.painter(), play_rect, 24.0);
                ui.painter().circle_filled(play_rect.center(), 24.0, if pr.hovered() { mix(t.accent, Color32::WHITE, 0.12) } else { t.accent });
                // The play triangle looks centred a little to the right.
                let glyph = if playing { play_rect } else { play_rect.translate(vec2(1.0, 0.0)) };
                ui::icons::paint_filled(ui.painter(), glyph, if playing { Icon::Pause } else { Icon::Play }, 22.0, t.on_accent);
                widgets::focus_ring(ui, &pr, play_rect, 24.0);
                if pr.clicked() {
                    self.audio.send(if playing { AudioCmd::Pause } else { AudioCmd::Resume });
                }
                // Volume on the right of the row.
                let vol_w = (cr.max.x - stop.max.x - SPACE_3 - 16.0 - SPACE_1_5).clamp(30.0, 72.0);
                let vol = Rect::from_min_size(pos2(cr.max.x - vol_w, cy - 9.0), vec2(vol_w, 18.0));
                let vi = Rect::from_center_size(pos2(vol.min.x - SPACE_1_5 - 8.0, cy), vec2(16.0, 16.0));
                ui::icons::paint(ui.painter(), vi, Icon::Volume, 16.0, t.text_muted);
                let mut v = sh.volume();
                let prev_slider = ui.spacing().slider_width;
                ui.spacing_mut().slider_width = vol_w;
                if ui
                    .put(vol, egui::Slider::new(&mut v, 0.0..=1.5).show_value(false))
                    .on_hover_text("Volume")
                    .changed()
                {
                    sh.set_volume(v);
                }
                ui.spacing_mut().slider_width = prev_slider;
            });
        if let Some(a) = restart {
            self.audio.send(AudioCmd::Play {
                path: PathBuf::from(&a.path),
                title: a.name,
            });
        }
        if let Some(e) = self.audio.error() {
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.add_space(SPACE_4);
                let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui::icons::paint(ui.painter(), ir, Icon::Warn, 16.0, t.status_live);
                ui.label(RichText::new(e).color(t.text_primary));
            });
        } else if self.audio.loading() {
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.add_space(SPACE_4);
                ui.spinner();
                ui.label("Loading audio…");
            });
        }
        let pick_audio = || {
            rfd::FileDialog::new()
                .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "aac"])
                .pick_files()
        };
        let mut add_paths: Option<Vec<PathBuf>> = None;
        if widgets::section_header(ui, "Audio", true).on_hover_text("Add audio files").clicked() {
            add_paths = pick_audio();
        }
        widgets::Row::new(widgets::Lead::Tile(widgets::Tile::Blue, Icon::Music), "Default").selected(true).show(ui);
        let n = self.lib.audio.len();
        if widgets::section_header(ui, &format!("{n} items"), true).on_hover_text("Add audio files").clicked() {
            add_paths = pick_audio();
        }
        let mut play: Option<AudioItem> = None;
        let mut stop = false;
        let mut remove = None;
        let footer_h = 34.0;
        let list_h = (ui.available_height() - footer_h).max(40.0);
        if self.lib.audio.is_empty() {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), list_h), Sense::hover());
            let zone = area.shrink2(vec2(SPACE_4, SPACE_1)).translate(vec2(0.0, -SPACE_1 * 0.5));
            if zone.height() > 96.0 {
                if widgets::drop_zone(ui, zone, "audio_import", "Import audio", "MP3, WAV, FLAC, OGG or M4A", false).clicked() {
                    add_paths = pick_audio();
                }
            } else {
                ui.painter().text(area.left_top() + vec2(18.0, SPACE_1_5), Align2::LEFT_TOP, "Add MP3, WAV, FLAC, OGG or M4A files with +", ui::font(12.0, Weight::Regular), t.text_muted);
            }
        } else {
            ui.allocate_ui(vec2(ui.available_width(), list_h), |ui| {
                ui.set_min_height(list_h);
                egui::ScrollArea::vertical()
                    .id_salt("audio_items")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for a in &self.lib.audio {
                            let is_playing = self.audio_playing_id == Some(a.id);
                            let icon = if is_playing { Icon::Volume } else { Icon::Music };
                            let mut row = widgets::Row::new(widgets::Lead::Icon(icon), &a.name).active(is_playing);
                            if is_playing {
                                row = row.trailing("Playing");
                            }
                            let r = row.show(ui).on_hover_text(&a.path);
                            if r.clicked() {
                                if is_playing {
                                    stop = true;
                                } else {
                                    play = Some(a.clone());
                                }
                            }
                            r.context_menu(|ui| {
                                if ui.button("Remove from bin").clicked() {
                                    remove = Some(a.id);
                                }
                            });
                        }
                    });
            });
        }
        // Status line.
        let (bar, bar_resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(footer_h)), Sense::hover());
        widgets::top_edge(ui.painter(), bar);
        let avg = self.frame_ms.iter().sum::<f32>() / self.frame_ms.len().max(1) as f32;
        let mut status = format!(
            "{:.0} fps · {}",
            1000.0 / avg.max(0.01),
            if self.dirty { "saving…" } else { "saved" }
        );
        if self.imports_pending > 0 {
            status.push_str(" · importing Bible…");
        }
        let sr = widgets::tabular_text(ui.painter(), bar.left_center() + vec2(SPACE_4, 0.0), Align2::LEFT_CENTER, &status, ui::font(11.0, Weight::Medium), t.text_muted);
        bar_resp.on_hover_text(format!("GPU: {}", self.gpu_info));
        if let Some((msg, at)) = &self.toast {
            if at.elapsed().as_secs_f32() < 6.0 {
                let g = widgets::elided(ui.painter(), msg, ui::font(11.5, Weight::SemiBold), t.accent_text, bar.max.x - sr.max.x - SPACE_3 - SPACE_4);
                ui.painter().galley(pos2(sr.max.x + SPACE_3, bar.center().y - g.size().y * 0.5), g, t.accent_text);
            }
        }
        if let Some(paths) = add_paths {
            self.mutate("", |l| {
                for p in paths {
                    let id = l.new_id();
                    let name = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Audio")
                        .to_owned();
                    l.audio.push(AudioItem {
                        id,
                        name,
                        path: p.display().to_string(),
                    });
                }
            });
        }
        if stop {
            self.stop_audio();
        }
        if let Some(a) = play {
            self.audio.send(AudioCmd::Play {
                path: PathBuf::from(&a.path),
                title: a.name.clone(),
            });
            self.audio_playing_id = Some(a.id);
        }
        if let Some(id) = remove {
            self.mutate("", |l| l.audio.retain(|a| a.id != id));
        }
    }
}

/// Drag-and-drop payload: a presentation (by id) on its way into a playlist.
#[derive(Clone, Copy)]
pub(super) struct DragPres(pub u64);

/// Drag-and-drop payload: a header being moved inside its playlist.
#[derive(Clone)]
pub(super) struct DragHeader {
    pub playlist: u64,
    pub index: usize,
    pub name: String,
}

/// A header's picked colour in the current theme: the design system's accent hues.
pub(super) fn header_color(c: HeaderColor) -> Color32 {
    let t = theme();
    match c {
        HeaderColor::Orange => t.accent_text,
        HeaderColor::Coral => t.group_tag_text,
        HeaderColor::Red => t.status_live,
        HeaderColor::Pink => t.group_chorus_text,
        HeaderColor::Violet => t.section_presentation,
        HeaderColor::Purple => t.group_bridge_text,
        HeaderColor::Blue => t.section_music,
        HeaderColor::Sky => t.group_verse_text,
        HeaderColor::Green => t.section_preshow,
        HeaderColor::Teal => t.status_ok,
        HeaderColor::Gray => t.group_blank_text,
    }
}

/// The list icon for each kind of library item.
pub(super) fn kind_icon(kind: PresentationKind) -> Icon {
    match kind {
        PresentationKind::Song => Icon::Music,
        PresentationKind::Presentation => Icon::Slides,
        PresentationKind::Scripture => Icon::Bible,
        PresentationKind::Theme => Icon::Theme,
    }
}
