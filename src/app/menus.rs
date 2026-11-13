//! Menu bar (laid out like the original's menus) and keyboard shortcuts.
//!
//! Every menu item and shortcut maps to a [`Cmd`], so a command behaves the
//! same whether it comes from the menu or the keyboard.

use super::*;
use egui::{KeyboardShortcut, Modifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cmd {
    About,
    Preferences,
    Quit,
    NewPresentation,
    NewPlaylist,
    ImportBible,
    ImportSong,
    ImportClipboard,
    ImportPptx,
    ImportPptxText,
    ImportProPresenter,
    ImportBackup,
    ExportPresentation,
    ExportLibrary,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    DeleteSlide,
    Search,
    NewSlide,
    NextSlide,
    PrevSlide,
    NextBackground,
    PrevBackground,
    ClearAll,
    ClearSlide,
    ClearMedia,
    ClearProps,
    ClearAudio,
    ClearMessages,
    ClearAnnouncements,
    ClearToLogo,
    ShowTriggered,
    RevealInLibrary,
    StageOnly,
    ToggleAudience,
    ToggleStage,
    EditLooks,
    EditStageLayouts,
    ConfigureScreens,
    CaptureSettings,
    ViewShow,
    ViewEdit,
    ViewReflow,
    ViewBible,
    ToggleContinuous,
    ViewTimers,
    ViewMessages,
    ViewProps,
    ViewStage,
    ViewMediaBin,
    ToggleTestPattern,
    ThemeDark,
    ThemeLight,
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
const CTRL_ALT: Modifiers = Modifiers { alt: true, ..Modifiers::COMMAND };
const ALT: Modifiers = Modifiers::ALT;

/// Shortcut table (most specific modifier combinations first).
fn shortcuts() -> Vec<(Cmd, KeyboardShortcut)> {
    use Cmd::*;
    let k = KeyboardShortcut::new;
    vec![
        (ConfigureScreens, k(CTRL_ALT, Key::Num1)),
        (ViewBible, k(CTRL_ALT, Key::B)),
        (RevealInLibrary, k(CTRL_ALT, Key::L)),
        (NewSlide, k(CTRL_SHIFT, Key::N)),
        (EditLooks, k(CTRL_SHIFT, Key::Num1)),
        (ViewTimers, k(CTRL_SHIFT, Key::C)),
        (ViewProps, k(CTRL_SHIFT, Key::P)),
        (ViewMediaBin, k(CTRL_SHIFT, Key::V)),
        (Redo, k(CTRL_SHIFT, Key::Z)),
        (Preferences, k(CTRL, Key::Comma)),
        (Quit, k(CTRL, Key::Q)),
        (NewPresentation, k(CTRL, Key::N)),
        (Undo, k(CTRL, Key::Z)),
        (Redo, k(CTRL, Key::Y)),
        (Cut, k(CTRL, Key::X)),
        (Copy, k(CTRL, Key::C)),
        (Paste, k(CTRL, Key::V)),
        (Duplicate, k(CTRL, Key::D)),
        (Search, k(CTRL, Key::F)),
        (ShowTriggered, k(CTRL, Key::L)),
        (StageOnly, k(CTRL, Key::Num0)),
        (ToggleAudience, k(CTRL, Key::Num1)),
        (ToggleStage, k(CTRL, Key::Num2)),
        (EditStageLayouts, k(CTRL, Key::Num4)),
        (ViewShow, k(CTRL, Key::S)),
        (ViewEdit, k(CTRL, Key::E)),
        (ViewReflow, k(CTRL, Key::R)),
        (ViewMessages, k(CTRL, Key::M)),
        (NextBackground, k(ALT, Key::ArrowRight)),
        (PrevBackground, k(ALT, Key::ArrowLeft)),
        (ViewStage, k(ALT, Key::S)),
        (ClearAll, k(NONE, Key::F1)),
        (ClearSlide, k(NONE, Key::F2)),
        (ClearMedia, k(NONE, Key::F3)),
        (ClearProps, k(NONE, Key::F4)),
        (ClearAudio, k(NONE, Key::F5)),
        (ClearMessages, k(NONE, Key::F6)),
        (ClearAnnouncements, k(NONE, Key::F7)),
        (ClearToLogo, k(NONE, Key::F12)),
        (Delete, k(NONE, Key::Delete)),
        (NextSlide, k(NONE, Key::ArrowRight)),
        (PrevSlide, k(NONE, Key::ArrowLeft)),
        (NextSlide, k(NONE, Key::Space)),
        (NextSlide, k(NONE, Key::PageDown)),
        (NextSlide, k(NONE, Key::ArrowDown)),
        (PrevSlide, k(NONE, Key::PageUp)),
        (PrevSlide, k(NONE, Key::ArrowUp)),
    ]
}

/// Commands that must never be stolen from a text field being typed in.
fn conflicts_with_typing(cmd: Cmd, sc: &KeyboardShortcut) -> bool {
    let plain = sc.modifiers == NONE && !matches!(sc.logical_key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F12);
    plain || matches!(cmd, Cmd::Undo | Cmd::Redo | Cmd::Cut | Cmd::Copy | Cmd::Paste | Cmd::NextBackground | Cmd::PrevBackground)
}

impl PresenterApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let mut fired = Vec::new();
        ctx.input_mut(|i| {
            for (cmd, sc) in shortcuts() {
                if typing && conflicts_with_typing(cmd, &sc) {
                    continue;
                }
                if i.consume_shortcut(&sc) {
                    fired.push(cmd);
                }
            }
        });
        for cmd in fired {
            self.run(cmd, ctx);
        }
    }

    pub(super) fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        use Cmd::*;
        match cmd {
            About => self.about_open = true,
            Preferences => self.prefs_open = true,
            Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            NewPresentation => self.new_presentation(PresentationKind::Presentation),
            NewPlaylist => self.apply_lib_action(LibAction::NewPlaylist),
            ImportBible => self.mode = Mode::Bible,
            ImportSong => self.import_song(),
            ImportClipboard => self.import_clipboard(),
            ImportPptx => self.import_pptx(false),
            ImportPptxText => self.import_pptx(true),
            ImportProPresenter => self.open_pp_import(),
            ImportBackup => self.import_backup(),
            ExportPresentation => self.export_presentation(),
            ExportLibrary => self.export_library(),
            Undo => self.undo(),
            Redo => self.redo(),
            Cut => {
                self.copy_slide();
                self.delete_slide();
            }
            Copy => self.copy_slide(),
            Paste => self.paste_slide(),
            Duplicate if self.mode == Mode::Edit && self.edit_obj >= editor::OBJ_EXTRA && self.edit_obj != editor::OBJ_NONE => {
                if let Some(pid) = self.sel_pres {
                    let i = (self.edit_obj - editor::OBJ_EXTRA) as usize;
                    self.duplicate_element(pid, self.sel_slide, i);
                }
            }
            Duplicate if self.mode == Mode::Show && self.show_focus == ShowFocus::Items => {
                if let Some(pid) = self.sel_pres.filter(|_| self.selected_header().is_none()) {
                    self.apply_lib_action(LibAction::Duplicate(pid));
                }
            }
            Duplicate => {
                if let Some(pid) = self.sel_pres {
                    self.apply_slide_action(pid, SlideAction::Duplicate(self.sel_slide));
                }
            }
            // Whatever is selected in the pane clicked last.
            Delete => self.delete_in_pane(),
            DeleteSlide => self.delete_slide(),
            Search => {
                self.search_open = true;
                self.search_focus = true;
            }
            NewSlide => {
                if let Some(pid) = self.sel_pres {
                    self.apply_slide_action(pid, SlideAction::Add);
                }
            }
            NextSlide => self.step(true),
            PrevSlide => self.step(false),
            NextBackground => self.cycle_background(true),
            PrevBackground => self.cycle_background(false),
            ClearAll => self.clear_all(),
            ClearSlide => self.clear_slide(),
            ClearMedia => self.clear_background(),
            ClearProps => self.live.props.clear(),
            ClearAudio => self.stop_audio(),
            ClearMessages => self.live.message = None,
            ClearAnnouncements => {
                if self.lib.settings.show_timer_on_audience {
                    self.mutate("", |l| l.settings.show_timer_on_audience = false);
                }
            }
            ClearToLogo => {
                self.clear_slide();
                self.clear_background();
                self.live.message = None;
                self.live.props.clear();
                if let Some(logo) = self.lib.props.iter().find(|p| matches!(p.kind, PropKind::Logo { .. })).cloned() {
                    self.live.props.push((logo, Instant::now()));
                }
            }
            ShowTriggered => {
                if let Some((pid, idx)) = self.live.slide.current.as_ref().and_then(|s| s.source) {
                    if pid != SCRIPTURE_SOURCE {
                        self.sel_pres = Some(pid);
                        self.sel_slide = idx;
                        self.mode = Mode::Show;
                    }
                }
            }
            RevealInLibrary => {
                if let Some(p) = self.sel_pres.and_then(|id| self.lib.presentation(id)) {
                    self.left_sel = LeftSel::Folder(Some(p.kind));
                    self.filter.clear();
                }
            }
            StageOnly => {
                let slide = self.sel_pres.and_then(|id| self.lib.presentation(id)).and_then(|p| self.live_slide_of(p, self.sel_slide));
                self.live.stage_only = if self.live.stage_only.is_some() && self.live.stage_only == slide { None } else { slide };
            }
            ToggleAudience => self.audience_open = !self.audience_open,
            ToggleStage => self.stage_open = !self.stage_open,
            EditLooks => self.looks_open = true,
            EditStageLayouts | ViewStage => self.open_bin(BinTab::Stage),
            ConfigureScreens => self.screen_cfg_open = true,
            CaptureSettings => self.open_bin(BinTab::Screens),
            ViewShow => self.mode = Mode::Show,
            ViewEdit => self.mode = Mode::Edit,
            ViewReflow => self.mode = Mode::Reflow,
            ViewBible => self.mode = Mode::Bible,
            ToggleContinuous => {
                let v = !self.lib.settings.continuous_playlist;
                self.mutate("", |l| l.settings.continuous_playlist = v);
            }
            ViewTimers => self.open_bin(BinTab::Timers),
            ViewMessages => self.open_bin(BinTab::Messages),
            ViewProps => self.open_bin(BinTab::Props),
            ViewMediaBin => {
                if self.bin_open && self.bin == BinTab::Media && self.mode != Mode::Bible && self.mode != Mode::Edit {
                    self.bin_open = false;
                } else {
                    self.open_bin(BinTab::Media);
                    if self.mode == Mode::Edit {
                        self.mode = Mode::Show;
                    }
                }
            }
            ToggleTestPattern => self.live.test_pattern = !self.live.test_pattern,
            ThemeDark | ThemeLight => {
                let light = cmd == ThemeLight;
                self.lib.settings.ui_light = light;
                crate::ui::theme::set_light(ctx, light);
                self.mark_dirty();
            }
        }
    }

    // -----------------------------------------------------------------
    // Menu bar
    // -----------------------------------------------------------------

    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut cmd: Option<Cmd> = None;
        let has_pres = self.sel_pres.is_some();
        let has_slide = self.sel_pres.and_then(|id| self.lib.presentation(id)).is_some_and(|p| !p.slides.is_empty());
        egui::MenuBar::new()
            .style(|style: &mut egui::Style| {
                egui::containers::menu::menu_style(style);
                // Roomier hover/open highlight on the top-level buttons.
                style.spacing.button_padding = egui::vec2(8.0, 3.0);
            })
            .ui(ui, |ui| {
            ui.menu_button("Lumen Presenter", |ui| {
                item(ui, &mut cmd, Cmd::About, "About Lumen Presenter", "", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::Preferences, "Preferences…", "Ctrl+,", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::Quit, "Quit", "Ctrl+Q", true);
            });
            ui.menu_button("File", |ui| {
                item(ui, &mut cmd, Cmd::NewPresentation, "New Presentation", "Ctrl+N", true);
                item(ui, &mut cmd, Cmd::NewPlaylist, "New Playlist", "", true);
                ui.separator();
                ui.menu_button("Import", |ui| {
                    item(ui, &mut cmd, Cmd::ImportBible, "Bible…", "", true);
                    item(ui, &mut cmd, Cmd::ImportClipboard, "Song from Clipboard", "", true);
                    item(ui, &mut cmd, Cmd::ImportSong, "Song from text file…", "", true);
                    ui.separator();
                    item(ui, &mut cmd, Cmd::ImportPptx, "PowerPoint…", "", self.pptx_rx.is_none());
                    item(ui, &mut cmd, Cmd::ImportPptxText, "PowerPoint - Extract Text…", "", self.pptx_rx.is_none());
                    ui.separator();
                    item(ui, &mut cmd, Cmd::ImportProPresenter, "From ProPresenter 7…", "", true);
                    item(ui, &mut cmd, Cmd::ImportBackup, "Library backup…", "", true);
                });
                ui.separator();
                ui.menu_button("Export", |ui| {
                    item(ui, &mut cmd, Cmd::ExportPresentation, "Presentation as text…", "", has_pres);
                    item(ui, &mut cmd, Cmd::ExportLibrary, "Library backup…", "", true);
                });
                ui.separator();
                ui.add_enabled(false, egui::Button::new("Print").shortcut_text("Ctrl+P"))
                    .on_disabled_hover_text("Printing is not included in this version");
            });
            ui.menu_button("Edit", |ui| {
                item(ui, &mut cmd, Cmd::Undo, "Undo", "Ctrl+Z", self.history.can_undo());
                item(ui, &mut cmd, Cmd::Redo, "Redo", "Ctrl+Y", self.history.can_redo());
                ui.separator();
                item(ui, &mut cmd, Cmd::Cut, "Cut", "Ctrl+X", has_slide);
                item(ui, &mut cmd, Cmd::Copy, "Copy", "Ctrl+C", has_slide);
                item(ui, &mut cmd, Cmd::Paste, "Paste", "Ctrl+V", self.clipboard.is_some() && has_pres);
                ui.separator();
                item(ui, &mut cmd, Cmd::Duplicate, "Duplicate", "Ctrl+D", has_slide);
                item(ui, &mut cmd, Cmd::Delete, "Delete", "Del", has_slide);
                ui.separator();
                item(ui, &mut cmd, Cmd::Search, "Search", "Ctrl+F", true);
            });
            ui.menu_button("Presentation", |ui| {
                item(ui, &mut cmd, Cmd::NewSlide, "New Slide", "Ctrl+Shift+N", has_pres);
                ui.separator();
                item(ui, &mut cmd, Cmd::NextSlide, "Next Slide", "Right", true);
                item(ui, &mut cmd, Cmd::PrevSlide, "Previous Slide", "Left", true);
                item(ui, &mut cmd, Cmd::NextBackground, "Next Background", "Alt+Right", true);
                item(ui, &mut cmd, Cmd::PrevBackground, "Previous Background", "Alt+Left", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::ClearAll, "Clear All", "F1", true);
                item(ui, &mut cmd, Cmd::ClearSlide, "Clear Slide", "F2", true);
                item(ui, &mut cmd, Cmd::ClearMedia, "Clear Media", "F3", true);
                item(ui, &mut cmd, Cmd::ClearProps, "Clear Props", "F4", true);
                item(ui, &mut cmd, Cmd::ClearAudio, "Clear Audio", "F5", true);
                item(ui, &mut cmd, Cmd::ClearMessages, "Clear Messages", "F6", true);
                item(ui, &mut cmd, Cmd::ClearAnnouncements, "Clear Announcements", "F7", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::ClearToLogo, "Clear to Logo", "F12", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::ShowTriggered, "Show Triggered Presentation", "Ctrl+L", self.live.slide.current.is_some());
                item(ui, &mut cmd, Cmd::RevealInLibrary, "Reveal in Library", "Ctrl+Alt+L", has_pres);
                ui.separator();
                item(ui, &mut cmd, Cmd::StageOnly, "Show Slide on Stage Screens Only", "Ctrl+0", has_slide);
            });
            if self.mode == Mode::Edit {
                ui.menu_button("Editor", |ui| {
                    item(ui, &mut cmd, Cmd::NewSlide, "New Slide", "Ctrl+Shift+N", has_pres);
                    item(ui, &mut cmd, Cmd::Duplicate, "Duplicate Slide", "Ctrl+D", has_slide);
                    item(ui, &mut cmd, Cmd::Delete, "Delete Element", "Del", has_slide);
                    item(ui, &mut cmd, Cmd::DeleteSlide, "Delete Slide", "", has_slide);
                    ui.separator();
                    if ui.button("Zoom In").clicked() {
                        self.edit_zoom = (self.edit_zoom * 1.25).min(4.0);
                    }
                    if ui.button("Zoom Out").clicked() {
                        self.edit_zoom = (self.edit_zoom / 1.25).max(0.1);
                    }
                    if ui.button("Zoom to Fit").clicked() {
                        self.edit_zoom = 0.0;
                    }
                    ui.checkbox(&mut self.edit_grid, "Show Grid");
                });
            }
            ui.menu_button("Screens", |ui| {
                section_label(ui, "Audience");
                toggle_item(ui, &mut cmd, Cmd::ToggleAudience, "Enable", "Ctrl+1", self.audience_open);
                let live_name = self.live_look().name;
                ui.menu_button(RichText::new(format!("Live: {live_name}")).italics(), |ui| {
                    for look in self.lib.settings.looks.clone() {
                        if ui.selectable_label(look.id == self.lib.settings.live_look, &look.name).clicked() {
                            self.set_live_look(look.id);
                            ui.close();
                        }
                    }
                });
                item(ui, &mut cmd, Cmd::EditLooks, "Edit Looks…", "Ctrl+Shift+1", true);
                ui.separator();
                section_label(ui, "Stage");
                toggle_item(ui, &mut cmd, Cmd::ToggleStage, "Enable", "Ctrl+2", self.stage_open);
                item(ui, &mut cmd, Cmd::EditStageLayouts, "Edit Layouts…", "Ctrl+4", true);
                ui.separator();
                item(ui, &mut cmd, Cmd::ConfigureScreens, "Configure Screens…", "Ctrl+Alt+1", true);
                ui.separator();
                ui.add_enabled(false, egui::Button::new("Start Streaming"))
                    .on_disabled_hover_text("Streaming is not included in this version");
                item(ui, &mut cmd, Cmd::CaptureSettings, "Capture Settings…", "", true);
            });
            ui.menu_button("View", |ui| {
                toggle_item(ui, &mut cmd, Cmd::ViewShow, "Show", "Ctrl+S", self.mode == Mode::Show);
                toggle_item(ui, &mut cmd, Cmd::ViewEdit, "Presentation Editor", "Ctrl+E", self.mode == Mode::Edit);
                toggle_item(ui, &mut cmd, Cmd::ViewReflow, "Reflow Editor", "Ctrl+R", self.mode == Mode::Reflow);
                toggle_item(ui, &mut cmd, Cmd::ViewBible, "Bibles", "Ctrl+Alt+B", self.mode == Mode::Bible);
                ui.separator();
                toggle_item(ui, &mut cmd, Cmd::ToggleContinuous, "Continuous Playlist", "", self.lib.settings.continuous_playlist);
                ui.separator();
                let bin = |t: BinTab| self.bin_open && self.bin == t;
                toggle_item(ui, &mut cmd, Cmd::ViewTimers, "Timers", "Ctrl+Shift+C", bin(BinTab::Timers));
                toggle_item(ui, &mut cmd, Cmd::ViewMessages, "Messages", "Ctrl+M", bin(BinTab::Messages));
                toggle_item(ui, &mut cmd, Cmd::ViewProps, "Props", "Ctrl+Shift+P", bin(BinTab::Props));
                toggle_item(ui, &mut cmd, Cmd::ViewStage, "Stage", "Alt+S", bin(BinTab::Stage));
                toggle_item(ui, &mut cmd, Cmd::ViewMediaBin, "Media Bin", "Ctrl+Shift+V", bin(BinTab::Media));
                toggle_item(ui, &mut cmd, Cmd::ToggleTestPattern, "Test Patterns", "", self.live.test_pattern);
                ui.separator();
                ui.menu_button("Appearance", |ui| {
                    toggle_item(ui, &mut cmd, Cmd::ThemeDark, "Dark", "", !self.lib.settings.ui_light);
                    toggle_item(ui, &mut cmd, Cmd::ThemeLight, "Light", "", self.lib.settings.ui_light);
                });
                ui.separator();
                ui.menu_button("Preview", |ui| {
                    for s in self.lib.settings.screens.clone() {
                        if ui.selectable_label(self.lib.settings.preview_screen == s.id, &s.name).clicked() {
                            self.lib.settings.preview_screen = s.id;
                            self.mark_dirty();
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button("Window", |ui| {
                for (t, label) in [
                    (BinTab::Media, "Media"),
                    (BinTab::Timers, "Timers"),
                    (BinTab::Messages, "Messages"),
                    (BinTab::Props, "Props"),
                    (BinTab::Stage, "Stage"),
                ] {
                    if ui.button(label).clicked() {
                        self.open_bin(t);
                    }
                }
            });
            ui.menu_button("Help", |ui| {
                item(ui, &mut cmd, Cmd::About, "About Lumen Presenter", "", true);
                ui.label(RichText::new(format!("Library: {}", self.store.path.display())).small().color(theme().text_muted));
            });
        });
        if let Some(c) = cmd {
            let ctx = ui.ctx().clone();
            self.run(c, &ctx);
        }
    }

    // -----------------------------------------------------------------
    // Command helpers
    // -----------------------------------------------------------------

    /// Delete in the Show view acts on the last-clicked pane.
    pub(super) fn delete_focused(&mut self) {
        match self.show_focus {
            ShowFocus::Slides => self.delete_slide(),
            ShowFocus::Items => {
                // A header: just take it out of the playlist.
                if let Some((pl, i)) = self.selected_header() {
                    self.apply_lib_action(LibAction::RemoveItem(pl, i));
                    self.sel_item = None;
                    self.notify("Header removed — Ctrl+Z to undo");
                    return;
                }
                let Some(pid) = self.sel_pres else { return };
                match (self.left_sel, self.sel_item) {
                    // In a playlist: remove it from the playlist (the song stays in the library).
                    (LeftSel::Playlist(pl), Some(i)) => {
                        self.apply_lib_action(LibAction::RemoveItem(pl, i));
                        self.sel_item = None;
                        self.notify("Removed from the playlist — Ctrl+Z to undo");
                    }
                    // In a library folder: delete it from the library (asks first).
                    _ => {
                        let name = self.lib.presentation(pid).map(|p| p.name.clone()).unwrap_or_default();
                        self.confirm_delete = Some(PendingDelete::Presentation(pid, name));
                    }
                }
            }
            ShowFocus::Playlists => {
                if let LeftSel::Playlist(id) = self.left_sel {
                    let name = self.lib.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                    self.confirm_delete = Some(PendingDelete::Playlist(id, name));
                }
            }
            ShowFocus::Media => {
                if let Some(id) = self.sel_media {
                    self.mutate("", |l| l.media.retain(|m| m.id != id));
                    self.sel_media = None;
                    self.notify("Deleted from the media bin — Ctrl+Z to undo");
                }
            }
            ShowFocus::None => {}
        }
    }

    /// "Delete …?" confirmation for library-level deletions.
    pub(super) fn confirm_delete_window(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.confirm_delete.clone() else { return };
        let (title, detail) = match &pending {
            PendingDelete::Presentation(_, n) => (format!("Delete \"{n}\" from the library?"), "It will also be removed from every playlist."),
            PendingDelete::Playlist(_, n) => (format!("Delete the playlist \"{n}\"?"), "The songs and presentations stay in the library."),
            PendingDelete::Translation(_, n) => (format!("Delete the translation \"{n}\"?"), "Its text is removed from this computer."),
        };
        let undoable = !matches!(pending, PendingDelete::Translation(..));
        let mut decision: Option<bool> = None;
        egui::Window::new("Delete").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(detail).small().color(theme().text_muted));
            if undoable {
                ui.label(RichText::new("You can undo this with Ctrl+Z.").small().color(theme().text_muted));
            } else {
                ui.label(RichText::new("This cannot be undone.").small().color(theme().text_muted));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(widgets::danger_button("Delete").min_size(vec2(80.0, 26.0))).clicked() {
                        decision = Some(true);
                    }
                    if ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 24.0))).clicked() {
                        decision = Some(false);
                    }
                });
            });
        });
        ctx.input(|i| {
            if i.key_pressed(Key::Enter) {
                decision = Some(true);
            }
            if i.key_pressed(Key::Escape) {
                decision = Some(false);
            }
        });
        match decision {
            Some(true) => {
                self.confirm_delete = None;
                match pending {
                    PendingDelete::Presentation(id, _) => {
                        self.apply_lib_action(LibAction::Delete(id));
                        self.show_focus = ShowFocus::None;
                    }
                    PendingDelete::Playlist(id, _) => {
                        self.apply_lib_action(LibAction::DeletePlaylist(id));
                        self.show_focus = ShowFocus::None;
                    }
                    PendingDelete::Translation(id, _) => {
                        self.store.send(StoreCmd::DeleteTranslation(id));
                        self.bible.tr_sel = None;
                    }
                }
            }
            Some(false) => self.confirm_delete = None,
            None => {}
        }
    }

    fn copy_slide(&mut self) {
        self.clipboard = self
            .sel_pres
            .and_then(|id| self.lib.presentation(id))
            .and_then(|p| p.slides.get(self.sel_slide))
            .cloned();
    }

    pub(super) fn delete_slide(&mut self) {
        if let Some(pid) = self.sel_pres {
            self.apply_slide_action(pid, SlideAction::Delete(self.sel_slide));
        }
    }

    fn paste_slide(&mut self) {
        let (Some(pid), Some(slide)) = (self.sel_pres, self.clipboard.clone()) else { return };
        let at = self.sel_slide + 1;
        let mut inserted = None;
        self.mutate("", |l| {
            let id = l.new_id();
            if let Some(p) = l.presentation_mut(pid) {
                let mut s = slide;
                s.id = id;
                let at = at.min(p.slides.len());
                p.slides.insert(at, s);
                inserted = Some(at);
            }
        });
        if let Some(i) = inserted {
            self.sel_slide = i;
        }
    }

    fn cycle_background(&mut self, forward: bool) {
        let list: Vec<Background> = self
            .lib
            .media
            .iter()
            .filter(|m| !matches!(m.background, Background::Capture { .. }))
            .map(|m| m.background.clone())
            .collect();
        if list.is_empty() {
            return;
        }
        let cur = self.live.background.current.as_ref().and_then(|b| list.iter().position(|x| x == b));
        let n = list.len();
        let next = match (cur, forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        let (k, s) = self.media_transition();
        self.live.background.set(Some(list[next].clone()), k, s);
    }

    fn import_song(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Text", &["txt"]).pick_file() else { return };
        let text = match std::fs::read(&path) {
            Ok(b) => crate::bible::decode_text(&b),
            Err(e) => {
                self.notify(format!("{e}"));
                return;
            }
        };
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Song").to_owned();
        self.open_song_import(text, &name);
    }

    /// File → Import → Song from Clipboard: lyrics with group headers.
    pub(super) fn import_clipboard(&mut self) {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text());
        match text {
            Ok(t) if !t.trim().is_empty() => self.open_song_import(t, "Song from Clipboard"),
            Ok(_) => self.notify("The clipboard has no text — copy the song lyrics first"),
            Err(e) => self.notify(format!("Could not read the clipboard: {e}")),
        }
    }

    /// Create a song from lyrics text (groups detected, title from the first line when present).
    pub(super) fn add_song_from_text(&mut self, text: &str, fallback_name: &str) {
        let parsed = crate::song_import::parse_song(text);
        if parsed.slides.is_empty() {
            self.notify("No lyrics found in the text");
            return;
        }
        let name = parsed.title.clone().unwrap_or_else(|| fallback_name.to_owned());
        let groups: std::collections::BTreeSet<String> = parsed.slides.iter().map(|(_, g)| g.clone()).collect();
        let mut nid = 0;
        let pl = self.sel_playlist;
        self.mutate("", |l| {
            nid = l.new_id();
            let slides = parsed.slides.iter().map(|(t, g)| l.new_slide(t, g)).collect();
            l.presentations.push(Presentation { id: nid, name: name.clone(), kind: PresentationKind::Song, slides, ..Default::default() });
            let _ = pl;
        });
        self.sel_pres = Some(nid);
        self.sel_slide = 0;
        if self.mode == Mode::Bible || self.mode == Mode::Edit {
            self.mode = Mode::Show;
        }
        self.notify(format!("Imported \"{name}\" — {} slides in {} groups", parsed.slides.len(), groups.len()));
    }

    /// File → Import → PowerPoint (full or text only). Reads the file on a worker thread.
    pub(super) fn import_pptx(&mut self, text_only: bool) {
        let Some(path) = rfd::FileDialog::new().add_filter("PowerPoint", &["pptx", "ppsx", "potx", "ppt", "pps", "pot"]).pick_file() else { return };
        self.start_pptx_import(path, text_only);
    }

    pub(super) fn start_pptx_import(&mut self, path: PathBuf, text_only: bool) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("PowerPoint").to_owned();
            let result = crate::pptx::read_deck(&path, text_only).map_err(|e| e.to_string()).and_then(|deck| {
                if text_only {
                    Ok((crate::pptx::to_text_presentation(&name, &deck), deck.slides.len()))
                } else {
                    let files = crate::pptx::save_media(&deck, &crate::pptx::media_dir(&name)).map_err(|e| e.to_string())?;
                    Ok((crate::pptx::to_presentation(&name, &deck, &files), deck.slides.len()))
                }
            });
            let _ = tx.send(result);
        });
        self.pptx_rx = Some(rx);
        self.notify(if text_only { "Extracting text from PowerPoint…" } else { "Importing PowerPoint…" });
    }

    /// Called every frame: add a finished PowerPoint import to the library.
    pub(super) fn poll_pptx(&mut self) {
        let Some(rx) = &self.pptx_rx else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.pptx_rx = None;
        match result {
            Ok((mut pres, total)) => {
                if pres.slides.is_empty() {
                    self.notify("That PowerPoint has no text to extract");
                    return;
                }
                let name = pres.name.clone();
                let count = pres.slides.len();
                let mut nid = 0;
                self.mutate("", |l| {
                    nid = l.new_id();
                    pres.id = nid;
                    for s in &mut pres.slides {
                        s.id = l.new_id();
                        for e in &mut s.elements {
                            e.id = l.new_id();
                        }
                    }
                    l.presentations.push(pres);
                });
                self.sel_pres = Some(nid);
                self.sel_slide = 0;
                self.edit_obj = super::editor::OBJ_NONE;
                if self.mode == Mode::Bible {
                    self.mode = Mode::Show;
                }
                let skipped = total.saturating_sub(count);
                let extra = if skipped > 0 { format!(" ({skipped} without text skipped)") } else { String::new() };
                self.notify(format!("Imported \"{name}\" — {count} slides{extra}"));
            }
            Err(e) => self.notify(format!("PowerPoint import failed: {e}")),
        }
    }

    fn export_presentation(&mut self) {
        let Some(p) = self.sel_pres.and_then(|id| self.lib.presentation(id)).cloned() else { return };
        let Some(path) = rfd::FileDialog::new().set_file_name(format!("{}.txt", p.name)).add_filter("Text", &["txt"]).save_file() else {
            return;
        };
        match std::fs::write(&path, to_reflow(&p)) {
            Ok(()) => self.notify(format!("Exported \"{}\"", p.name)),
            Err(e) => self.notify(format!("{e}")),
        }
    }

    /// File → Import → Library backup: bring in a library saved with Export → Library
    /// backup (e.g. on another computer). This computer's screen setup is kept.
    fn import_backup(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Library backup", &["json"]).pick_file() else { return };
        let backup = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Library>(&b).map_err(|e| format!("this is not a library backup ({e})")));
        let mut backup = match backup {
            Ok(b) => b,
            Err(e) => {
                self.notify(format!("Could not read the backup: {e}"));
                return;
            }
        };
        // A backup can come from anyone: media that points at a network share or
        // a web address would make this computer connect there (and send the
        // Windows sign-in hash) as soon as it is shown, so it is left out.
        let dropped = backup.drop_non_local_media();
        let summary = format!(
            "{} presentations, {} playlists, {} themes",
            backup.presentations.len(),
            backup.playlists.len(),
            backup.themes.len()
        );
        let dropped_note = if dropped > 0 {
            format!("\n\n{dropped} media link(s) to network shares or web addresses will be left out.")
        } else {
            String::new()
        };
        let answer = rfd::MessageDialog::new()
            .set_title("Import library backup")
            .set_description(format!(
                "The backup holds {summary}.{dropped_note}\n\nReplace the library on this computer with it?\n(Screens and looks of this computer are kept. Ctrl+Z undoes the import.)"
            ))
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer != rfd::MessageDialogResult::Yes {
            return;
        }
        // Screens, looks and outputs belong to this computer's hardware.
        let here = self.lib.settings.clone();
        backup.settings.screens = here.screens;
        backup.settings.looks = here.looks;
        backup.settings.live_look = here.live_look;
        backup.settings.preview_screen = here.preview_screen;
        backup.next_id = backup.next_id.max(self.lib.next_id);
        self.mutate("", |l| *l = backup);
        self.left_sel = LeftSel::Folder(None);
        self.sel_item = None;
        self.sel_pres = self.lib.presentations.first().map(|p| p.id);
        self.sel_slide = 0;
        self.notify(format!("Library backup imported: {summary}"));
    }

    fn export_library(&mut self) {
        let Some(path) = rfd::FileDialog::new().set_file_name("lumen-library.json").add_filter("JSON", &["json"]).save_file() else {
            return;
        };
        let result = serde_json::to_string_pretty(&self.lib).map_err(|e| e.to_string()).and_then(|j| std::fs::write(&path, j).map_err(|e| e.to_string()));
        match result {
            Ok(()) => self.notify("Library backup saved"),
            Err(e) => self.notify(format!("{e}")),
        }
    }

    pub(super) fn live_look(&self) -> Look {
        let s = &self.lib.settings;
        s.looks.iter().find(|l| l.id == s.live_look).or(s.looks.first()).cloned().unwrap_or_default()
    }

    pub(super) fn set_live_look(&mut self, id: u64) {
        if self.lib.settings.live_look != id {
            self.mutate("", |l| l.settings.live_look = id);
        }
    }

    /// About and Preferences windows.
    pub(super) fn app_windows(&mut self, ctx: &egui::Context) {
        if self.about_open {
            let mut open = true;
            egui::Window::new("About Lumen Presenter").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(RichText::new("Lumen Presenter").font(ui::font(20.0, Weight::Bold)).color(theme().text_primary));
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label("Live presentation software for events and worship.");
                ui.label(RichText::new(format!("Graphics: {}", self.gpu_info)).small().color(theme().text_muted));
            });
            self.about_open = open;
        }
        if self.prefs_open {
            let mut open = true;
            let mut s = self.lib.settings.clone();
            egui::Window::new("Preferences").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                egui::Grid::new("prefs").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Slide transition time");
                    ui.add(egui::DragValue::new(&mut s.slide_trans.secs).range(0.0..=5.0).speed(0.05).suffix(" s"));
                    ui.end_row();
                    ui.label("Media transition time");
                    ui.add(egui::DragValue::new(&mut s.media_trans.secs).range(0.0..=5.0).speed(0.05).suffix(" s"));
                    ui.end_row();
                    ui.label("Continuous playlist");
                    ui.checkbox(&mut s.continuous_playlist, "Step into the next playlist item");
                    ui.end_row();
                    ui.label("Bible verses per slide");
                    ui.add(egui::DragValue::new(&mut s.verses_per_slide).range(1..=6));
                    ui.end_row();
                    ui.label("Slide thumbnail size");
                    ui.add(egui::Slider::new(&mut s.slide_thumb, 120.0..=420.0));
                    ui.end_row();
                    ui.label("Library file");
                    ui.label(RichText::new(self.store.path.display().to_string()).small());
                    ui.end_row();
                });
            });
            if s != self.lib.settings {
                self.mutate("prefs", |l| l.settings = s);
            }
            self.prefs_open = open;
        }
    }
}

fn item(ui: &mut egui::Ui, cmd: &mut Option<Cmd>, c: Cmd, label: &str, shortcut: &str, enabled: bool) {
    let mut b = egui::Button::new(label);
    if !shortcut.is_empty() {
        b = b.shortcut_text(shortcut);
    }
    if ui.add_enabled(enabled, b).clicked() {
        *cmd = Some(c);
    }
}

fn toggle_item(ui: &mut egui::Ui, cmd: &mut Option<Cmd>, c: Cmd, label: &str, shortcut: &str, on: bool) {
    let text = if on { format!("✔  {label}") } else { format!("     {label}") };
    item(ui, cmd, c, &text, shortcut, true);
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(ui::fonts::caption()).color(theme().text_muted));
}
