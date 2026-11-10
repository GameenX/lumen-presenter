//! Module E — operator UI (egui), plus Module C output windows.
//!
//! The UI thread only edits plain data and the [`Live`] state. Disk I/O,
//! Bible import/search and audio decoding all happen on other threads and
//! report back through channels that are polled once per frame.
//!
//! Sub-modules split the screen into areas:
//! * `panels` — top bar, status bar, library/playlists, live column, output windows
//! * `slides` — slide grid, slide editor, reflow editor
//! * `bible_ui` — Bible browser, multi-translation slides, import dialogs
//! * `bin` — media, audio, props, messages, timers, screens tabs

mod bible_ui;
mod bible_layout;
mod bin;
mod editor;
mod editor_inspector;
mod editor_fonts;
mod focus;
mod menus;
mod ndi_out;
mod panels;
mod rename;
mod screens;
mod search;
mod slides;
mod song_dialog;
mod pp_import;
mod arrangements;
mod themes_ui;
mod transitions;

use transitions::TransTarget;
use focus::Pane;
use panels::DragPres;

use crate::audio::{AudioCmd, AudioEngine};
use crate::bible::{self, BibleTranslation, VerseRef};
use crate::compositor::{self, Live, LiveSlide, PaintCtx};
use crate::media::Integration;
use crate::model::*;
use crate::samples;
use crate::store::{self, Store, StoreCmd, StoreEvent};
use crate::ui::{self, Icon, Weight, theme, widgets};
use crate::ui::theme::*;
use chrono::Timelike;
use crossbeam_channel::Receiver;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2, ViewportBuilder, ViewportId, pos2, vec2,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::io::Write as _;
use std::time::Instant;

/// Presentation id used for slides generated from the Bible panel.
const SCRIPTURE_SOURCE: u64 = 0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Show,
    Edit,
    Reflow,
    Bible,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BinTab {
    Media,
    Props,
    Messages,
    Timers,
    Stage,
    Screens,
}

/// What the left column's item list shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftSel {
    /// A library folder; `None` = everything.
    Folder(Option<PresentationKind>),
    Playlist(u64),
    /// A library imported from elsewhere (key of its folder name).
    Lib(u64),
}

/// Media bin categories.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MediaCat {
    Backgrounds,
    Videos,
    Inputs,
    /// A user-made media playlist (by id).
    Playlist(u64),
}

/// One translation to import: a single file, or all selected USFM files together.
struct ImportEntry {
    /// File name(s) shown as the entry's heading.
    label: String,
    /// Parsed translation and detected format, or why the file could not be read.
    parsed: Result<(BibleTranslation, &'static str), String>,
    name: String,
    abbrev: String,
    /// Chosen book-name language; only asked when the file had no real book names.
    lang: Option<bible::BookLanguage>,
}

struct ImportDialog {
    entries: Vec<ImportEntry>,
}

struct BibleUi {
    reference: String,
    book: u16,
    chapter: u16,
    sel: Option<(u16, u16)>,
    search: String,
    results: Vec<(VerseRef, String)>,
    search_rx: Option<Receiver<Vec<(VerseRef, String)>>>,
    import: Option<ImportDialog>,
    rename: Option<(i64, String, String)>,
    slides: Vec<LiveSlide>,
    /// The reference of each slide ("John 3:16"), used to name saved presentations.
    cites: Vec<String>,
    /// Background of the scripture theme (None = keep the current one).
    background: Option<Background>,
    /// Translation clicked last (Delete in the Translations pane removes it).
    tr_sel: Option<i64>,
}

struct Shot {
    path: PathBuf,
    frame: u32,
    requested: bool,
    result: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

enum LibAction {
    Select(u64),
    SelectPlaylist(u64),
    AddToPlaylist(u64, u64),
    Duplicate(u64),
    /// Jump from a playlist item to its presentation in the library.
    Locate(u64),
    Delete(u64),
    DeletePlaylist(u64),
    MoveItem(u64, usize, isize),
    /// Playlist, from, index to land in front of (`usize::MAX`: the end).
    MoveItemTo(u64, usize, usize),
    RemoveItem(u64, usize),
    AddHeader(u64),
    NewPlaylist,
    NewPresentation,
}

/// Grid / Easy / Table view of the selected presentation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PresView {
    Grid,
    Easy,
    Table,
}

/// A group chip being dragged in the arrangement bar.
#[derive(Clone, PartialEq)]
enum ArrDrag {
    /// From the master "Groups" row.
    Master(String),
    /// Re-ordering an arrangement chip (its index).
    Chip(usize),
}

/// Which pane of the Show view was clicked last (Delete acts on it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ShowFocus {
    None,
    /// The library / playlist item list (songs, presentations).
    Items,
    /// The playlist names.
    Playlists,
    /// The slides of the selected presentation.
    Slides,
    /// The media bin.
    Media,
}

/// A deletion waiting for the operator to confirm.
#[derive(Clone, Debug)]
pub(super) enum PendingDelete {
    Presentation(u64, String),
    Playlist(u64, String),
    Translation(i64, String),
}

enum SlideAction {
    Add,
    Duplicate(usize),
    Delete(usize),
    Toggle(usize),
    Move(usize, isize),
    /// Drag-and-drop: move slide `from` so it ends at index `to`.
    Reorder(usize, usize),
    Group(usize, String),
}

