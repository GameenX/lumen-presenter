//! Bottom bin: media, props, messages, timers, stage, screens & connections.

use super::*;

impl PresenterApp {
    pub(super) fn bin_panel(&mut self, ui: &mut egui::Ui) {
        self.media_drop_overlay(ui, ui.max_rect());
        let title = match self.bin {
            BinTab::Media => "MEDIA",
            BinTab::Props => "PROPS",
            BinTab::Messages => "MESSAGES",
            BinTab::Timers => "TIMERS",
            BinTab::Stage => "STAGE",
            BinTab::Screens => "SCREENS & CONNECTIONS",
        };
        if self.bin == BinTab::Media {
            self.media_tab(ui);
            return;
        }
        let t = theme();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let g = widgets::tracked(ui.painter(), title, ui::fonts::section_label(), t.text_muted, ui::fonts::SECTION_TRACKING);
        ui.painter().galley(pos2(rect.min.x + 18.0, rect.center().y - g.size().y * 0.5), g, t.text_muted);
        widgets::bottom_edge(ui.painter(), rect);
        egui::Frame::new()
            .fill(t.surface_chrome)
            .inner_margin(egui::Margin::symmetric(18, SPACE_3 as i8))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                match self.bin {
                    BinTab::Media => {}
                    BinTab::Props => self.props_tab(ui),
                    BinTab::Messages => self.messages_tab(ui),
                    BinTab::Timers => self.timers_tab(ui),
                    BinTab::Stage => self.stage_tab(ui),
                    BinTab::Screens => self.screens_tab(ui),
                }
            });
    }

    /// Media bin laid out like the original: category list on the left,
    /// numbered thumbnails on the right, tool row at the bottom.
    fn media_tab(&mut self, ui: &mut egui::Ui) {
        let cx = self.paint_ctx();
        let mut take: Option<Background> = None;
        let mut select = None;
        let mut delete = None;
        let mut apply_pres: Option<Background> = None;
        let mut add: Vec<(String, Background)> = Vec::new();
        let mut import = false;
        let mut new_mp: Option<bool> = None; // Some(is_folder)
        let mut del_mp: Option<u64> = None;
        let mut rename_mp: Option<(u64, String)> = None;
        let mut add_to_mp: Option<(u64, u64)> = None; // (playlist, media)
        let mut remove_from_mp: Option<(u64, u64)> = None;
        let mut move_mp: Option<(u64, Option<u64>)> = None; // (playlist, new parent folder)
        let mut fold_mp: Option<u64> = None; // folder to collapse / expand
        let mps: Vec<MediaPlaylist> = self.lib.media_playlists.clone();
        // After an undo the open playlist may be gone; fall back to Backgrounds.
        if let MediaCat::Playlist(pid) = self.media_cat {
            if !mps.iter().any(|p| p.id == pid && !p.folder) {
                self.media_cat = MediaCat::Backgrounds;
            }
        }
        let target_pls: Vec<(u64, String)> = mps
            .iter()
            .filter(|p| !p.folder)
            .map(|p| (p.id, p.name.clone()))
            .collect();
        let cur_items: Vec<u64> = match self.media_cat {
            MediaCat::Playlist(pid) => mps
                .iter()
                .find(|p| p.id == pid)
                .map(|p| p.items.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let full = ui.available_rect_before_wrap();
        // Two subpanels side by side: the playlist list (resizable, can be hidden) and the content.
        let list_open = !self.lib.settings.media_list_hidden;
        let max_list_w = (full.width() - 260.0).max(MEDIA_LIST_MIN_W);
        let cat_w = if list_open { self.lib.settings.media_list_w.clamp(MEDIA_LIST_MIN_W, max_list_w) } else { 0.0 };
        let mut toggle_list = false;
        let editor_w = if self.sel_media.is_some() { 300.0 } else { 0.0 };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            // Category column
            if list_open { ui.vertical(|ui| {
                ui.set_width(cat_w);
                ui.set_min_height(full.height());
                let plus = widgets::section_header(ui, "Media", true);
                egui::Popup::menu(&plus).show(|ui| {
                    if ui.button("New Playlist").clicked() {
                        new_mp = Some(false);
                    }
                    if ui.button("New Playlist Folder").clicked() {
                        new_mp = Some(true);
                    }
                });
                for (cat, name, icon) in [
                    (MediaCat::Backgrounds, "Backgrounds", Icon::Media),
                    (MediaCat::Videos, "Videos", Icon::Video),
                    (MediaCat::Inputs, "Video Input", Icon::Camera),
                ] {
                    if widgets::Row::new(widgets::Lead::Icon(icon), name).tint(theme().group_bridge_bar).selected(self.media_cat == cat).show(ui).clicked() {
                        self.media_cat = cat;
                        self.media_folder_sel = None;
                        self.rename.row_double_clicked();
                    }
                }
                let pointer_here = ui.ui_contains_pointer();
                // User playlists scroll on their own, so adding playlists never grows the drawer.
                let list_h = (full.max.y - ui.cursor().min.y).max(34.0);
                let mut rows_bottom = ui.cursor().min.y;
                let list = egui::ScrollArea::vertical()
                    .id_salt("media_playlists")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        rows_bottom = ui.cursor().min.y;
                        // User playlists: folders first-level, their playlists indented.
                        let roots = mps.iter().filter(|p| p.parent.is_none());
                        for root in roots {
                            let mut rows = vec![(root, 0)];
                            if root.folder && !root.collapsed {
                                rows.extend(mps.iter().filter(|c| c.parent == Some(root.id)).map(|c| (c, 1)));
                            }
                            for (p, depth) in rows {
                                let icon = if p.folder { Icon::Folder } else { Icon::List };
                                let sel = if p.folder {
                                    self.media_folder_sel == Some(p.id)
                                } else {
                                    self.media_cat == MediaCat::Playlist(p.id)
                                };
                                // In-place name box (Windows-style rename).
                                if self.rename.editing(rename::MEDIA_PLAYLIST, p.id) {
                                    let r = widgets::Row::new(widgets::Lead::Icon(icon), "").tint(theme().group_bridge_bar).selected(true).editing(true).show(ui);
                                    let mut box_rect = widgets::Row::label_rect(widgets::Lead::Icon(icon), r.rect);
                                    box_rect.min.x += depth as f32 * 16.0;
                                    if let Some(name) = self.rename.edit_box(ui, box_rect, rename::MEDIA_PLAYLIST, p.id, ui::fonts::body()) {
                                        rename_mp = Some((p.id, name));
                                    }
                                    continue;
                                }
                                let label = format!("{}{}", "    ".repeat(depth), p.name);
                                // A playlist being dragged over this folder row lights it up.
                                let dragged = egui::DragAndDrop::payload::<DragMediaPlaylist>(ui.ctx()).map(|d| d.0);
                                let next = ui.available_rect_before_wrap();
                                let over = p.folder
                                    && dragged.is_some()
                                    && ui.rect_contains_pointer(Rect::from_min_size(next.min, vec2(next.width(), 34.0)));
                                let r = widgets::Row::new(widgets::Lead::Icon(icon), &label)
                                    .tint(theme().group_bridge_bar)
                                    .selected(sel)
                                    .draggable(!p.folder)
                                    .drop_target(over)
                                    .show(ui);
                                rows_bottom = r.rect.max.y;
                                // Folders: a chevron on the right folds / unfolds their playlists.
                                let mut toggle = false;
                                if p.folder {
                                    let chev = Rect::from_center_size(pos2(r.rect.max.x - SPACE_2_5 - 14.0, r.rect.center().y), vec2(22.0, 22.0));
                                    let cr = ui.interact(chev, ui.scope_id().with(("mp_fold", p.id)), Sense::click());
                                    if cr.hovered() {
                                        ui.painter().rect_filled(chev, CornerRadius::same(RADIUS_SM as u8), theme().surface_hover);
                                    }
                                    let ic = if p.collapsed { Icon::ChevR } else { Icon::ChevD };
                                    ui::icons::paint(ui.painter(), chev.shrink(4.0), ic, 14.0, theme().text_muted);
                                    let cr = cr.on_hover_text(if p.collapsed { "Expand folder" } else { "Collapse folder" });
                                    toggle = cr.clicked() || r.double_clicked();
                                }
                                if toggle {
                                    fold_mp = Some(p.id);
                                }
                                if !p.folder {
                                    r.dnd_set_drag_payload(DragMediaPlaylist(p.id));
                                } else if let Some(d) = r.dnd_release_payload::<DragMediaPlaylist>() {
                                    move_mp = Some((d.0, Some(p.id)));
                                }
                                if r.clicked() {
                                    // Second click on the selected row: rename after a pause.
                                    self.rename.row_clicked(ui, rename::MEDIA_PLAYLIST, p.id, &p.name, sel);
                                    if !sel {
                                        if p.folder {
                                            self.media_folder_sel = Some(p.id);
                                        } else {
                                            self.media_cat = MediaCat::Playlist(p.id);
                                            self.media_folder_sel = None;
                                        }
                                    }
                                }
                                if r.double_clicked() {
                                    self.rename.row_double_clicked();
                                }
                                if sel && pointer_here {
                                    self.rename.f2(ui, rename::MEDIA_PLAYLIST, p.id, &p.name);
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Rename").clicked() {
                                        self.rename.start(rename::MEDIA_PLAYLIST, p.id, &p.name);
                                        ui.close();
                                    }
                                    if p.folder && ui.button("New Playlist in Folder").clicked() {
                                        new_mp = Some(false);
                                        self.media_new_parent = Some(p.id);
                                        ui.close();
                                    }
                                    if ui.button("Delete").clicked() {
                                        del_mp = Some(p.id);
                                        ui.close();
                                    }
                                });
                            }
                        }
                    });
                // Empty space under the list: drop a playlist here to take it out of its folder.
                if let Some(d) = egui::DragAndDrop::payload::<DragMediaPlaylist>(ui.ctx()) {
                    let view = list.inner_rect;
                    let rest = Rect::from_min_max(pos2(view.min.x, rows_bottom.max(view.min.y)), view.max);
                    let in_folder = mps.iter().any(|p| p.id == d.0 && p.parent.is_some());
                    if in_folder && rest.height() > 0.0 && ui.rect_contains_pointer(rest) {
                        let r = Rect::from_min_size(rest.min, vec2(rest.width(), 34.0f32.min(rest.height()))).shrink2(vec2(SPACE_2_5, 1.0));
                        ui.painter().rect_stroke(r, CornerRadius::same(RADIUS_MD as u8), egui::Stroke::new(1.5, theme().accent), egui::StrokeKind::Inside);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Move out of folder", ui::fonts::body(), theme().text_secondary);
                        if ui.input(|i| i.pointer.any_released()) {
                            egui::DragAndDrop::clear_payload(ui.ctx());
                            move_mp = Some((d.0, None));
                        }
                    }
                }
                self.rename.tick(ui.ctx());
            }); }
            // Thumbnails
            ui.vertical(|ui| {
                let w = (full.width() - cat_w - editor_w).max(200.0);
                ui.set_width(w);
                // Fill the drawer's height even with the list hidden, or the
                // resizable bottom panel shrinks back to the content on release.
                ui.set_min_height(full.height());
                let (head, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
                widgets::left_edge(ui.painter(), Rect::from_min_size(head.min, vec2(w, full.height())));
                let cat_name = match self.media_cat {
                    MediaCat::Backgrounds => "Backgrounds",
                    MediaCat::Videos => "Videos",
                    MediaCat::Inputs => "Video Input",
                    MediaCat::Playlist(pid) => mps
                        .iter()
                        .find(|p| p.id == pid)
                        .map(|p| p.name.as_str())
                        .unwrap_or("Playlist"),
                };
                // Show / hide the playlist list subpanel.
                let tb = Rect::from_center_size(head.left_center() + vec2(SPACE_2 + 13.0, 0.0), vec2(26.0, 26.0));
                let tip = if list_open { "Hide media playlists" } else { "Show media playlists" };
                if widgets::icon_button_at(ui, tb, "media_list_toggle", Icon::Cols, 16.0, tip, list_open).clicked() {
                    toggle_list = true;
                }
                ui.painter().text(
                    pos2(tb.max.x + SPACE_2, head.center().y),
                    Align2::LEFT_CENTER,
                    cat_name,
                    ui::fonts::body_strong(),
                    theme().text_primary,
                );
                let grid_h = (full.height() - 34.0 - 40.0).max(60.0);
                egui::Frame::new().fill(theme().surface_app).show(ui, |ui| {
                    ui.set_min_size(vec2(w, grid_h));
                    egui::ScrollArea::vertical()
                        .id_salt("media")
                        .max_height(grid_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(SPACE_3);
                            ui.spacing_mut().item_spacing = vec2(SPACE_4, SPACE_3_5);
                            // Side margin on every row of the grid, not just the first.
                            egui::Frame::new().inner_margin(egui::Margin::symmetric(SPACE_4 as i8, 0)).show(ui, |ui| { ui.horizontal_wrapped(|ui| {
                                let cat = self.media_cat;
                                // A playlist keeps the order items were added in.
                                let items: Vec<&MediaItem> = match cat {
                                    MediaCat::Playlist(_) => cur_items
                                        .iter()
                                        .filter_map(|id| self.lib.media.iter().find(|m| m.id == *id))
                                        .collect(),
                                    _ => self
                                        .lib
                                        .media
                                        .iter()
                                        .filter(|m| match (&m.background, cat) {
                                            (Background::Video { .. }, MediaCat::Videos) => true,
                                            (Background::Capture { .. }, MediaCat::Inputs) => true,
                                            (
                                                Background::Video { .. }
                                                | Background::Capture { .. },
                                                _,
                                            ) => false,
                                            (_, MediaCat::Backgrounds) => true,
                                            _ => false,
                                        })
                                        .collect(),
                                };
                                let tw = 172.0;
                                for (n, m) in items.into_iter().enumerate() {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(tw, tw * 9.0 / 16.0 + 26.0),
                                        Sense::click(),
                                    );
                                    let t = theme();
                                    let live = self.live.background.current.as_ref()
                                        == Some(&m.background);
                                    if live {
                                        t.shadow_card_selected.paint_drop(ui.painter(), rect, RADIUS_LG);
                                    } else {
                                        t.shadow_card.paint_drop(ui.painter(), rect, RADIUS_LG);
                                    }
                                    let thumb =
                                        Rect::from_min_size(rect.min, vec2(tw, tw * 9.0 / 16.0));
                                    compositor::paint_gradient_mesh(
                                        ui.painter(),
                                        thumb,
                                        &m.background,
                                        1.0,
                                        cx.time,
                                    );
                                    if matches!(
                                        m.background,
                                        Background::Video { .. } | Background::Capture { .. }
                                    ) {
                                        // No frame to show yet: the system's video mark.
                                        ui::icons::paint(ui.painter(), thumb, Icon::Video, 34.0, with_alpha(t.on_projection, 0.55));
                                    }
                                    widgets::corner_mask(ui.painter(), thumb, RADIUS_LG, t.surface_app, true, false);
                                    let bar = Rect::from_min_max(pos2(rect.min.x, thumb.max.y), rect.max);
                                    let bar_r = CornerRadius { nw: 0, ne: 0, sw: RADIUS_LG as u8, se: RADIUS_LG as u8 };
                                    ui.painter().rect_filled(bar, bar_r, t.surface_card);
                                    ui.painter().rect_filled(bar, bar_r, t.group_blank_bar);
                                    let num = widgets::tabular_text(ui.painter(), bar.left_center() + vec2(SPACE_2_5, 0.0), Align2::LEFT_CENTER, &format!("{}", n + 1), ui::fonts::slide_number(), t.group_blank_text);
                                    let g = widgets::elided(ui.painter(), &m.name, ui::fonts::slide_label(), t.group_blank_text, bar.max.x - num.max.x - 7.0 - SPACE_2_5);
                                    ui.painter().galley(pos2(num.max.x + 7.0, bar.center().y - g.size().y * 0.5), g, t.group_blank_text);
                                    // On screen: accent ring. Chosen for editing: neutral ring.
                                    if live {
                                        t.shadow_card_selected.paint_ring(ui.painter(), rect, RADIUS_LG);
                                    } else if self.sel_media == Some(m.id) {
                                        ui.painter().rect_stroke(rect, CornerRadius::same(RADIUS_LG as u8), Stroke::new(2.0, t.text_secondary), StrokeKind::Outside);
                                    } else if resp.hovered() {
                                        ui.painter().rect_stroke(rect, CornerRadius::same(RADIUS_LG as u8), Stroke::new(1.0, t.border_strong), StrokeKind::Outside);
                                    } else {
                                        t.shadow_card.paint_ring(ui.painter(), rect, RADIUS_LG);
                                    }
                                    widgets::focus_ring(ui, &resp, rect, RADIUS_LG);
                                    if resp.clicked() {
                                        take = Some(m.background.clone());
                                        select = Some(m.id);
                                    }
                                    resp.context_menu(|ui| {
                                        if ui
                                            .button("Use as background of selected presentation")
                                            .clicked()
                                        {
                                            apply_pres = Some(m.background.clone());
                                        }
                                        if !target_pls.is_empty() {
                                            ui.menu_button("Add to playlist", |ui| {
                                                for (pid, pname) in &target_pls {
                                                    if ui.button(pname).clicked() {
                                                        add_to_mp = Some((*pid, m.id));
                                                        ui.close();
                                                    }
                                                }
                                            });
                                        }
                                        if let MediaCat::Playlist(pid) = cat {
                                            if ui.button("Remove from playlist").clicked() {
                                                remove_from_mp = Some((pid, m.id));
                                                ui.close();
                                            }
                                        }
                                        if ui.button("Delete").clicked() {
                                            delete = Some(m.id);
                                        }
                                    });
                                }
                            }); });
                        });
                });
                // Tool row
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(SPACE_1_5, 0.0);
                    ui.add_space(SPACE_3);
                    // One "+" with a menu for every way of adding media (like the original's tool row).
                    let plus = widgets::icon_button(ui, Icon::Plus, "Add media", false, 34.0);
                    // LUMEN_MEDIA_PLUS=1 keeps this menu open (for checks).
                    static SHOW_PLUS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                    if *SHOW_PLUS.get_or_init(|| std::env::var_os("LUMEN_MEDIA_PLUS").is_some()) {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&plus));
                    }
                    egui::Popup::menu(&plus).show(|ui| {
                        ui.set_min_width(190.0);
                        if ui.button("Import from computer…").clicked() {
                            import = true;
                        }
                        ui.separator();
                        if ui.button("Color").clicked() {
                            add.push(("Color".into(), Background::Solid(Rgba::rgb(30, 60, 120))));
                        }
                        if ui.button("Gradient").clicked() {
                            add.push((
                                "Gradient".into(),
                                Background::Linear {
                                    a: Rgba::rgb(20, 20, 60),
                                    b: Rgba::rgb(120, 40, 90),
                                    angle_deg: 45.0,
                                },
                            ));
                        }
                        if ui.button("Motion").clicked() {
                            add.push((
                                "Motion".into(),
                                Background::Motion {
                                    a: Rgba::rgb(10, 40, 40),
                                    b: Rgba::rgb(40, 140, 120),
                                    speed: 0.3,
                                },
                            ));
                        }
                        if ui.button("Video Input").clicked() {
                            add.push((
                                "Camera 1".into(),
                                Background::Capture { name: "Camera 1".into() },
                            ));
                        }
                    });
                    ui.add(egui::Separator::default().vertical().spacing(SPACE_2));
                    self.transition_control(ui, TransTarget::Media);
                });
            });
            if self.sel_media.is_some() {
                ui.vertical(|ui| {
                    ui.set_width(editor_w);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(SPACE_3 as i8))
                        .show(ui, |ui| self.media_editor(ui));
                });
            }
        });
        // Divider between the two subpanels: drag to resize the list.
        let list_rect = Rect::from_min_max(full.min, pos2(full.min.x + cat_w, full.max.y));
        let content_rect = Rect::from_min_max(pos2(full.min.x + cat_w, full.min.y), full.max);
        if list_open {
            let grip = Rect::from_center_size(pos2(list_rect.max.x, full.center().y), vec2(8.0, full.height()));
            let r = ui.interact(grip, ui.scope_id().with("media_split"), Sense::click_and_drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                ui.painter().vline(list_rect.max.x, full.y_range(), Stroke::new(2.0, with_alpha(theme().accent, 0.7)));
            }
            if r.dragged() {
                let w = (cat_w + r.drag_delta().x).clamp(MEDIA_LIST_MIN_W, max_list_w);
                if w != self.lib.settings.media_list_w {
                    self.lib.settings.media_list_w = w;
                    self.mark_dirty();
                }
            }
            // Double-click the divider: back to the default width.
            if r.double_clicked() {
                self.lib.settings.media_list_w = 170.0;
                self.mark_dirty();
            }
        }
        if toggle_list {
            // A view setting: saved, but not an undo step.
            self.lib.settings.media_list_hidden = list_open;
            self.mark_dirty();
        }
        if list_open {
            self.focus_pane(ui, list_rect, Pane::MediaList);
        }
        self.focus_pane(ui, content_rect, Pane::Media);
        if let Some(id) = fold_mp {
            // A view state, not an edit: saved with the library but kept out of undo.
            if let Some(p) = self.lib.media_playlists.iter_mut().find(|p| p.id == id) {
                p.collapsed = !p.collapsed;
                self.mark_dirty();
            }
        }
        if let Some((id, parent)) = move_mp {
            if mps.iter().any(|p| p.id == id && p.parent != parent) {
                self.mutate("", |lib| {
                    if let Some(p) = lib.media_playlists.iter_mut().find(|p| p.id == id) {
                        p.parent = parent;
                    }
                    if let Some(f) = lib.media_playlists.iter_mut().find(|p| Some(p.id) == parent) {
                        f.collapsed = false;
                    }
                });
                if let Some(f) = parent {
                    if let Some(name) = mps.iter().find(|p| p.id == f).map(|p| p.name.clone()) {
                        self.notify(format!("Moved into \"{name}\""));
                    }
                }
            }
        }
        if let Some(folder) = new_mp {
            let parent = self.media_new_parent.take().filter(|_| !folder);
            let mut nid = 0;
            self.mutate("", |l| {
                nid = l.new_id();
                // First free "Playlist N" / "Folder N" (counting can repeat after deletes).
                let base = if folder { "Folder" } else { "Playlist" };
                let name = (1..)
                    .map(|n| format!("{base} {n}"))
                    .find(|s| !l.media_playlists.iter().any(|p| &p.name == s))
                    .unwrap_or_default();
                l.media_playlists.push(MediaPlaylist {
                    id: nid,
                    name,
                    folder,
                    parent,
                    items: Vec::new(),
                    collapsed: false,
                });
                // A new playlist inside a folded folder stays visible.
                if let Some(f) = l.media_playlists.iter_mut().find(|p| Some(p.id) == parent) {
                    f.collapsed = false;
                }
            });
            if !folder {
                self.media_cat = MediaCat::Playlist(nid);
            }
        }
        if let Some((id, name)) = rename_mp {
            // Shared key: typing a name is one undo step, not one per letter.
            self.mutate(&format!("media_pl_name{id}"), |l| {
                if let Some(p) = l.media_playlists.iter_mut().find(|p| p.id == id) {
                    p.name = name;
                }
            });
        }
        if let Some(id) = del_mp {
            self.delete_media_playlist(id);
        }
        if let Some((pl, mid)) = add_to_mp {
            self.mutate("", |l| {
                if let Some(p) = l.media_playlists.iter_mut().find(|p| p.id == pl) {
                    if !p.items.contains(&mid) {
                        p.items.push(mid);
                    }
                }
            });
        }
        if let Some((pl, mid)) = remove_from_mp {
            self.mutate("", |l| {
                if let Some(p) = l.media_playlists.iter_mut().find(|p| p.id == pl) {
                    p.items.retain(|i| *i != mid);
                }
            });
        }
        if import {
            add.extend(pick_media_files());
        }
        self.add_media(add);
        if let Some(bg) = take {
            let (k, s) = self.media_transition();
            self.live.background.set(Some(bg), k, s);
        }
        if select.is_some() {
            self.show_focus = ShowFocus::Media;
            self.sel_media = select;
        }
        if let Some(id) = delete {
            self.mutate("", |l| {
                l.media.retain(|m| m.id != id);
                for p in &mut l.media_playlists {
                    p.items.retain(|i| *i != id);
                }
            });
            if self.sel_media == Some(id) {
                self.sel_media = None;
            }
        }
        if let (Some(bg), Some(pid)) = (apply_pres, self.sel_pres) {
            self.mutate("", |l| {
                if let Some(p) = l.presentation_mut(pid) {
                    p.background = Some(bg);
                }
            });
        }
    }

    /// Add new media items (from the "+" menu, the file picker or a file drop).
    /// Inside an open media playlist they also join that playlist.
    /// Delete a media playlist, or a folder together with its playlists.
    pub(super) fn delete_media_playlist(&mut self, id: u64) {
        let Some(name) = self.lib.media_playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()) else {
            return;
        };
        self.mutate("", |l| {
            l.media_playlists.retain(|p| p.id != id && p.parent != Some(id));
        });
        if let MediaCat::Playlist(cur) = self.media_cat {
            if !self.lib.media_playlists.iter().any(|p| p.id == cur) {
                self.media_cat = MediaCat::Backgrounds;
            }
        }
        if self.media_folder_sel == Some(id) {
            self.media_folder_sel = None;
        }
        self.notify(format!("Deleted \"{name}\" — Ctrl+Z to undo"));
    }

    pub(super) fn add_media(&mut self, add: Vec<(String, Background)>) {
        if add.is_empty() {
            return;
        }
        let video_note = add.iter().find_map(|(_, bg)| match bg {
            Background::Video { path } if !crate::media::video_supported() => crate::media::open_video(path).err(),
            _ => None,
        });
        if let Some(e) = video_note {
            self.notify(format!("{e} — shown as a placeholder"));
        }
        // Inside a playlist, new media also goes into that playlist;
        // otherwise show the list the (last) new item belongs to.
        let into = match self.media_cat {
            MediaCat::Playlist(pid) => Some(pid),
            _ => {
                self.media_cat = match add.last().map(|(_, bg)| bg) {
                    Some(Background::Video { .. }) => MediaCat::Videos,
                    Some(Background::Capture { .. }) => MediaCat::Inputs,
                    _ => MediaCat::Backgrounds,
                };
                None
            }
        };
        let mut last = 0;
        self.mutate("", |l| {
            for (name, background) in add {
                let id = l.new_id();
                l.media.push(MediaItem { id, name, background });
                if let Some(p) = into.and_then(|pid| l.media_playlists.iter_mut().find(|p| p.id == pid)) {
                    p.items.push(id);
                }
                last = id;
            }
        });
        self.sel_media = Some(last);
    }

    /// Files dragged from the computer: pictures and videos dropped anywhere on
    /// the window go into the Media drawer (opened if needed). The drag position
    /// isn't reported on every system, so the whole window accepts the drop
    /// and the drawer lights up to show where it lands.
    pub(super) fn handle_media_drop(&mut self, ctx: &egui::Context) {
        let mut paths: Vec<std::path::PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        // LUMEN_MEDIA_DROP="a.png;b.mp4": pretend these were dropped at start (for checks).
        if !self.media_drop_test_done {
            self.media_drop_test_done = true;
            if let Ok(list) = std::env::var("LUMEN_MEDIA_DROP") {
                paths.extend(list.split(';').filter(|s| !s.is_empty()).map(std::path::PathBuf::from));
            }
        }
        if paths.is_empty() {
            return;
        }
        let mut items = Vec::new();
        let mut skipped = Vec::new();
        for p in &paths {
            match media_from_path(p) {
                Some(it) => items.push(it),
                None => skipped.push(
                    p.file_name().and_then(|f| f.to_str()).unwrap_or("file").to_owned(),
                ),
            }
        }
        if !skipped.is_empty() {
            self.notify(format!("Not a picture or video, skipped: {}", skipped.join(", ")));
        }
        if items.is_empty() {
            return;
        }
        let n = items.len();
        self.bin = BinTab::Media;
        self.bin_open = true;
        self.add_media(items);
        if self.mode == Mode::Edit || self.mode == Mode::Bible {
            self.notify(format!("Imported {n} into Media"));
        }
    }

    /// While files are dragged over the window, highlight the drawer as the drop target.
    fn media_drop_overlay(&self, ui: &egui::Ui, area: Rect) {
        static FORCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let force = *FORCE.get_or_init(|| std::env::var_os("LUMEN_MEDIA_DROP_HOVER").is_some());
        let n = ui.ctx().input(|i| i.raw.hovered_files.len());
        if n == 0 && !force {
            return;
        }
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("media_drop")));
        let t = theme();
        let r = area.shrink(SPACE_1_5);
        // A scrim is dark in both themes, so the text on it is on-projection.
        p.rect_filled(r, CornerRadius::same(RADIUS_3XL as u8), with_alpha(t.scrim, 0.88));
        widgets::dashed_rect(&p, r.shrink(1.0), RADIUS_3XL, t.accent);
        let what = if n > 1 { format!("{n} files") } else { "pictures or videos".to_owned() };
        ui::icons::paint(&p, Rect::from_center_size(r.center() - vec2(0.0, 14.0), vec2(28.0, 28.0)), Icon::Download, 28.0, t.accent);
        p.text(
            r.center() + vec2(0.0, 20.0),
            Align2::CENTER_CENTER,
            format!("Drop {what} to import them into Media"),
            ui::font(14.0, Weight::SemiBold),
            t.on_projection,
        );
    }

    /// Stage display: preview, message to the stage, which timer shows.
    fn stage_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            let h = (ui.available_height() - 4.0).max(80.0);
            let w = h * 16.0 / 9.0;
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            compositor::paint_stage(ui.painter(), rect, &self.live, &clock_text());
            widgets::corner_mask(ui.painter(), rect, RADIUS_LG, theme().surface_chrome, true, true);
            theme().shadow_preview.paint_ring(ui.painter(), rect, RADIUS_LG);
            ui.add_space(SPACE_4);
            ui.vertical(|ui| {
                section_header(ui, "MESSAGE TO STAGE");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.stage_msg_input).hint_text("e.g. Wrap up in 5 minutes").desired_width(260.0));
                    if ui.button("Send").clicked() {
                        self.live.stage_message = self.stage_msg_input.trim().to_owned();
                    }
                    if ui.button("Clear").clicked() {
                        self.live.stage_message.clear();
                    }
                });
                ui.add_space(6.0);
                section_header(ui, "TIMER ON STAGE");
                let current = self
                    .stage_timer
                    .and_then(|id| self.lib.timers.iter().find(|t| t.id == id))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "None".into());
                let mut pick = self.stage_timer;
                egui::ComboBox::from_id_salt("stage_timer").selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, "None");
                    for t in &self.lib.timers {
                        ui.selectable_value(&mut pick, Some(t.id), &t.name);
                    }
                });
                self.stage_timer = pick;
                ui.add_space(6.0);
                let label = if self.stage_open { "Stage screen is open" } else { "Stage screen is closed" };
                if widgets::status_chip(ui, label, theme().status_ok, self.stage_open).on_hover_text("Open or close the stage screens (Ctrl+2)").clicked() {
                    self.stage_open = !self.stage_open;
                }
                ui.add_space(SPACE_1);
                widgets::hint(ui, "Shows the current and next slide, slide notes, the clock and a timer for the people on stage.");
            });
        });
    }

    fn media_editor(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.sel_media else {
            ui.label(
                RichText::new(
                    "Click a background to put it on screen. Select one to edit it here.",
                )
                .small()
                .color(theme().text_muted),
            );
            return;
        };
        let Some(m) = self.lib.media.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        let mut item = m.clone();
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut item.name).desired_width(140.0));
        });
        ui.horizontal_wrapped(|ui| match &mut item.background {
            Background::Solid(c) => color_edit(ui, c),
            Background::Linear { a, b, angle_deg } => {
                color_edit(ui, a);
                color_edit(ui, b);
                ui.add(
                    egui::DragValue::new(angle_deg)
                        .range(0.0..=360.0)
                        .suffix("°"),
                );
            }
            Background::Radial { a, b } => {
                color_edit(ui, a);
                color_edit(ui, b);
            }
            Background::Motion { a, b, speed } => {
                color_edit(ui, a);
                color_edit(ui, b);
                ui.add(egui::Slider::new(speed, 0.0..=2.0).text("speed"));
            }
            Background::Video { path } | Background::Image { path } => {
                // A long path wraps (breaking inside words) instead of
                // stretching the drawer past its edge.
                ui.add(egui::Label::new(RichText::new(path.as_str()).small()).wrap());
            }
            Background::Capture { name } => {
                ui.text_edit_singleline(name);
            }
        });
        if item != m {
            let was_live = self.live.background.current.as_ref() == Some(&m.background);
            let new_bg = item.background.clone();
            self.mutate(&format!("media{id}"), |l| {
                if let Some(x) = l.media.iter_mut().find(|x| x.id == id) {
                    *x = item;
                }
            });
            if was_live {
                self.live.background.current = Some(new_bg);
            }
        }
    }

    fn props_tab(&mut self, ui: &mut egui::Ui) {
        let mut toggle: Option<Prop> = None;
        let mut add: Option<(&str, PropKind)> = None;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(330.0);
                for p in &self.lib.props {
                    let on = self.live.props.iter().any(|(x, _)| x.id == p.id);
                    ui.horizontal(|ui| {
                        let t = theme();
                        let b = egui::Button::new(RichText::new(if on { "ON" } else { "OFF" }).font(ui::fonts::toolbar_label()).color(if on { t.on_accent } else { t.text_muted }))
                            .fill(if on { t.accent } else { t.surface_hover })
                            .min_size(vec2(46.0, 24.0));
                        if ui.add(b).clicked() {
                            toggle = Some(p.clone());
                        }
                        if ui
                            .selectable_label(self.sel_prop == Some(p.id), &p.name)
                            .clicked()
                        {
                            self.sel_prop = Some(p.id);
                        }
                    });
                }
                ui.add_space(SPACE_1_5);
                ui.horizontal(|ui| {
                    widgets::hint(ui, "Add");
                    if ui.button("Logo").clicked() {
                        add = Some((
                            "Logo",
                            PropKind::Logo {
                                text: "LOGO".into(),
                            },
                        ));
                    }
                    if ui.button("Lower third").clicked() {
                        add = Some((
                            "Lower third",
                            PropKind::LowerThird {
                                title: "Name".into(),
                                subtitle: "Title".into(),
                            },
                        ));
                    }
                    if ui.button("Watermark").clicked() {
                        add = Some((
                            "Watermark",
                            PropKind::Watermark {
                                text: "Watermark".into(),
                            },
                        ));
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| self.prop_editor(ui));
        });
        if let Some(p) = toggle {
            self.toggle_prop(&p);
        }
        if let Some((name, kind)) = add {
            let mut nid = 0;
            self.mutate("", |l| {
                nid = l.new_id();
                l.props.push(Prop {
                    id: nid,
                    name: name.into(),
                    kind,
                    color: Rgba::rgb(220, 110, 30),
                });
            });
            self.sel_prop = Some(nid);
        }
    }

    fn prop_editor(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.sel_prop else {
            ui.label(
                RichText::new("Props sit above the background and under the slide text. Select one to edit it.").small().color(theme().text_muted),
            );
            return;
        };
        let Some(orig) = self.lib.props.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let mut p = orig.clone();
        let mut delete = false;
        egui::Grid::new("prop")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut p.name);
                ui.end_row();
                match &mut p.kind {
                    PropKind::Logo { text } | PropKind::Watermark { text } => {
                        ui.label("Text");
                        ui.text_edit_singleline(text);
                        ui.end_row();
                    }
                    PropKind::LowerThird { title, subtitle } => {
                        ui.label("Title");
                        ui.text_edit_singleline(title);
                        ui.end_row();
                        ui.label("Subtitle");
                        ui.text_edit_singleline(subtitle);
                        ui.end_row();
                    }
                }
                ui.label("Accent");
                color_edit(ui, &mut p.color);
                ui.end_row();
            });
        if ui.small_button("Delete prop").clicked() {
            delete = true;
        }
        if p != orig {
            for (lp, _) in &mut self.live.props {
                if lp.id == id {
                    *lp = p.clone();
                }
            }
            self.mutate(&format!("prop{id}"), |l| {
                if let Some(x) = l.props.iter_mut().find(|x| x.id == id) {
                    *x = p;
                }
            });
        }
        if delete {
            self.mutate("", |l| l.props.retain(|x| x.id != id));
            self.live.props.retain(|(x, _)| x.id != id);
            self.sel_prop = None;
        }
    }

    fn messages_tab(&mut self, ui: &mut egui::Ui) {
        let mut show: Option<String> = None;
        let mut save: Option<String> = None;
        let mut remove = None;
        let mut hide = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(420.0);
                section_header(ui, "AUDIENCE MESSAGE");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.message_input)
                            .hint_text("Type a message")
                            .desired_width(250.0),
                    );
                    let m = self.message_input.trim().to_owned();
                    if ui.button("Show").clicked() && !m.is_empty() {
                        show = Some(m.clone());
                    }
                    if ui.button("Save").clicked() && !m.is_empty() {
                        save = Some(m);
                    }
                });
                if let Some((m, _)) = &self.live.message {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("On screen: {m}")).color(theme().accent_text));
                        hide = ui.button("Hide").clicked();
                    });
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                section_header(ui, "SAVED MESSAGES");
                egui::ScrollArea::vertical().id_salt("msgs").show(ui, |ui| {
                    for (i, m) in self.lib.messages.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.small_button("Show").clicked() {
                                show = Some(m.clone());
                            }
                            ui.label(m);
                            if widgets::icon_button(ui, Icon::X, "Delete message", false, 24.0).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            });
        });
        if hide {
            self.live.message = None;
        }
        if let Some(m) = show {
            self.live.message = Some((m, Instant::now()));
        }
        if let Some(m) = save {
            self.mutate("", |l| l.messages.push(m));
        }
        if let Some(i) = remove {
            self.mutate("", |l| {
                if i < l.messages.len() {
                    l.messages.remove(i);
                }
            });
        }
    }

    fn timers_tab(&mut self, ui: &mut egui::Ui) {
        let local = local_secs();
        let mut edits: Vec<Timer> = Vec::new();
        let mut remove = None;
        let mut add: Option<(String, TimerKind)> = None;
        let mut show_aud: Option<bool> = None;
        let mut stage_pick: Option<u64> = None;
        ui.horizontal_top(|ui| {
            let list_w = (ui.available_width() - 270.0).max(300.0);
            ui.vertical(|ui| {
                ui.set_width(list_w);
                egui::ScrollArea::vertical()
                    .id_salt("timers")
                    .show(ui, |ui| {
                        egui::Grid::new("timers_grid")
                            .num_columns(6)
                            .spacing([10.0, 4.0])
                            .show(ui, |ui| {
                                for t in &self.lib.timers {
                                    let mut tt = t.clone();
                                    let on_stage = self.stage_timer == Some(t.id);
                                    if ui
                                        .radio(on_stage, "")
                                        .on_hover_text("Show on stage display")
                                        .clicked()
                                    {
                                        stage_pick = Some(t.id);
                                    }
                                    ui.add_sized(
                                        [150.0, 20.0],
                                        egui::TextEdit::singleline(&mut tt.name),
                                    );
                                    match &mut tt.kind {
                                        TimerKind::Countdown { secs } => {
                                            let mut mins = *secs as f32 / 60.0;
                                            if ui
                                                .add(
                                                    egui::DragValue::new(&mut mins)
                                                        .range(0.0..=600.0)
                                                        .speed(0.25)
                                                        .suffix(" min"),
                                                )
                                                .changed()
                                            {
                                                *secs = (mins * 60.0).round() as u32;
                                            }
                                        }
                                        TimerKind::CountdownTo { hour, minute } => {
                                            ui.horizontal(|ui| {
                                                ui.label("to");
                                                ui.add(egui::DragValue::new(hour).range(0..=23));
                                                ui.label(":");
                                                ui.add(egui::DragValue::new(minute).range(0..=59));
                                            });
                                        }
                                        TimerKind::Elapsed => {
                                            ui.label("elapsed");
                                        }
                                    }
                                    let v = t.display_secs(local);
                                    // Overrun: status colour plus the minus sign in the text.
                                    let col = if v < 0.0 { theme().status_live } else { theme().text_primary };
                                    widgets::tabular_label(ui, &fmt_secs(v), ui::font(16.0, Weight::SemiBold), col);
                                    ui.horizontal(|ui| {
                                        if !matches!(t.kind, TimerKind::CountdownTo { .. }) {
                                            let running = t.running_since.is_some();
                                            if widgets::icon_button(ui, if running { Icon::Pause } else { Icon::Play }, if running { "Pause" } else { "Start" }, running, 26.0).clicked()
                                            {
                                                if let Some(s) = tt.running_since.take() {
                                                    tt.accumulated += s.elapsed().as_secs_f64();
                                                } else {
                                                    tt.running_since = Some(Instant::now());
                                                }
                                            }
                                            if widgets::icon_button(ui, Icon::Replay, "Reset", false, 26.0).clicked() {
                                                tt.accumulated = 0.0;
                                                tt.running_since = if running {
                                                    Some(Instant::now())
                                                } else {
                                                    None
                                                };
                                            }
                                        }
                                    });
                                    if widgets::icon_button(ui, Icon::X, "Delete timer", false, 24.0).clicked() {
                                        remove = Some(t.id);
                                    }
                                    ui.end_row();
                                    if tt != *t || tt.running_since != t.running_since {
                                        edits.push(tt);
                                    }
                                }
                            });
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                widgets::tabular_label(ui, &clock_text(), ui::font(28.0, Weight::Bold), theme().text_primary);
                let mut show = self.lib.settings.show_timer_on_audience;
                if ui
                    .checkbox(&mut show, "Show stage timer on audience output")
                    .changed()
                {
                    show_aud = Some(show);
                }
                ui.add_space(SPACE_1_5);
                ui.horizontal(|ui| {
                    widgets::hint(ui, "Add");
                    if ui.button("Countdown").clicked() {
                        add = Some(("Countdown".into(), TimerKind::Countdown { secs: 600 }));
                    }
                    if ui.button("To time").clicked() {
                        add = Some((
                            "Start time".into(),
                            TimerKind::CountdownTo {
                                hour: 11,
                                minute: 0,
                            },
                        ));
                    }
                    if ui.button("Elapsed").clicked() {
                        add = Some(("Elapsed".into(), TimerKind::Elapsed));
                    }
                });
            });
        });
        if stage_pick.is_some() {
            self.stage_timer = stage_pick;
        }
        if let Some(show) = show_aud {
            self.mutate("", |l| l.settings.show_timer_on_audience = show);
        }
        if let Some((name, kind)) = add {
            self.mutate("", |l| {
                let id = l.new_id();
                l.timers.push(Timer {
                    id,
                    name,
                    kind,
                    accumulated: 0.0,
                    running_since: None,
                });
            });
        }
        for e in edits {
            // Start/stop is runtime state: apply without an undo step.
            let only_runtime = self
                .lib
                .timers
                .iter()
                .find(|t| t.id == e.id)
                .is_some_and(|t| t.name == e.name && t.kind == e.kind);
            if only_runtime {
                if let Some(t) = self.lib.timers.iter_mut().find(|t| t.id == e.id) {
                    *t = e;
                }
            } else {
                let id = e.id;
                self.mutate(&format!("timer{id}"), |l| {
                    if let Some(t) = l.timers.iter_mut().find(|t| t.id == id) {
                        *t = e;
                    }
                });
            }
        }
        if let Some(id) = remove {
            self.mutate("", |l| l.timers.retain(|t| t.id != id));
        }
    }

    fn screens_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(440.0);
                section_header(ui, "SCREENS");
                for s in &self.lib.settings.screens {
                    let group_on = match s.kind {
                        ScreenKind::Audience => self.audience_open,
                        ScreenKind::Stage => self.stage_open,
                    };
                    ui.horizontal(|ui| {
                        let t = theme();
                        let (dr, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                        if group_on {
                            ui.painter().circle_filled(dr.center(), 4.0, if s.kind == ScreenKind::Audience { t.status_live } else { t.status_ok });
                        } else {
                            ui.painter().circle_stroke(dr.center(), 3.25, Stroke::new(1.5, t.text_disabled));
                        }
                        ui.label(RichText::new(&s.name).font(ui::fonts::body_strong()).color(t.text_primary));
                        ui.label(RichText::new(if group_on { "On" } else { "Off" }).color(t.text_secondary));
                        ui.label(RichText::new(format!("{:?} · {} · {}×{}", s.kind, s.output.label(), s.resolution[0], s.resolution[1])).color(theme().text_muted));
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Configure Screens…").on_hover_text("Ctrl+Alt+1").clicked() {
                        self.screen_cfg_open = true;
                    }
                    if ui.button("Edit Looks…").on_hover_text("Ctrl+Shift+1").clicked() {
                        self.looks_open = true;
                    }
                    ui.checkbox(&mut self.audience_open, "Audience (Ctrl+1)");
                    ui.checkbox(&mut self.stage_open, "Stage (Ctrl+2)");
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                section_header(ui, "CONNECTIONS");
                for i in Integration::ALL {
                    ui.horizontal(|ui| {
                        let mut off = false;
                        ui.add_enabled(false, egui::Checkbox::new(&mut off, RichText::new(i.label()).strong()));
                        if let Err(e) = i.status() {
                            ui.label(RichText::new(format!("— {e}")).small().color(theme().text_muted));
                        }
                    })
                    .response
                    .on_hover_text(i.detail());
                }
            });
        });
    }
}