pub struct PresenterApp {
    lib: Library,
    history: History,
    dirty: bool,
    last_change: Instant,
    last_key: String,
    store: Store,
    translations: Vec<Arc<BibleTranslation>>,
    imports_pending: usize,
    audio: AudioEngine,
    live: Live,
    gpu: bool,
    gpu_info: String,
    start: Instant,
    mode: Mode,
    bin: BinTab,
    bin_open: bool,
    left_sel: LeftSel,
    /// Presentation to scroll into view in the item list (set by "Locate in Library").
    scroll_to_pres: Option<u64>,
    media_cat: MediaCat,
    /// Folder a pending "New Playlist" should be created in.
    media_new_parent: Option<u64>,
    /// Selected media playlist folder (folders aren't a category, but can be selected to rename).
    media_folder_sel: Option<u64>,
    /// Windows-style in-place rename (click on the selected row, or F2), shared by all lists.
    rename: rename::Rename,
    /// The LUMEN_MEDIA_DROP check switch has been applied.
    media_drop_test_done: bool,
    meter: [f32; 2],
    focus_filter: bool,
    theme_open: bool,
    theme_hover: Option<u64>,
    theme_anchor: egui::Pos2,
    /// Colour palette open for a playlist header: (playlist, item index, anchor).
    header_color_pick: Option<(u64, usize, egui::Pos2)>,
    theme_button: Rect,
    pres_view: PresView,
    edit_drag: bool,
    sel_playlist: Option<u64>,
    sel_pres: Option<u64>,
    sel_slide: usize,
    sel_media: Option<u64>,
    sel_prop: Option<u64>,
    filter: String,
    audience_open: bool,
    stage_open: bool,
    search_open: bool,
    search_focus: bool,
    search_query: String,
    search_bible: bool,
    search_bible_rx: Option<Receiver<Vec<(VerseRef, String)>>>,
    search_bible_results: Vec<(VerseRef, String)>,
    screen_cfg_open: bool,
    screen_cfg_sel: u64,
    screen_cfg_tab: u8,
    looks_open: bool,
    looks_sel: u64,
    about_open: bool,
    prefs_open: bool,
    identify_until: Option<Instant>,
    clipboard: Option<Slide>,
    edit_tab: u8,
    edit_zoom: f32,
    edit_grid: bool,
    edit_obj: u8,
    /// The editor's slide list has focus (Delete removes the slide).
    edit_focus_slides: bool,
    add_menu_open: bool,
    /// Text tab: installed-font list and the gear popup.
    font_list_open: bool,
    font_list_scroll: bool,
    font_filter: String,
    text_gear_open: bool,
    add_menu_shapes: bool,
    edit_dragop: Option<editor::DragOp>,
    /// Replay Build In on the editor canvas from this moment.
    build_preview: Option<Instant>,
    notes_open: bool,
    edit_focus_text: bool,
    trans_picker: Option<TransTarget>,
    show_focus: ShowFocus,
    /// The pane clicked last (highlighted; Delete acts on it).
    pane: Pane,
    /// When/where the last secondary mouse release happened (see `raw_input_hook`).
    last_secondary_release: Option<(Instant, egui::Pos2)>,
    /// Reflow preview: thumbnail width and the selected slide.
    reflow_zoom: f32,
    reflow_sel: Option<usize>,
    /// Selected row of the open playlist (a song may appear twice).
    sel_item: Option<usize>,
    confirm_delete: Option<PendingDelete>,
    song_import: Option<song_dialog::SongImport>,
    pp_import: Option<pp_import::PpImport>,
    /// PowerPoint import running on a worker thread: (presentation, slides in file).
    pptx_rx: Option<Receiver<Result<(Presentation, usize), String>>>,
    /// Position of the live slide in its presentation's playing order.
    live_pos: Option<usize>,
    arr_open: bool,
    arr_drag: Option<ArrDrag>,
    /// Slide (index) being dragged in the Show grid to re-order it.
    slide_drag: Option<usize>,
    arr_rename: Option<(u64, u64, String)>,
    arr_manage: bool,
    ndi_selftest: Option<Instant>,
    render_state: Option<eframe::egui_wgpu::RenderState>,
    ndi_outputs: Vec<ndi_out::NdiOutput>,
    ndi_errors: std::collections::HashMap<u64, String>,
    trans_anchor: egui::Pos2,
    trans_filter: String,
    trans_cat: &'static str,
    reflow: String,
    reflow_for: Option<u64>,
    bible: BibleUi,
    message_input: String,
    stage_msg_input: String,
    stage_timer: Option<u64>,
    audio_playing_id: Option<u64>,
    toast: Option<(String, Instant)>,
    shot: Option<Shot>,
    frame_ms: VecDeque<f32>,
    last_frame: Instant,
    new_header: String,
}

impl PresenterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        let gpu = crate::gpu::init(cc.wgpu_render_state.as_ref());
        let gpu_info = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| {
                let i = rs.adapter.get_info();
                format!("{} · {:?}", i.name, i.backend)
            })
            .unwrap_or_else(|| "software painter".into());
        setup_style(&cc.egui_ctx);

        let (store, loaded) = match Store::open(&store::default_db_path()) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("library unavailable ({e}); using a temporary one");
                let fallback = std::env::temp_dir().join("LumenPresenter-fallback.db");
                Store::open(&fallback).expect("cannot open any library database")
            }
        };
        let fresh = loaded.is_none();
        let mut lib = loaded.unwrap_or_else(samples::library);
        // LUMEN_THEME=light|dark shows that theme for this run only (for checks).
        let light = match std::env::var("LUMEN_THEME").as_deref() {
            Ok("light") => true,
            Ok("dark") => false,
            _ => lib.settings.ui_light,
        };
        ui::theme::set_light(&cc.egui_ctx, light);
        let fresh = if lib.themes.is_empty() {
            samples::add_default_themes(&mut lib);
            true
        } else {
            fresh
        };
        if store.initial_translations == 0 {
            store.send(StoreCmd::ImportBibleText {
                text: samples::KJV_SAMPLE.into(),
                name: "King James Version (sample)".into(),
                abbrev: "KJV".into(),
            });
            store.send(StoreCmd::ImportBibleText {
                text: samples::WEB_SAMPLE.into(),
                name: "World English Bible (sample)".into(),
                abbrev: "WEB".into(),
            });
        }
        let sel_playlist = lib.playlists.first().map(|p| p.id);
        let sel_pres = lib
            .playlists
            .first()
            .and_then(|p| {
                p.items.iter().find_map(|i| match i {
                    PlaylistItem::Presentation(id) => Some(*id),
                    _ => None,
                })
            })
            .or_else(|| lib.presentations.first().map(|p| p.id));

        let mut app = Self {
            lib,
            history: History::new(200),
            dirty: fresh,
            last_change: Instant::now(),
            last_key: String::new(),
            store,
            translations: Vec::new(),
            imports_pending: 0,
            audio: AudioEngine::start(),
            live: Live::default(),
            gpu,
            gpu_info,
            start: Instant::now(),
            mode: Mode::Show,
            bin: BinTab::Media,
            bin_open: true,
            left_sel: sel_playlist
                .map(LeftSel::Playlist)
                .unwrap_or(LeftSel::Folder(None)),
            scroll_to_pres: None,
            media_cat: MediaCat::Backgrounds,
            media_new_parent: None,
            media_folder_sel: None,
            rename: Default::default(),
            media_drop_test_done: false,
            meter: [0.0; 2],
            focus_filter: false,
            theme_open: false,
            theme_hover: None,
            theme_anchor: egui::pos2(60.0, 80.0),
            header_color_pick: None,
            theme_button: Rect::NOTHING,
            pres_view: PresView::Grid,
            edit_drag: false,
            sel_playlist,
            sel_pres,
            sel_slide: 0,
            sel_media: None,
            sel_prop: None,
            filter: String::new(),
            audience_open: false,
            stage_open: false,
            search_open: false,
            search_focus: false,
            search_query: String::new(),
            search_bible: false,
            search_bible_rx: None,
            search_bible_results: Vec::new(),
            screen_cfg_open: false,
            screen_cfg_sel: 0,
            screen_cfg_tab: 0,
            looks_open: false,
            looks_sel: 0,
            about_open: false,
            prefs_open: false,
            identify_until: None,
            clipboard: None,
            edit_tab: 1,
            edit_zoom: 0.0,
            edit_grid: false,
            edit_obj: editor::OBJ_NONE,
            edit_focus_slides: false,
            add_menu_open: false,
            font_list_open: false,
            font_list_scroll: false,
            font_filter: String::new(),
            text_gear_open: false,
            add_menu_shapes: false,
            edit_dragop: None,
            build_preview: None,
            notes_open: false,
            edit_focus_text: false,
            trans_picker: None,
            show_focus: ShowFocus::None,
            pane: Pane::None,
            last_secondary_release: None,
            reflow_zoom: 180.0,
            reflow_sel: None,
            sel_item: None,
            confirm_delete: None,
            song_import: None,
            pp_import: None,
            pptx_rx: None,
            live_pos: None,
            arr_open: false,
            arr_drag: None,
            slide_drag: None,
            arr_rename: None,
            arr_manage: false,
            ndi_selftest: None,
            render_state: cc.wgpu_render_state.clone(),
            ndi_outputs: Vec::new(),
            ndi_errors: Default::default(),
            trans_anchor: egui::Pos2::ZERO,
            trans_filter: String::new(),
            trans_cat: "All",
            reflow: String::new(),
            reflow_for: None,
            bible: BibleUi {
                reference: String::new(),
                book: 43,
                chapter: 3,
                sel: Some((16, 16)),
                search: String::new(),
                results: Vec::new(),
                search_rx: None,
                import: None,
                rename: None,
                slides: Vec::new(),
                cites: Vec::new(),
                background: None,
                tr_sel: None,
            },
            message_input: String::new(),
            stage_msg_input: String::new(),
            stage_timer: None,
            audio_playing_id: None,
            toast: None,
            shot: None,
            frame_ms: VecDeque::with_capacity(120),
            last_frame: Instant::now(),
            new_header: String::new(),
        };
        app.stage_timer = app.lib.timers.first().map(|t| t.id);

        if let Some(path) = screenshot {
            // Screenshot run: show a representative live state.
            let song = app
                .lib
                .presentations
                .iter()
                .find(|p| p.kind == PresentationKind::Song)
                .map(|p| p.id);
            if let Some(id) = song {
                app.sel_pres = Some(id);
                app.go_live(id, 0);
                app.live.slide.secs = 0.0;
                app.live.background.secs = 0.0;
            }
            app.shot = Some(Shot {
                path,
                frame: 0,
                requested: false,
                result: Arc::new(Mutex::new(None)),
            });
        }
        // Optional start view (handy for checking screens): LUMEN_VIEW=edit|reflow|bible, LUMEN_TAB=audio|props|…
        match std::env::var("LUMEN_VIEW").unwrap_or_default().as_str() {
            "edit" => app.mode = Mode::Edit,
            "reflow" => app.mode = Mode::Reflow,
            "bible" => app.mode = Mode::Bible,
            _ => {}
        }
        // LUMEN_PANE=<pane>: start with that pane active (for checks).
        app.pane = match std::env::var("LUMEN_PANE").unwrap_or_default().as_str() {
            "library" => Pane::Library,
            "media" => Pane::Media,
            "medialist" => Pane::MediaList,
            "slides" => Pane::ShowSlides,
            "editslides" => Pane::EditSlides,
            "objects" => Pane::EditObjects,
            "canvas" => Pane::EditCanvas,
            "inspector" => Pane::EditInspector,
            "translations" => Pane::BibleTranslations,
            "books" => Pane::BibleBooks,
            "chapters" => Pane::BibleChapters,
            "verses" => Pane::BibleVerses,
            "output" => Pane::BibleOutput,
            "reflowtext" => Pane::ReflowText,
            "reflowpreview" => Pane::ReflowPreview,
            _ => Pane::None,
        };
        // LUMEN_BIBLE_THEME=<theme slide name> (e.g. "Verse bar"): scripture look for checks (not saved).
        if let Ok(name) = std::env::var("LUMEN_BIBLE_THEME") {
            app.lib.settings.bible_theme = app
                .lib
                .themes
                .iter()
                .find_map(|t| t.slides.iter().find(|s| s.group == name).map(|s| ThemeRef { theme: t.id, slide: s.id }));
        }
        if std::env::var("LUMEN_OPEN").as_deref() == Ok("biblelayout") {
            app.edit_bible_layout();
            app.edit_obj = editor::OBJ_EXTRA;
            app.edit_tab = 1;
        }
        if std::env::var_os("LUMEN_NDI_SELFTEST").is_some() {
            // Stream only to NDI screens (no windows) for a few seconds, then report.
            app.audience_open = true;
            app.ndi_selftest = Some(Instant::now());
            // Test-only (not saved): key the NDI screens.
            if let Ok(m) = std::env::var("LUMEN_NDI_ALPHA") {
                for s in &mut app.lib.settings.screens {
                    if s.output == OutputKind::Ndi {
                        s.alpha_key = true;
                        s.alpha_mode = if m == "premultiplied" { AlphaMode::Premultiplied } else { AlphaMode::Straight };
                    }
                }
            }
            if let Some(id) = app.lib.presentations.iter().find(|p| p.kind == PresentationKind::Song).map(|p| p.id) {
                app.go_live(id, 0);
            }
            if std::env::var_os("LUMEN_NDI_ALPHA").is_some() {
                // Lower-third style test: only the slide text, no background.
                app.live.background = Default::default();
                app.live.slide.secs = 0.0;
            }
        }
        if let Ok(p) = std::env::var("LUMEN_IMPORT_PPTX") {
            app.start_pptx_import(PathBuf::from(p), std::env::var_os("LUMEN_PPTX_TEXT").is_some());
        }
        if let Some(t) = std::env::var("LUMEN_IMPORT_SONG").ok().and_then(|p| std::fs::read_to_string(p).ok()) {
            app.open_song_import(t, "Song from Clipboard");
        }
        match std::env::var("LUMEN_OPEN").unwrap_or_default().as_str() {
            "search" => app.search_open = true,
            "ppimport" => app.open_pp_import_at(&std::env::var("LUMEN_PP_DIR").unwrap_or_default()),
            "screens" => app.screen_cfg_open = true,
            "alphatab" => {
                app.screen_cfg_open = true;
                app.screen_cfg_tab = 3;
                if let Some(s) = app.lib.settings.screens.iter().find(|s| s.output == OutputKind::Ndi) {
                    app.screen_cfg_sel = s.id;
                }
            }
            "looks" => app.looks_open = true,
            "themes" => app.theme_open = true,
            "focusdelete" => {
                // Test: click "Sermon" in Presentations, then press Delete.
                app.left_sel = LeftSel::Folder(Some(PresentationKind::Presentation));
                if let Some(id) = app.lib.presentations.iter().find(|p| p.name.starts_with("Sermon")).map(|p| p.id) {
                    app.apply_lib_action(LibAction::Select(id));
                    app.sel_item = None;
                    app.show_focus = ShowFocus::Items;
                    app.delete_focused();
                }
            }
            "fontlist" | "fontgear" => {
                app.mode = Mode::Edit;
                app.edit_tab = 1;
                app.edit_obj = editor::OBJ_TEXT;
                crate::fonts::wait_ready(std::time::Duration::from_secs(60));
                app.font_list_open = std::env::var("LUMEN_OPEN").as_deref() == Ok("fontlist");
                app.font_list_scroll = app.font_list_open;
                app.text_gear_open = !app.font_list_open;
                if let (Ok(fam), Some(pid)) = (std::env::var("LUMEN_FONT_FAMILY"), app.sel_pres) {
                    // Like an edit in the Text tab: only the selected (first) slide changes.
                    if let Some(p) = app.lib.presentation_mut(pid) {
                        let mut st = p.slides.first().and_then(|s| s.style.clone()).unwrap_or_else(|| p.style.clone());
                        st.font_family = fam;
                        st.font_style = std::env::var("LUMEN_FONT_STYLE").unwrap_or_default();
                        st.para_spacing = 60.0;
                        st.transform = TextTransform::SmallCaps;
                        if let Some(s) = p.slides.first_mut() {
                            s.style = Some(st);
                        }
                    }
                }
            }
            "addmenu" | "elements" => {
                app.mode = Mode::Edit;
                app.add_menu_open = std::env::var("LUMEN_OPEN").as_deref() == Ok("addmenu");
                app.add_menu_shapes = app.add_menu_open;
                if std::env::var("LUMEN_OPEN").as_deref() == Ok("elements") {
                    // Sample elements (in memory only; screenshot runs never save).
                    if let Some(pid) = app.sel_pres {
                        let star = Element {
                            name: "Star".into(),
                            kind: ElementKind::Shape { shape: ShapeKind::Star, sides: 5 },
                            style: TextStyle { box_rect: [0.06, 0.08, 0.2, 0.35], box_fill: Some(Rgba::rgb(250, 200, 40)), rotation: 12.0, box_stroke: Some((Rgba::rgb(255, 255, 255), 14.0)), box_shadow: Some((Rgba([0, 0, 0, 200]), [24.0, 24.0])), ..TextStyle::default() },
                            ..Default::default()
                        };
                        let bar = Element {
                            name: "Rounded Rect".into(),
                            kind: ElementKind::Shape { shape: ShapeKind::RoundedRect, sides: 5 },
                            text: "Welcome".into(),
                            style: TextStyle { box_rect: [0.62, 0.08, 0.32, 0.14], box_fill: Some(Rgba([200, 30, 80, 230])), box_corner: 30.0, size: 60.0, font: FontFace::Bold, shadow: false, box_shadow: Some((Rgba([0, 0, 0, 150]), [8.0, 8.0])), ..TextStyle::default() },
                            ..Default::default()
                        };
                        let note = Element {
                            name: "Text".into(),
                            text: "Italic underlined caption".into(),
                            style: TextStyle { box_rect: [0.25, 0.86, 0.5, 0.08], size: 40.0, italic: true, underline: true, outline: Some((Rgba::rgb(0, 0, 0), 2.0)), ..TextStyle::default() },
                            ..Default::default()
                        };
                        let idx = app.sel_slide;
                        if let Some(s) = app.lib.presentation_mut(pid).and_then(|p| p.slides.get_mut(idx)) {
                            s.elements = vec![bar, star, note];
                        }
                        app.edit_obj = editor::OBJ_EXTRA;
                    }
                }
            }
            "selectbg" | "deletebg" => {
                app.mode = Mode::Edit;
                app.edit_obj = editor::OBJ_BACKGROUND;
                if std::env::var("LUMEN_OPEN").as_deref() == Ok("deletebg") {
                    app.delete_selected_element();
                }
            }
            "arrangement" | "arrangement-master" => {
                app.arr_open = true;
                if std::env::var("LUMEN_OPEN").as_deref() == Ok("arrangement") {
                    if let Some(pid) = app.sel_pres {
                        let aid = app.lib.new_id();
                        if let Some(p) = app.lib.presentation_mut(pid) {
                            p.arrangements.push(Arrangement { id: aid, name: "Short version".into(), groups: vec!["Verse 1".into(), "Verse 4".into(), "Verse 1".into()] });
                            p.active_arrangement = Some(aid);
                        }
                        app.live_pos = None;
                        app.update_next();
                    }
                }
            }
            "edittheme" => {
                if let Some(id) = app.lib.themes.first().map(|t| t.id) {
                    app.apply_theme_action(themes_ui::ThemeAction::Edit(id));
                    app.sel_slide = 1;
                }
            }
            "transitions" => {
                app.trans_picker = Some(TransTarget::Slides);
                app.trans_anchor = egui::pos2(420.0, 660.0);
            }
            _ => {}
        }
        match std::env::var("LUMEN_PRESVIEW").unwrap_or_default().as_str() {
            "easy" => app.pres_view = PresView::Easy,
            "table" => app.pres_view = PresView::Table,
            _ => {}
        }
        if let Some(z) = std::env::var("LUMEN_EDITZOOM").ok().and_then(|v| v.parse().ok()) {
            app.edit_zoom = z;
        }
        if let Some(t) = std::env::var("LUMEN_EDITTAB").ok().and_then(|v| v.parse().ok()) {
            app.edit_tab = t;
        }
        // LUMEN_MEDIA_DEMO=1: sample media playlists + a folder, opened (in memory only, for checks).
        if std::env::var("LUMEN_MEDIA_DEMO").is_ok() {
            let mut ids: Vec<u64> = app.lib.media.iter().rev().take(3).map(|m| m.id).collect();
            // LUMEN_MEDIA_IMAGE=<file>: also a picture background in the playlist.
            if let Ok(path) = std::env::var("LUMEN_MEDIA_IMAGE") {
                let id = app.lib.new_id();
                app.lib.media.push(MediaItem { id, name: "Picture".into(), background: Background::Image { path } });
                ids.push(id);
            }
            let (f, a, b) = (app.lib.new_id(), app.lib.new_id(), app.lib.new_id());
            app.lib.media_playlists.extend([
                MediaPlaylist { id: a, name: "Worship loops".into(), items: ids, ..Default::default() },
                MediaPlaylist { id: f, name: "Events".into(), folder: true, ..Default::default() },
                MediaPlaylist { id: b, name: "Christmas".into(), parent: Some(f), ..Default::default() },
            ]);
            app.media_cat = MediaCat::Playlist(a);
            // LUMEN_MEDIA_DEMO=rename: also open the in-place rename box on it.
            if std::env::var("LUMEN_MEDIA_DEMO").as_deref() == Ok("rename") {
                app.rename.start(rename::MEDIA_PLAYLIST, a, "Worship loops");
            }
        }
        match std::env::var("LUMEN_TAB").unwrap_or_default().as_str() {
            "stage" => app.bin = BinTab::Stage,
            "props" => app.bin = BinTab::Props,
            "messages" => app.bin = BinTab::Messages,
            "timers" => app.bin = BinTab::Timers,
            "screens" => app.bin = BinTab::Screens,
            _ => {}
        }
        app
    }

    // -----------------------------------------------------------------
    // Data helpers
    // -----------------------------------------------------------------

    /// Apply a change to the library with undo support. Changes with the same
    /// `key` within 1.5 s (e.g. typing) share one undo step.
    fn mutate(&mut self, key: &str, f: impl FnOnce(&mut Library)) {
        let before = self.lib.clone();
        f(&mut self.lib);
        if self.lib == before {
            return;
        }
        let coalesce = !key.is_empty()
            && key == self.last_key
            && self.last_change.elapsed().as_secs_f32() < 1.5;
        if !coalesce {
            self.history.checkpoint(&before);
        }
        self.last_key = key.to_owned();
        self.dirty = true;
        self.last_change = Instant::now();
        self.refresh_live_text();
    }

    fn undo(&mut self) {
        if self.history.undo(&mut self.lib) {
            self.after_history("Undone");
        }
    }
    fn redo(&mut self) {
        if self.history.redo(&mut self.lib) {
            self.after_history("Redone");
        }
    }
    fn after_history(&mut self, msg: &str) {
        self.dirty = true;
        self.last_change = Instant::now();
        self.last_key.clear();
        self.reflow_for = None;
        self.refresh_live_text();
        self.notify(msg);
    }

    fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.last_change = Instant::now();
    }

    fn live_slide_of(&self, pres: &Presentation, idx: usize) -> Option<LiveSlide> {
        let s = pres.slides.get(idx)?;
        let footer = if !s.footer.is_empty() {
            s.footer.clone()
        } else if idx == 0 && pres.meta.display_copyright && !pres.meta.credit_line().is_empty() {
            pres.meta.credit_line()
        } else if pres.kind == PresentationKind::Song && idx == 0 && !pres.copyright.is_empty() {
            pres.copyright.clone()
        } else {
            String::new()
        };
        Some(LiveSlide {
            text: s.text.clone(),
            footer,
            parallel: s.parallel.clone(),
            style: s.style.clone().unwrap_or_else(|| pres.style.clone()),
            notes: s.notes.clone(),
            source: Some((pres.id, idx)),
            elements: s.elements.clone(),
            text_build: s.text_build,
            shown_at: None,
        })
    }

    /// Keep the live text in sync while someone edits the slide on air.
    fn refresh_live_text(&mut self) {
        if let Some((pid, idx)) = self.live.slide.current.as_ref().and_then(|s| s.source) {
            if pid == SCRIPTURE_SOURCE {
                return;
            }
            let updated = self
                .lib
                .presentation(pid)
                .and_then(|p| self.live_slide_of(p, idx));
            if let (Some(cur), Some(mut u)) = (self.live.slide.current.as_mut(), updated) {
                u.shown_at = cur.shown_at;
                if *cur != u {
                    *cur = u;
                }
            }
            self.update_next();
        }
    }

    fn update_next(&mut self) {
        let next = match self.live.slide.current.as_ref().and_then(|s| s.source) {
            Some((SCRIPTURE_SOURCE, idx)) => self.bible.slides.get(idx + 1).cloned(),
            Some((pid, idx)) => self.lib.presentation(pid).and_then(|p| {
                // Next in playing order (follows the active arrangement).
                let order = p.order();
                let pos = self.live_pos.filter(|&q| order.get(q) == Some(&idx)).or_else(|| order.iter().position(|&i| i == idx))?;
                order.get(pos + 1).and_then(|&n| self.live_slide_of(p, n))
            }),
            None => None,
        };
        self.live.next_slide = next;
    }

    /// Go live with the slide at `pos` in the presentation's playing order.
    pub(super) fn go_live_at(&mut self, pid: u64, pos: usize) {
        let Some(idx) = self.lib.presentation(pid).and_then(|p| p.order().get(pos).copied()) else { return };
        self.go_live_pos(pid, idx, Some(pos));
    }

    // -----------------------------------------------------------------
    // Live control
    // -----------------------------------------------------------------

    fn go_live(&mut self, pres_id: u64, idx: usize) {
        self.go_live_pos(pres_id, idx, None);
    }

    fn go_live_pos(&mut self, pres_id: u64, idx: usize, pos: Option<usize>) {
        // Remember where in the playing order we are (arrangements may repeat slides).
        self.live_pos = pos.or_else(|| self.lib.presentation(pres_id).and_then(|p| p.order().iter().position(|&i| i == idx)));
        let Some(pres) = self.lib.presentation(pres_id) else {
            return;
        };
        let Some(mut slide) = self.live_slide_of(pres, idx) else {
            return;
        };
        slide.shown_at = Some(Instant::now());
        let bg = pres.slides[idx]
            .background
            .clone()
            .or_else(|| pres.background.clone())
            .unwrap_or_else(|| self.lib.settings.default_background.clone());
        let (mut kind, mut secs) = self.slide_transition();
        if let Some(over) = pres.transition {
            kind = over;
            if secs <= 0.0 {
                secs = 0.5;
            }
        }
        let (bg_kind, bg_secs) = self.media_transition();
        let bg = (!bg.is_clear()).then_some(bg);
        if self.live.background.current != bg {
            self.live.background.set(bg, bg_kind, bg_secs);
        }
        self.live.slide.set(Some(slide), kind, secs);
        self.sel_pres = Some(pres_id);
        self.sel_slide = idx;
        self.update_next();
    }

    fn go_live_scripture(&mut self, idx: usize) {
        let Some(slide) = self.bible.slides.get(idx).cloned() else {
            return;
        };
        let (kind, secs) = self.slide_transition();
        if let Some(bg) = self.bible.background.clone().filter(|bg| self.live.background.current.as_ref() != Some(bg)) {
            // The scripture theme brings its own background.
            let (bk, bs) = self.media_transition();
            self.live.background.set(Some(bg), bk, bs);
        } else if self.live.background.current.is_none() {
            let bg = self.lib.settings.default_background.clone();
            let (bk, bs) = self.media_transition();
            self.live.background.set(Some(bg), bk, bs);
        }
        self.live.slide.set(Some(slide), kind, secs);
        self.update_next();
    }

    fn step(&mut self, forward: bool) {
        let source = self.live.slide.current.as_ref().and_then(|s| s.source);
        match source {
            Some((SCRIPTURE_SOURCE, idx)) => {
                let n = if forward {
                    idx + 1
                } else {
                    idx.wrapping_sub(1)
                };
                if n < self.bible.slides.len() {
                    self.go_live_scripture(n);
                }
            }
            Some((pid, idx)) => self.step_presentation(pid, idx, forward),
            None => {
                if let Some(pid) = self.sel_pres {
                    self.go_live(pid, self.sel_slide);
                }
            }
        }
    }

    fn step_presentation(&mut self, pid: u64, idx: usize, forward: bool) {
        let Some(pres) = self.lib.presentation(pid) else {
            return;
        };
        // Step through the playing order (Master or the active arrangement).
        let order = pres.order();
        let cur = self.live_pos.filter(|&q| order.get(q) == Some(&idx)).or_else(|| order.iter().position(|&i| i == idx));
        let usable = |q: &usize| pres.slides.get(order[*q]).is_some_and(|s| s.enabled);
        let target = match (cur, forward) {
            (Some(c), true) => (c + 1..order.len()).find(usable),
            (Some(c), false) => (0..c).rev().find(usable),
            (None, true) => (0..order.len()).find(usable),
            (None, false) => (0..order.len()).rev().find(usable),
        };
        if let Some(t) = target {
            self.go_live_at(pid, t);
            return;
        }
        // Continue into the next / previous presentation of the playlist.
        if !self.lib.settings.continuous_playlist {
            return;
        }
        let Some(pl) = self.sel_playlist.and_then(|id| self.lib.playlists.iter().find(|p| p.id == id)) else {
            return;
        };
        let ids: Vec<u64> = pl
            .items
            .iter()
            .filter_map(|i| match i {
                PlaylistItem::Presentation(id) => Some(*id),
                _ => None,
            })
            .collect();
        let Some(pos) = ids.iter().position(|&i| i == pid) else {
            return;
        };
        let next = if forward { ids.get(pos + 1) } else { pos.checked_sub(1).and_then(|p| ids.get(p)) };
        if let Some(&nid) = next {
            let len = self.lib.presentation(nid).map(|p| p.order().len()).unwrap_or(0);
            if len > 0 {
                self.go_live_at(nid, if forward { 0 } else { len - 1 });
            }
        }
    }

    fn clear_all(&mut self) {
        self.clear_slide();
        self.clear_background();
        self.live.props.clear();
        self.live.message = None;
        self.live.stage_only = None;
        self.live.test_pattern = false;
        self.stop_audio();
    }
    fn clear_slide(&mut self) {
        let (k, s) = self.slide_transition();
        self.live.slide.set(None, k, s);
        self.live.next_slide = None;
    }
    fn clear_background(&mut self) {
        let (k, s) = self.media_transition();
        self.live.background.set(None, k, s);
    }
    fn stop_audio(&mut self) {
        self.audio.send(AudioCmd::Stop);
        self.audio_playing_id = None;
    }

    fn toggle_prop(&mut self, prop: &Prop) {
        if let Some(i) = self.live.props.iter().position(|(p, _)| p.id == prop.id) {
            self.live.props.remove(i);
        } else {
            self.live.props.push((prop.clone(), Instant::now()));
        }
    }

    // -----------------------------------------------------------------
    // Per-frame bookkeeping
    // -----------------------------------------------------------------

    fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = now;
        if self.frame_ms.len() >= 120 {
            self.frame_ms.pop_front();
        }
        self.frame_ms.push_back(dt);

        while let Ok(ev) = self.store.rx.try_recv() {
            match ev {
                StoreEvent::TranslationLoaded(t) => self.add_translation(t),
                StoreEvent::TranslationImported {
                    translation,
                    format,
                } => {
                    self.imports_pending = self.imports_pending.saturating_sub(1);
                    let msg = format!(
                        "Imported \"{}\" — {} verses ({format})",
                        translation.name,
                        translation.verse_count()
                    );
                    self.add_translation(translation);
                    self.notify(msg);
                }
                StoreEvent::TranslationDeleted(id) => {
                    self.translations.retain(|t| t.id != id);
                    self.lib.settings.bible_selection.retain(|&s| s != id);
                    self.mark_dirty();
                    self.rebuild_scripture();
                }
                StoreEvent::Saved => {}
                StoreEvent::Error(e) => {
                    self.imports_pending = self.imports_pending.saturating_sub(1);
                    self.notify(format!("{e}"));
                }
            }
        }
        self.poll_search();
        self.poll_pptx();
        if let Some(rx) = &self.bible.search_rx {
            if let Ok(r) = rx.try_recv() {
                self.bible.results = r;
                self.bible.search_rx = None;
            }
        }
        // Self-test runs change settings in memory only; never save them.
        if self.dirty && self.ndi_selftest.is_none() && self.shot.is_none() && self.last_change.elapsed().as_secs_f32() > 0.8 {
            self.store
                .send(StoreCmd::SaveLibrary(Box::new(self.lib.clone())));
            self.dirty = false;
        }

        // Resolve each audience screen's theme override / mask from the live look.
        let look = self.live_look();
        let mut overrides = std::collections::HashMap::new();
        for scr in self.lib.settings.screens.iter().filter(|s| s.kind == ScreenKind::Audience) {
            let layers = look.layers(scr.id);
            let style = layers.theme.and_then(|r| self.lib.theme_look(r)).map(|(st, _)| st);
            let extra: Vec<TextStyle> = layers.theme.map(|r| self.lib.theme_text_styles(r).into_iter().skip(1).collect()).unwrap_or_default();
            let mask = layers
                .mask
                .and_then(|r| self.lib.theme_look(r))
                .map(|(st, bg)| (st, bg.unwrap_or(Background::Solid(Rgba::rgb(0, 0, 0)))));
            if style.is_some() || mask.is_some() {
                overrides.insert(scr.id, compositor::OutputOverride { style, extra, mask });
            }
        }
        if overrides != self.live.overrides {
            self.live.overrides = overrides;
        }

        // Timers → stage + audience overlay text.
        let local = local_secs();
        let timer = self
            .stage_timer
            .and_then(|id| self.lib.timers.iter().find(|t| t.id == id));
        self.live.stage_timer = timer.map(|t| {
            let v = t.display_secs(local);
            (t.name.clone(), fmt_secs(v), v < 0.0)
        });
        self.live.audience_timer = if self.lib.settings.show_timer_on_audience {
            timer.map(|t| fmt_secs(t.display_secs(local)))
        } else {
            None
        };
        let sh = &self.audio.shared;
        if self.audio_playing_id.is_some()
            && !sh.playing.load(std::sync::atomic::Ordering::Relaxed)
            && sh.duration_secs() > 0.0
            && sh.position_secs() >= sh.duration_secs() - 0.05
        {
            self.audio_playing_id = None;
        }
        // Live output must never stall: keep drawing at the display rate.
        ctx.request_repaint();
    }

    fn add_translation(&mut self, t: Arc<BibleTranslation>) {
        self.translations.retain(|x| x.id != t.id);
        let id = t.id;
        self.translations.push(t);
        self.translations.sort_by_key(|t| t.id);
        if self.lib.settings.bible_selection.is_empty() {
            self.lib.settings.bible_selection.push(id);
        }
        self.rebuild_scripture();
    }

    fn paint_ctx(&self) -> PaintCtx {
        PaintCtx {
            now: Instant::now(),
            time: self.start.elapsed().as_secs_f32(),
            gpu: self.gpu,
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        shot.frame += 1;
        if shot.frame >= 120 && !shot.requested {
            shot.requested = true;
            let slot = shot.result.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
        }
        let image = shot.result.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = image {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img
                .pixels
                .iter()
                .flat_map(|c| c.to_srgba_unmultiplied())
                .collect();
            if let Some(dir) = shot.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                Some(buf) => {
                    if let Err(e) = buf.save(&shot.path) {
                        eprintln!("screenshot save failed: {e}");
                    }
                }
                None => eprintln!("screenshot buffer has an unexpected size"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.frame > 900 {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for PresenterApp {
    /// Some mice/drivers deliver every right-click twice (a second press + release about
    /// one frame after the first release, at the same spot). The second click closed the
    /// context menu the first one had just opened, so the menu only flashed. Drop a
    /// secondary press/release that follows a secondary release within `DUP_MS`.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        const DUP_MS: u128 = 150;
        const DUP_DIST: f32 = 6.0;
        let now = Instant::now();
        let mut dropping = false;
        raw_input.events.retain(|e| {
            let egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, .. } = e else { return true };
            if *pressed {
                let dup = self.last_secondary_release.is_some_and(|(t, p)| now.duration_since(t).as_millis() < DUP_MS && p.distance(*pos) < DUP_DIST);
                dropping = dup;
                !dup
            } else if dropping {
                dropping = false;
                false
            } else {
                self.last_secondary_release = Some((now, *pos));
                true
            }
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.handle_shortcuts(&ctx);
        self.handle_media_drop(&ctx);

        let t = theme();
        let menu = egui::Frame::new()
            .fill(t.surface_titlebar)
            .inner_margin(egui::Margin::symmetric(SPACE_3 as i8, SPACE_1_5 as i8));
        egui::Panel::top("menu")
            .frame(menu)
            .show_separator_line(false)
            .show(ui, |ui| self.menu_bar(ui));
        let bar = egui::Frame::new()
            .fill(t.surface_chrome)
            .inner_margin(egui::Margin::symmetric(SPACE_4 as i8, SPACE_2_5 as i8));
        egui::Panel::top("toolbar")
            .exact_size(H_TOOLBAR)
            .frame(bar)
            .show(ui, |ui| self.toolbar(ui));
        let side = egui::Frame::new().fill(t.surface_chrome);
        let full_editor = self.mode == Mode::Edit;
        if !full_editor {
        egui::Panel::right("live")
            .resizable(true)
            .default_size(W_PANEL)
            .min_size(320.0)
            .frame(side)
            .show(ui, |ui| {
                self.right_panel(ui);
                self.focus_pane(ui, ui.max_rect(), Pane::Live);
            });
        }
        if self.bin_open && !full_editor && self.mode != Mode::Bible {
            egui::Panel::bottom("bin")
                .resizable(true)
                .default_size(230.0)
                .min_size(140.0)
                .frame(side)
                .show(ui, |ui| {
                    self.bin_panel(ui);
                    // The Media tab registers its two subpanels itself.
                    if self.bin != BinTab::Media {
                        self.focus_pane(ui, ui.max_rect(), Pane::Media);
                    }
                });
        }
        if !full_editor {
            egui::Panel::left("library")
                .resizable(true)
                .default_size(W_SIDEBAR + 20.0)
                .min_size(200.0)
                .frame(side)
                .show(ui, |ui| {
                    self.left_panel(ui);
                    self.focus_pane(ui, ui.max_rect(), Pane::Library);
                });
        }
        let center = egui::Frame::new().fill(t.surface_app);
        egui::CentralPanel::default()
            .frame(center)
            .show(ui, |ui| match self.mode {
                Mode::Show => {
                    self.slide_grid(ui);
                    self.focus_pane(ui, ui.max_rect(), Pane::ShowSlides);
                }
                Mode::Edit => self.editor(ui),
                Mode::Reflow => padded(ui, |ui| self.reflow_editor(ui)),
                Mode::Bible => padded(ui, |ui| self.bible_panel(ui)),
            });
        self.bible_dialogs(&ctx);
        self.search_window(&ctx);
        self.drag_ghost(&ctx);
        self.screen_config_window(&ctx);
        self.looks_window(&ctx);
        self.app_windows(&ctx);
        self.transition_picker(&ctx);
        self.confirm_delete_window(&ctx);
        self.song_import_window(&ctx);
        self.pp_import_window(&ctx);
        self.theme_menu(&ctx);
        self.arrangement_windows(&ctx);
        if self.shot.is_none() && self.ndi_selftest.is_none() {
            self.output_windows(&ctx);
        }
        if self.shot.is_none() {
            self.update_ndi(&ctx);
        }
        if let Some(t0) = self.ndi_selftest {
            if t0.elapsed().as_secs_f32() > 2.5 && self.audience_open {
                // Operator turns the audience screens off: NDI must keep running, cleared.
                self.audience_open = false;
                for s in self.lib.settings.screens.clone() {
                    if s.output == OutputKind::Ndi {
                        let st = self.ndi_status(s.id);
                        let _ = writeln!(std::io::stdout(), "turned off at frames={}", st.frames);
                    }
                }
            }
            if t0.elapsed().as_secs_f32() > 6.0 {
                for s in self.lib.settings.screens.clone() {
                    if s.output == OutputKind::Ndi {
                        let st = self.ndi_status(s.id);
                        let _ = writeln!(std::io::stdout(), "NDI {} running={} cleared={} frames={} receivers={} error={:?}", s.output_name, st.running, st.cleared, st.frames, st.connections, st.error);
                    }
                }
                match crate::ndi::runtime() {
                    Ok(l) => { let _ = writeln!(std::io::stdout(), "runtime {} at {}", l.version, l.path); }
                    Err(e) => { let _ = writeln!(std::io::stdout(), "runtime error: {e}"); }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.handle_screenshot(&ctx);
    }

    fn on_exit(&mut self) {
        self.ndi_outputs.clear(); // stops NDI sources cleanly
        if self.ndi_selftest.is_none() && self.shot.is_none() {
            self.store
                .send(StoreCmd::SaveLibrary(Box::new(self.lib.clone())));
        }
        self.store.shutdown();
        self.audio.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Small helpers shared by the sub-modules
// ---------------------------------------------------------------------------

fn setup_style(ctx: &egui::Context) {
    // Interface fonts (Inter) and the theme's colours for egui's own widgets.
    crate::ui::fonts::install(ctx);
    crate::ui::theme::apply(ctx);
    add_symbol_fallback(ctx);
    // Installed fonts: listed in the Text tab, loaded only when used.
    ctx.add_font_provider(std::sync::Arc::new(crate::fonts::Provider::new()));
    let repaint = ctx.clone();
    let cache = crate::store::default_db_path().with_file_name("fonts-cache.json");
    crate::fonts::start_scan(cache, move || repaint.request_repaint());
}

/// Use the operating system's symbol font (if present) as a last-resort
/// fallback so arrows and pictograms always render.
fn add_symbol_fallback(ctx: &egui::Context) {
    let candidates = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    // Native UI face first (the original uses the system UI font).
    let ui_fonts = [
        r"C:\Windows\Fonts\segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    ];
    for path in ui_fonts {
        if let Ok(bytes) = std::fs::read(path) {
            ctx.add_font(egui::epaint::text::FontInsert {
                name: "system-ui".into(),
                data: egui::FontData::from_owned(bytes),
                families: vec![egui::epaint::text::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::epaint::text::FontPriority::Highest,
                }],
            });
            break;
        }
    }
    // Bold family used by the Text tab's "B" / Sans Bold.
    let bold_fonts = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    let bold_family = egui::FontFamily::Name(compositor::BOLD_FAMILY.into());
    let mut bold_ok = false;
    for path in bold_fonts {
        if let Ok(bytes) = std::fs::read(path) {
            ctx.add_font(egui::epaint::text::FontInsert {
                name: "system-bold".into(),
                data: egui::FontData::from_owned(bytes),
                families: vec![egui::epaint::text::InsertFontFamily { family: bold_family.clone(), priority: egui::epaint::text::FontPriority::Highest }],
            });
            bold_ok = true;
            break;
        }
    }
    compositor::set_bold_available(bold_ok);
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
                .into_iter()
                .chain(crate::ui::fonts::families())
                .map(|family| egui::epaint::text::InsertFontFamily {
                    family,
                    priority: egui::epaint::text::FontPriority::Lowest,
                })
                .collect();
            ctx.add_font(egui::epaint::text::FontInsert {
                name: "system-symbols".into(),
                data: egui::FontData::from_owned(bytes),
                families,
            });
            break;
        }
    }
}

/// Uppercase rubric inside a pane (no add button).
fn section_header(ui: &mut egui::Ui, text: &str) {
    let t = theme();
    let g = widgets::tracked(ui.painter(), &text.to_uppercase(), ui::fonts::section_label(), t.text_muted, ui::fonts::SECTION_TRACKING);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x, 22.0), Sense::hover());
    ui.painter().galley(pos2(rect.min.x, rect.center().y - g.size().y * 0.5), g, t.text_muted);
}

/// Inner margin for centre views other than the slide grid.
fn padded(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(SPACE_6 as i8, SPACE_4 as i8))
        .show(ui, add);
}

fn color_edit(ui: &mut egui::Ui, c: &mut Rgba) {
    let mut col = c.to_color();
    if ui.color_edit_button_srgba(&mut col).changed() {
        *c = Rgba::from_color(col);
    }
}

fn background_combo(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut Option<Background>,
    media: &[MediaItem],
    none_label: &str,
) {
    let current = match value {
        None => none_label.to_owned(),
        Some(bg) if bg.is_clear() => "No background".to_owned(),
        Some(bg) => media
            .iter()
            .find(|m| &m.background == bg)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| bg.kind_label().to_owned()),
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(180.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(value.is_none(), none_label).clicked() {
                *value = None;
            }
            if ui.selectable_label(value.as_ref().is_some_and(|b| b.is_clear()), "No background").clicked() {
                *value = Some(Background::NONE);
            }
            for m in media {
                if ui
                    .selectable_label(value.as_ref() == Some(&m.background), &m.name)
                    .clicked()
                {
                    *value = Some(m.background.clone());
                }
            }
        });
}

fn local_secs() -> f64 {
    let now = chrono::Local::now();
    now.num_seconds_from_midnight() as f64 + now.nanosecond() as f64 / 1e9
}

fn clock_text() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn fmt_secs(v: f64) -> String {
    let neg = v < 0.0;
    let s = v.abs().floor() as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    let body = if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    };
    if neg { format!("-{body}") } else { body }
}