const VIDEO_EXTS: [&str; 6] = ["mp4", "mov", "mkv", "webm", "avi", "m4v"];
const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// "Import from computer…": pick any number of pictures and videos.
/// Each becomes a media item named after its file.
fn pick_media_files() -> Vec<(String, Background)> {
    let all: Vec<&str> = IMAGE_EXTS.iter().chain(VIDEO_EXTS.iter()).copied().collect();
    let Some(files) = rfd::FileDialog::new()
        .set_title("Import media")
        .add_filter("Pictures and videos", &all)
        .add_filter("Pictures", &IMAGE_EXTS)
        .add_filter("Videos", &VIDEO_EXTS)
        .pick_files()
    else {
        return Vec::new();
    };
    files.iter().filter_map(|f| media_from_path(f)).collect()
}

/// A picture or video file as a media item named after the file; None for other files.
pub(super) fn media_from_path(f: &std::path::Path) -> Option<(String, Background)> {
    let ext = f.extension()?.to_str()?.to_ascii_lowercase();
    let name = f.file_stem().and_then(|s| s.to_str()).unwrap_or("Media").to_owned();
    let path = f.display().to_string();
    if VIDEO_EXTS.contains(&ext.as_str()) {
        Some((name, Background::Video { path }))
    } else if IMAGE_EXTS.contains(&ext.as_str()) {
        Some((name, Background::Image { path }))
    } else {
        None
    }
}

/// Narrowest the media playlist list subpanel can be dragged.
const MEDIA_LIST_MIN_W: f32 = 120.0;

/// Drag-and-drop payload: a media playlist (by id) being moved into a folder.
#[derive(Clone, Copy)]
pub(super) struct DragMediaPlaylist(pub u64);
