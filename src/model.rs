//! Module D — Data model & presenter state.
//!
//! Everything in here is plain, serialisable data. The UI thread owns the
//! [`Library`]; the store thread receives cloned snapshots to persist, so the
//! UI never waits on disk.

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

/// An sRGB colour with straight (unmultiplied) alpha.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }
    pub fn to_color(self) -> Color32 {
        let [r, g, b, a] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
    pub fn from_color(c: Color32) -> Self {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        Self([r, g, b, a])
    }
    /// Gamma-space floats (egui renders in gamma space).
    pub fn to_f32(self) -> [f32; 4] {
        let [r, g, b, a] = self.0;
        [
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        ]
    }
}

/// Layer 0 content.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Background {
    Solid(Rgba),
    Linear {
        a: Rgba,
        b: Rgba,
        angle_deg: f32,
    },
    Radial {
        a: Rgba,
        b: Rgba,
    },
    Motion {
        a: Rgba,
        b: Rgba,
        speed: f32,
    },
    /// Video file. Decoding needs the FFmpeg backend (placeholder in this build).
    Video {
        path: String,
    },
    /// Still picture from the computer (PNG, JPEG, WebP, GIF, BMP), drawn to fill the screen.
    Image {
        path: String,
    },
    /// Live capture card input (placeholder in this build).
    Capture {
        name: String,
    },
}

impl Background {
    /// A slide whose background element was deleted: shows no background
    /// even if the presentation has one.
    pub const NONE: Background = Background::Solid(Rgba([0, 0, 0, 0]));

    pub fn is_clear(&self) -> bool {
        matches!(self, Background::Solid(c) if c.0[3] == 0)
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Background::Solid(_) => "Color",
            Background::Linear { .. } => "Gradient",
            Background::Radial { .. } => "Radial",
            Background::Motion { .. } => "Motion",
            Background::Video { .. } => "Video",
            Background::Image { .. } => "Picture",
            Background::Capture { .. } => "Live input",
        }
    }
    /// Two representative colours, used for cheap thumbnails.
    pub fn colors(&self) -> (Rgba, Rgba) {
        match self {
            Background::Solid(c) => (*c, *c),
            Background::Linear { a, b, .. }
            | Background::Radial { a, b }
            | Background::Motion { a, b, .. } => (*a, *b),
            Background::Video { .. } => (Rgba::rgb(20, 24, 32), Rgba::rgb(48, 56, 72)),
            Background::Image { .. } => (Rgba::rgb(24, 24, 28), Rgba::rgb(24, 24, 28)),
            Background::Capture { .. } => (Rgba::rgb(16, 32, 24), Rgba::rgb(40, 72, 56)),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TextStyle {
    /// Font size in pixels on a 1920×1080 canvas.
    pub size: f32,
    pub color: Rgba,
    pub shadow: bool,
    pub uppercase: bool,
    pub align: TextAlign,
    /// Text box as fractions of the canvas: x, y, width, height.
    #[serde(default = "default_box")]
    pub box_rect: [f32; 4],
    /// Optional fill behind the text box (e.g. a black lower-third bar).
    #[serde(default)]
    pub box_fill: Option<Rgba>,
    #[serde(default)]
    pub valign: VAlign,
    // ---- Text tab -------------------------------------------------------
    #[serde(default)]
    pub font: FontFace,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    /// Lower / Title case (UPPERCASE stays in `uppercase`).
    #[serde(default)]
    pub transform: TextTransform,
    /// Line height multiplier.
    #[serde(default = "one")]
    pub line_spacing: f32,
    /// Extra space between characters (px on the 1080p canvas).
    #[serde(default)]
    pub letter_spacing: f32,
    /// Installed font family (empty = the built-in face in `font`).
    #[serde(default)]
    pub font_family: String,
    /// Style of `font_family`, e.g. "Regular", "Bold Italic", "Black".
    #[serde(default)]
    pub font_style: String,
    /// 0 = normal, 1 = superscript, -1 = subscript.
    #[serde(default)]
    pub baseline: i8,
    /// Extra space between lines (px on the 1080p canvas).
    #[serde(default)]
    pub line_gap: f32,
    /// Extra space after each paragraph (px on the 1080p canvas).
    #[serde(default)]
    pub para_spacing: f32,
    /// Text margins inside the box: left, top, bottom, right (px on the 1080p canvas).
    #[serde(default)]
    pub margins: [f32; 4],
    /// Text outline colour and width (px on the 1080p canvas).
    #[serde(default)]
    pub outline: Option<(Rgba, f32)>,
    /// Shrink text so it always fits its box.
    #[serde(default = "yes")]
    pub autofit: bool,
    /// Inner padding of the box (fraction of the canvas height).
    #[serde(default)]
    pub padding: f32,
    // ---- Shape tab ------------------------------------------------------
    /// Box outline colour and width.
    #[serde(default)]
    pub box_stroke: Option<(Rgba, f32)>,
    /// Corner radius (px on the 1080p canvas).
    #[serde(default)]
    pub box_corner: f32,
    #[serde(default = "one")]
    pub opacity: f32,
    /// Rotation in degrees (shapes and media).
    #[serde(default)]
    pub rotation: f32,
    /// Drop shadow of the box/shape: colour and offset (px on the 1080p canvas).
    #[serde(default)]
    pub box_shadow: Option<(Rgba, [f32; 2])>,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FontFace {
    #[default]
    Regular,
    Bold,
    Monospace,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TextTransform {
    #[default]
    None,
    Lower,
    Title,
    /// Lowercase letters drawn as smaller capitals.
    SmallCaps,
}

/// An element added to a slide with the editor's "+" menu.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Element {
    pub id: u64,
    pub name: String,
    pub kind: ElementKind,
    /// Text inside the element (text boxes and shapes).
    pub text: String,
    /// Geometry (`box_rect`), fill, outline, text formatting…
    pub style: TextStyle,
    pub build: BuildPair,
}

impl Default for Element {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Text".into(),
            kind: ElementKind::Text,
            text: String::new(),
            style: TextStyle { box_rect: [0.3, 0.35, 0.4, 0.3], size: 64.0, ..TextStyle::default() },
            build: BuildPair::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ElementKind {
    Text,
    Shape { shape: ShapeKind, sides: u8 },
    Media { source: MediaSource },
    VideoInput { name: String },
    Web { url: String },
}

impl ElementKind {
    pub fn icon(&self) -> &'static str {
        match self {
            ElementKind::Text => "T",
            ElementKind::Shape { .. } => "■",
            ElementKind::Media { .. } => "▣",
            ElementKind::VideoInput { .. } => "◉",
            ElementKind::Web { .. } => "🌐",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum MediaSource {
    Image(String),
    Video(String),
    Background(Background),
}

// ---------------------------------------------------------------------------
// Media paths from imported files
// ---------------------------------------------------------------------------

/// True when `p` names a file on a local drive (`C:\…`), so opening it cannot
/// reach another computer. Rejected: network shares (`\\host\share\…`,
/// `//host/…`), device and `\\?\UNC\` paths, URLs (`http://…`) and relative
/// paths. An empty path (nothing to open) counts as local.
///
/// Used where paths come from files other people made (ProPresenter imports,
/// library backups): just checking whether such a path exists would make
/// Windows connect to that computer and send the user's sign-in hash.
/// Media the operator picks with a file dialog is not checked.
pub fn is_local_media_path(p: &str) -> bool {
    if p.is_empty() {
        return true;
    }
    if p.contains("://") {
        return false;
    }
    let path = std::path::Path::new(p);
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(path.components().next(), Some(Component::Prefix(pre)) if matches!(pre.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            && path.is_absolute()
    }
    #[cfg(not(windows))]
    {
        path.is_absolute() && !p.starts_with("//")
    }
}

impl Background {
    /// Image/video backgrounds whose path is not local become `NONE`.
    /// Returns true if something was removed.
    pub fn drop_non_local_media(&mut self) -> bool {
        match self {
            Background::Image { path } | Background::Video { path } if !is_local_media_path(path) => {
                *self = Background::NONE;
                true
            }
            _ => false,
        }
    }
}

impl Presentation {
    /// Removes every media reference that is not a local file (see
    /// [`is_local_media_path`]). Returns how many were removed.
    pub fn drop_non_local_media(&mut self) -> usize {
        let mut n = 0;
        if self.background.as_mut().is_some_and(Background::drop_non_local_media) {
            self.background = None;
            n += 1;
        }
        for s in &mut self.slides {
            if s.background.as_mut().is_some_and(Background::drop_non_local_media) {
                s.background = None;
                n += 1;
            }
            let before = s.elements.len();
            s.elements.retain_mut(|e| match &mut e.kind {
                ElementKind::Media { source: MediaSource::Image(p) | MediaSource::Video(p) } => is_local_media_path(p),
                ElementKind::Media { source: MediaSource::Background(b) } => !b.drop_non_local_media(),
                _ => true,
            });
            n += before - s.elements.len();
        }
        n
    }
}

impl Library {
    /// [`Presentation::drop_non_local_media`] over the whole library, plus media
    /// bin items, audio items and the default background. Ids are kept (cleared
    /// items stay in their playlists, just empty). Returns how many were removed.
    pub fn drop_non_local_media(&mut self) -> usize {
        let mut n: usize = self.presentations.iter_mut().chain(self.themes.iter_mut()).map(Presentation::drop_non_local_media).sum();
        for m in &mut self.media {
            n += m.background.drop_non_local_media() as usize;
        }
        for a in &mut self.audio {
            if !is_local_media_path(&a.path) {
                a.path.clear();
                n += 1;
            }
        }
        if self.settings.default_background.drop_non_local_media() {
            self.settings.default_background = Background::Solid(Rgba::rgb(0, 0, 0));
            n += 1;
        }
        n
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    RoundedRect,
    Ellipse,
    Triangle,
    RightTriangle,
    Rhombus,
    Polygon,
    Star,
    DoubleArrow,
    Arrow,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 10] = [
        ShapeKind::Rectangle,
        ShapeKind::RoundedRect,
        ShapeKind::Ellipse,
        ShapeKind::Triangle,
        ShapeKind::RightTriangle,
        ShapeKind::Rhombus,
        ShapeKind::Polygon,
        ShapeKind::Star,
        ShapeKind::DoubleArrow,
        ShapeKind::Arrow,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ShapeKind::Rectangle => "Rectangle",
            ShapeKind::RoundedRect => "Rounded Rect",
            ShapeKind::Ellipse => "Ellipse",
            ShapeKind::Triangle => "Triangle",
            ShapeKind::RightTriangle => "Right Triangle",
            ShapeKind::Rhombus => "Rhombus",
            ShapeKind::Polygon => "Polygon",
            ShapeKind::Star => "Star",
            ShapeKind::DoubleArrow => "Double Arrow",
            ShapeKind::Arrow => "Arrow",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            ShapeKind::Rectangle => "■",
            ShapeKind::RoundedRect => "▢",
            ShapeKind::Ellipse => "●",
            ShapeKind::Triangle => "▲",
            ShapeKind::RightTriangle => "◣",
            ShapeKind::Rhombus => "◆",
            ShapeKind::Polygon => "⬟",
            ShapeKind::Star => "★",
            ShapeKind::DoubleArrow => "⬌",
            ShapeKind::Arrow => "➡",
        }
    }
}

/// Build In / Build Out animation of one element.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Build {
    pub effect: BuildEffect,
    pub duration: f32,
    pub delay: f32,
}

impl Default for Build {
    fn default() -> Self {
        Self { effect: BuildEffect::None, duration: 0.5, delay: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BuildPair {
    pub build_in: Build,
    pub build_out: Build,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum BuildEffect {
    #[default]
    None,
    Fade,
    FlyLeft,
    FlyRight,
    FlyTop,
    FlyBottom,
    Zoom,
}

impl BuildEffect {
    pub const ALL: [BuildEffect; 7] = [
        BuildEffect::None,
        BuildEffect::Fade,
        BuildEffect::FlyLeft,
        BuildEffect::FlyRight,
        BuildEffect::FlyTop,
        BuildEffect::FlyBottom,
        BuildEffect::Zoom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BuildEffect::None => "None",
            BuildEffect::Fade => "Fade",
            BuildEffect::FlyLeft => "Fly from Left",
            BuildEffect::FlyRight => "Fly from Right",
            BuildEffect::FlyTop => "Fly from Top",
            BuildEffect::FlyBottom => "Fly from Bottom",
            BuildEffect::Zoom => "Zoom",
        }
    }
}

/// Vertical placement of text inside its box.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum VAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

pub fn default_box() -> [f32; 4] {
    [0.05, 0.07, 0.90, 0.77]
}

/// Points at one slide of a theme.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThemeRef {
    pub theme: u64,
    pub slide: u64,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 84.0,
            color: Rgba::rgb(255, 255, 255),
            shadow: true,
            uppercase: false,
            align: TextAlign::Center,
            box_rect: default_box(),
            box_fill: None,
            valign: VAlign::Center,
            font: FontFace::Regular,
            italic: false,
            underline: false,
            strike: false,
            transform: TextTransform::None,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            font_family: String::new(),
            font_style: String::new(),
            baseline: 0,
            line_gap: 0.0,
            para_spacing: 0.0,
            margins: [0.0; 4],
            outline: None,
            autofit: true,
            padding: 0.0,
            box_stroke: None,
            box_corner: 0.0,
            opacity: 1.0,
            rotation: 0.0,
            box_shadow: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Slide {
    pub id: u64,
    pub text: String,
    /// Group label such as "Verse 1" or "Chorus".
    pub group: String,
    pub group_color: Rgba,
    pub notes: String,
    pub footer: String,
    /// Extra side-by-side columns (used for parallel Bible translations).
    #[serde(default)]
    pub parallel: Vec<String>,
    pub background: Option<Background>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Per-slide text style (theme slides each have their own look).
    #[serde(default)]
    pub style: Option<TextStyle>,
    /// Extra elements added with the editor's "+" menu (front first).
    #[serde(default)]
    pub elements: Vec<Element>,
    /// Build In / Out of the slide's main text.
    #[serde(default)]
    pub text_build: BuildPair,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PresentationKind {
    Song,
    Presentation,
    Scripture,
    /// A theme: a set of styled slides other presentations can use.
    Theme,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Presentation {
    pub id: u64,
    pub name: String,
    pub kind: PresentationKind,
    pub author: String,
    pub copyright: String,
    pub style: TextStyle,
    pub background: Option<Background>,
    pub slides: Vec<Slide>,
    /// Credits shown in the editor's Copyright section.
    #[serde(default)]
    pub meta: SongMeta,
    /// Canvas size the slides are designed for.
    #[serde(default = "default_size")]
    pub size: [u32; 2],
    /// Transition override for this presentation (None = use the global one).
    #[serde(default)]
    pub transition: Option<TransitionKind>,
    /// Theme folder (themes only), e.g. "Lyrics".
    #[serde(default)]
    pub folder: String,
    /// Theme slide this presentation's look came from.
    #[serde(default)]
    pub theme: Option<ThemeRef>,
    /// Song arrangements: custom orders of groups ("Chorus Only", …).
    #[serde(default)]
    pub arrangements: Vec<Arrangement>,
    /// Selected arrangement (None = Master, i.e. every slide in order).
    #[serde(default)]
    pub active_arrangement: Option<u64>,
}

/// A named order of groups; a group may appear any number of times.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Arrangement {
    pub id: u64,
    pub name: String,
    pub groups: Vec<String>,
}

impl Presentation {
    /// Groups in master order (each name once) with their colours.
    pub fn master_groups(&self) -> Vec<(String, Rgba)> {
        let mut out: Vec<(String, Rgba)> = Vec::new();
        for s in &self.slides {
            if !out.iter().any(|(g, _)| *g == s.group) {
                out.push((s.group.clone(), s.group_color));
            }
        }
        out
    }
    pub fn group_color_of(&self, group: &str) -> Rgba {
        self.slides.iter().find(|s| s.group == group).map(|s| s.group_color).unwrap_or_else(|| group_color(group))
    }
    pub fn arrangement(&self) -> Option<&Arrangement> {
        let id = self.active_arrangement?;
        self.arrangements.iter().find(|a| a.id == id)
    }
    /// Slide indices in playing order: the active arrangement's groups
    /// (each expanded to all its slides), or every slide for Master.
    pub fn order(&self) -> Vec<usize> {
        match self.arrangement() {
            None => (0..self.slides.len()).collect(),
            Some(a) => a
                .groups
                .iter()
                .flat_map(|g| self.slides.iter().enumerate().filter(move |(_, s)| s.group == *g).map(|(i, _)| i))
                .collect(),
        }
    }
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind: PresentationKind::Presentation,
            author: String::new(),
            copyright: String::new(),
            style: TextStyle::default(),
            background: None,
            slides: Vec::new(),
            meta: SongMeta::default(),
            size: default_size(),
            transition: None,
            folder: String::new(),
            theme: None,
            arrangements: Vec::new(),
            active_arrangement: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PlaylistItem {
    Header(PlaylistHeader),
    Presentation(u64),
}

impl PlaylistItem {
    pub fn header(name: impl Into<String>) -> Self {
        Self::Header(PlaylistHeader { name: name.into(), color: None })
    }
}

/// A section rubric inside a playlist ("Worship", "Message"…).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(from = "HeaderRepr")]
pub struct PlaylistHeader {
    pub name: String,
    /// Picked by the operator; `None` takes the section colours in turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<HeaderColor>,
}

/// Libraries saved before headers had a colour store just the name.
#[derive(Deserialize)]
#[serde(untagged)]
enum HeaderRepr {
    Name(String),
    Full {
        name: String,
        #[serde(default)]
        color: Option<HeaderColor>,
    },
}

impl From<HeaderRepr> for PlaylistHeader {
    fn from(r: HeaderRepr) -> Self {
        match r {
            HeaderRepr::Name(name) => Self { name, color: None },
            HeaderRepr::Full { name, color } => Self { name, color },
        }
    }
}

/// Header palette: named, so each one follows the light / dark theme.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum HeaderColor {
    Orange,
    Coral,
    Red,
    Pink,
    Violet,
    Purple,
    Blue,
    Sky,
    Green,
    Teal,
    Gray,
}

impl HeaderColor {
    pub const ALL: [Self; 11] = [
        Self::Orange,
        Self::Coral,
        Self::Red,
        Self::Pink,
        Self::Violet,
        Self::Purple,
        Self::Blue,
        Self::Sky,
        Self::Green,
        Self::Teal,
        Self::Gray,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Orange => "Orange",
            Self::Coral => "Coral",
            Self::Red => "Red",
            Self::Pink => "Pink",
            Self::Violet => "Violet",
            Self::Purple => "Purple",
            Self::Blue => "Blue",
            Self::Sky => "Sky",
            Self::Green => "Green",
            Self::Teal => "Teal",
            Self::Gray => "Gray",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub items: Vec<PlaylistItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PropKind {
    Logo { text: String },
    LowerThird { title: String, subtitle: String },
    Watermark { text: String },
}

/// Layer 1 content.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Prop {
    pub id: u64,
    pub name: String,
    pub kind: PropKind,
    pub color: Rgba,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MediaItem {
    pub id: u64,
    pub name: String,
    pub background: Background,
}

/// A playlist (or a folder of playlists) in the Media bin.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct MediaPlaylist {
    pub id: u64,
    pub name: String,
    /// True for a folder; folders hold playlists via `parent`, not items.
    pub folder: bool,
    pub parent: Option<u64>,
    /// Ids of `MediaItem`s in this playlist.
    pub items: Vec<u64>,
    /// Folders only: its playlists are hidden in the bin list.
    pub collapsed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudioItem {
    pub id: u64,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum TimerKind {
    Countdown { secs: u32 },
    CountdownTo { hour: u8, minute: u8 },
    Elapsed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Timer {
    pub id: u64,
    pub name: String,
    pub kind: TimerKind,
    /// Seconds accumulated while running (runtime state, persisted for safety).
    #[serde(default)]
    pub accumulated: f64,
    #[serde(skip)]
    pub running_since: Option<std::time::Instant>,
}

impl Timer {
    pub fn elapsed(&self) -> f64 {
        self.accumulated
            + self
                .running_since
                .map(|s| s.elapsed().as_secs_f64())
                .unwrap_or(0.0)
    }
    /// Seconds to display (negative = overrun for countdowns).
    pub fn display_secs(&self, now_local_secs: f64) -> f64 {
        match &self.kind {
            TimerKind::Countdown { secs } => *secs as f64 - self.elapsed(),
            TimerKind::CountdownTo { hour, minute } => {
                let target = *hour as f64 * 3600.0 + *minute as f64 * 60.0;
                let v = target - now_local_secs;
                // Long past today → count towards the same time tomorrow.
                if v < -12.0 * 3600.0 {
                    v + 24.0 * 3600.0
                } else {
                    v
                }
            }
            TimerKind::Elapsed => self.elapsed(),
        }
    }
    pub fn is_running(&self) -> bool {
        self.running_since.is_some() || matches!(self.kind, TimerKind::CountdownTo { .. })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TransitionKind {
    Cut,
    Dissolve,
    Wipe,
    Zoom,
    Push,
    DipToBlack,
    WipeUp,
    ZoomOut,
    PushUp,
    Cover,
    Reveal,
    BoxIn,
}

impl TransitionKind {
    /// Everything the Advanced picker offers (Cut and plain Fade have their own buttons).
    pub const ALL: [TransitionKind; 12] = [
        TransitionKind::Cut,
        TransitionKind::Dissolve,
        TransitionKind::DipToBlack,
        TransitionKind::Wipe,
        TransitionKind::WipeUp,
        TransitionKind::BoxIn,
        TransitionKind::Push,
        TransitionKind::PushUp,
        TransitionKind::Cover,
        TransitionKind::Reveal,
        TransitionKind::Zoom,
        TransitionKind::ZoomOut,
    ];
    pub fn label(self) -> &'static str {
        match self {
            TransitionKind::Cut => "Cut",
            TransitionKind::Dissolve => "Dissolve",
            TransitionKind::Wipe => "Wipe Right",
            TransitionKind::Zoom => "Zoom In",
            TransitionKind::Push => "Push Left",
            TransitionKind::DipToBlack => "Dip to Black",
            TransitionKind::WipeUp => "Wipe Up",
            TransitionKind::ZoomOut => "Zoom Out",
            TransitionKind::PushUp => "Push Up",
            TransitionKind::Cover => "Cover",
            TransitionKind::Reveal => "Reveal",
            TransitionKind::BoxIn => "Box",
        }
    }
    /// Picker category.
    pub fn category(self) -> &'static str {
        match self {
            TransitionKind::Cut | TransitionKind::Dissolve | TransitionKind::DipToBlack => "Fades",
            TransitionKind::Wipe | TransitionKind::WipeUp | TransitionKind::BoxIn => "Wipes",
            TransitionKind::Push | TransitionKind::PushUp | TransitionKind::Cover | TransitionKind::Reveal => "Moves",
            TransitionKind::Zoom | TransitionKind::ZoomOut => "Zooms",
        }
    }
}

/// Which of the three transition buttons is selected.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TransMode {
    Cut,
    Fade,
    Advanced,
}

/// One transition control (slides or media): mode, time and the advanced pick.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TransitionSetting {
    pub mode: TransMode,
    pub secs: f32,
    pub advanced: TransitionKind,
}

impl Default for TransitionSetting {
    fn default() -> Self {
        Self { mode: TransMode::Fade, secs: 0.5, advanced: TransitionKind::Wipe }
    }
}

impl TransitionSetting {
    /// The transition actually used when something goes live.
    pub fn effective(&self) -> (TransitionKind, f32) {
        match self.mode {
            TransMode::Cut => (TransitionKind::Cut, 0.0),
            TransMode::Fade => (TransitionKind::Dissolve, self.secs),
            TransMode::Advanced => (self.advanced, self.secs),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Transition control under the slide grid.
    pub slide_trans: TransitionSetting,
    /// Transition control under the media bin (backgrounds / video).
    pub media_trans: TransitionSetting,
    /// Advanced transitions starred in the picker.
    pub transition_favorites: Vec<TransitionKind>,
    /// Most recently picked advanced transitions (newest first).
    pub transition_recents: Vec<TransitionKind>,
    pub default_background: Background,
    pub verses_per_slide: u8,
    pub slide_thumb: f32,
    pub show_timer_on_audience: bool,
    /// Translation ids shown together (first = primary).
    pub bible_selection: Vec<i64>,
    /// Theme slide used for scripture: its main text box shows the verse and
    /// its "Cite" text box shows the reference (Book 1:1).
    pub bible_theme: Option<ThemeRef>,
    /// Add the translation abbreviation(s) after the reference.
    pub bible_cite_version: bool,
    /// Output screens (audience and stage), like Screens → Configure Screens.
    pub screens: Vec<ScreenConfig>,
    /// Audience looks (which layers go to which audience screen).
    pub looks: Vec<Look>,
    pub live_look: u64,
    /// Step from the last slide of a presentation into the next playlist item.
    pub continuous_playlist: bool,
    /// Screen whose picture the right-hand preview shows.
    pub preview_screen: u64,
    /// Media drawer: width of the playlist list subpanel, and whether it is hidden.
    pub media_list_w: f32,
    pub media_list_hidden: bool,
    /// Interface theme: false = dark (default), true = light.
    pub ui_light: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ScreenKind {
    Audience,
    Stage,
}

/// Where a screen's picture goes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum OutputKind {
    /// A normal window (handy for testing / operator monitors).
    Window,
    /// Borderless full screen at the configured position (a projector/TV).
    FullScreen,
    /// NDI network stream (placeholder in this build).
    Ndi,
    /// Not sent anywhere.
    Off,
}

impl OutputKind {
    pub const ALL: [OutputKind; 4] = [
        OutputKind::FullScreen,
        OutputKind::Window,
        OutputKind::Ndi,
        OutputKind::Off,
    ];
    pub fn label(self) -> &'static str {
        match self {
            OutputKind::Window => "Window",
            OutputKind::FullScreen => "Display (full screen)",
            OutputKind::Ndi => "NDI",
            OutputKind::Off => "None",
        }
    }
}

/// One configured screen (Screens → Configure Screens…).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScreenConfig {
    pub id: u64,
    pub name: String,
    pub kind: ScreenKind,
    pub resolution: [u32; 2],
    /// Video mode label, e.g. "1080p60".
    pub mode: String,
    pub output: OutputKind,
    /// Name of the physical output / stream.
    pub output_name: String,
    /// Window / display position and size in desktop pixels.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// Colour shown behind everything when enabled.
    pub screen_color: Option<Rgba>,
    /// Colour tab: 1.0 = unchanged, lower = dimmer.
    pub brightness: f32,
    /// Colour tab: tint colour and strength 0..1.
    pub tint: Rgba,
    pub tint_amount: f32,
    /// Alpha Key tab (NDI): send a transparent background instead of black.
    pub alpha_key: bool,
    pub alpha_mode: AlphaMode,
}

/// How transparency is encoded in a keyed NDI output.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AlphaMode {
    /// Colour and alpha are independent channels (colour not multiplied by alpha).
    #[default]
    Straight,
    /// Transparency is already applied into the colour channels.
    Premultiplied,
}

impl AlphaMode {
    pub fn label(self) -> &'static str {
        match self {
            AlphaMode::Straight => "Straight",
            AlphaMode::Premultiplied => "Premultiplied",
        }
    }
}

impl Default for ScreenConfig {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Screen".into(),
            kind: ScreenKind::Audience,
            resolution: [1920, 1080],
            mode: "1080p60".into(),
            output: OutputKind::Window,
            output_name: "Display 2".into(),
            pos: [100.0, 100.0],
            size: [960.0, 540.0],
            screen_color: None,
            brightness: 1.0,
            tint: Rgba::rgb(255, 160, 80),
            tint_amount: 0.0,
            alpha_key: false,
            alpha_mode: AlphaMode::Straight,
        }
    }
}

impl ScreenConfig {
    /// Alpha key is active (only NDI outputs carry alpha).
    pub fn keyed(&self) -> bool {
        self.alpha_key && self.output == OutputKind::Ndi
    }
    pub fn aspect(&self) -> f32 {
        self.resolution[0].max(1) as f32 / self.resolution[1].max(1) as f32
    }
}

pub fn default_screens() -> Vec<ScreenConfig> {
    vec![
        ScreenConfig {
            id: 1,
            name: "Main".into(),
            output_name: "Display 2".into(),
            pos: [1920.0, 0.0],
            size: [1920.0, 1080.0],
            output: OutputKind::FullScreen,
            ..Default::default()
        },
        ScreenConfig {
            id: 2,
            name: "Stream".into(),
            output: OutputKind::Ndi,
            output_name: "LUMEN NDI".into(),
            mode: "1080p29.97".into(),
            ..Default::default()
        },
        ScreenConfig {
            id: 3,
            name: "Stage".into(),
            kind: ScreenKind::Stage,
            output_name: "Display 3".into(),
            pos: [200.0, 200.0],
            ..Default::default()
        },
    ]
}

/// Layers one audience screen shows under a look.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayerSet {
    pub props_messages: bool,
    /// Announcements layer (here: the audience timer overlay).
    pub announcements: bool,
    pub slide: bool,
    /// Backgrounds, gradients, motion and video files.
    pub media: bool,
    /// Live camera / capture inputs.
    pub video_input: bool,
    /// Mask: a theme slide drawn over the output, leaving its text box open.
    pub mask: Option<ThemeRef>,
    /// Presentation theme override: slides on this screen use this theme slide's look.
    pub theme: Option<ThemeRef>,
}

impl Default for LayerSet {
    fn default() -> Self {
        Self {
            props_messages: true,
            announcements: true,
            slide: true,
            media: true,
            video_input: true,
            mask: None,
            theme: None,
        }
    }
}

/// A "look": which layers each audience screen shows (Screens → Edit Looks…).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Look {
    pub id: u64,
    pub name: String,
    /// Per-screen layer settings; screens not listed show everything.
    pub screens: std::collections::BTreeMap<u64, LayerSet>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Default".into(),
            screens: Default::default(),
        }
    }
}

impl Look {
    pub fn layers(&self, screen: u64) -> LayerSet {
        self.screens.get(&screen).copied().unwrap_or_default()
    }
}

pub fn default_looks() -> Vec<Look> {
    let mut lyrics = Look {
        id: 2,
        name: "Lyrics only".into(),
        ..Default::default()
    };
    lyrics.screens.insert(
        2,
        LayerSet {
            media: false,
            video_input: false,
            props_messages: false,
            ..Default::default()
        },
    );
    vec![Look::default(), lyrics]
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            slide_trans: TransitionSetting { secs: 0.3, ..Default::default() },
            media_trans: TransitionSetting { secs: 1.0, ..Default::default() },
            transition_favorites: Vec::new(),
            transition_recents: Vec::new(),
            default_background: Background::Solid(Rgba::rgb(0, 0, 0)),
            verses_per_slide: 1,
            slide_thumb: 220.0,
            show_timer_on_audience: false,
            bible_selection: Vec::new(),
            bible_theme: None,
            bible_cite_version: true,
            screens: default_screens(),
            looks: default_looks(),
            live_look: 1,
            continuous_playlist: true,
            preview_screen: 1,
            ui_light: false,
            media_list_w: 170.0,
            media_list_hidden: false,
        }
    }
}

/// Song / presentation credits (Edit → Presentation → Copyright).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SongMeta {
    pub title: String,
    pub artist: String,
    pub author: String,
    pub publisher: String,
    pub ccli: String,
    pub year: String,
    pub display_copyright: bool,
}

impl SongMeta {
    /// One-line credit shown on the first slide when enabled.
    pub fn credit_line(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        let by: Vec<&str> = [self.author.as_str(), self.artist.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        if !by.is_empty() {
            parts.push(by.join(", "));
        }
        if !self.year.is_empty() || !self.publisher.is_empty() {
            parts.push(format!("© {} {}", self.year, self.publisher).trim().to_owned());
        }
        if !self.ccli.is_empty() {
            parts.push(format!("CCLI #{}", self.ccli));
        }
        parts.join(" · ")
    }
}

fn default_size() -> [u32; 2] {
    [1920, 1080]
}

/// The whole persisted document set.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Library {
    pub presentations: Vec<Presentation>,
    /// Themes (kind = Theme), grouped by `folder`.
    pub themes: Vec<Presentation>,
    pub playlists: Vec<Playlist>,
    pub props: Vec<Prop>,
    pub media: Vec<MediaItem>,
    pub media_playlists: Vec<MediaPlaylist>,
    pub audio: Vec<AudioItem>,
    pub timers: Vec<Timer>,
    pub messages: Vec<String>,
    pub settings: Settings,
    pub next_id: u64,
}

impl Library {
    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    pub fn presentation(&self, id: u64) -> Option<&Presentation> {
        self.presentations.iter().chain(self.themes.iter()).find(|p| p.id == id)
    }
    pub fn presentation_mut(&mut self, id: u64) -> Option<&mut Presentation> {
        self.presentations.iter_mut().chain(self.themes.iter_mut()).find(|p| p.id == id)
    }
    /// The theme slide a reference points at.
    pub fn theme_slide(&self, r: ThemeRef) -> Option<(&Presentation, &Slide)> {
        let t = self.themes.iter().find(|t| t.id == r.theme)?;
        let s = t.slides.iter().find(|s| s.id == r.slide)?;
        Some((t, s))
    }
    /// Styles of a theme slide's text boxes in order: its main text first, then each
    /// text element. A slide's n-th text box takes the n-th style.
    pub fn theme_text_styles(&self, r: ThemeRef) -> Vec<TextStyle> {
        let Some((t, s)) = self.theme_slide(r) else { return Vec::new() };
        let mut out = vec![s.style.clone().unwrap_or_else(|| t.style.clone())];
        out.extend(s.elements.iter().filter(|e| matches!(e.kind, ElementKind::Text)).map(|e| e.style.clone()));
        out
    }
    /// Text style + background of a theme slide.
    pub fn theme_look(&self, r: ThemeRef) -> Option<(TextStyle, Option<Background>)> {
        let (t, s) = self.theme_slide(r)?;
        Some((s.style.clone().unwrap_or_else(|| t.style.clone()), s.background.clone().or_else(|| t.background.clone())))
    }
    pub fn new_slide(&mut self, text: &str, group: &str) -> Slide {
        Slide {
            id: self.new_id(),
            text: text.to_owned(),
            group: group.to_owned(),
            group_color: group_color(group),
            notes: String::new(),
            footer: String::new(),
            parallel: Vec::new(),
            background: None,
            enabled: true,
            style: None,
            elements: Vec::new(),
            text_build: BuildPair::default(),
        }
    }
}

/// Conventional colours for song groups.
pub fn group_color(group: &str) -> Rgba {
    let g = group.to_lowercase();
    if g.starts_with("pre") {
        Rgba::rgb(230, 150, 40)
    } else if g.starts_with("verse") || g.starts_with("verso") || g.starts_with("estrofa") {
        Rgba::rgb(10, 110, 200)
    } else if g.starts_with("chorus") || g.starts_with("coro") || g.starts_with("estribillo") || g.starts_with("refrain") {
        Rgba::rgb(200, 16, 90)
    } else if g.starts_with("bridge") || g.starts_with("puente") {
        Rgba::rgb(150, 80, 200)
    } else if g.starts_with("pre") {
        Rgba::rgb(230, 150, 40)
    } else if g.starts_with("tag") || g.starts_with("ending") || g.starts_with("final") || g.starts_with("outro") {
        Rgba::rgb(60, 170, 110)
    } else if g.starts_with("intro") {
        Rgba::rgb(90, 160, 170)
    } else {
        Rgba::rgb(110, 110, 120)
    }
}

pub const GROUP_PRESETS: [&str; 9] = [
    "Verse 1",
    "Verse 2",
    "Verse 3",
    "Verse 4",
    "Chorus",
    "Pre-Chorus",
    "Bridge",
    "Tag",
    "Slide",
];

/// Bounded snapshot history for Undo/Redo.
pub struct History {
    undo: Vec<Library>,
    redo: Vec<Library>,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit,
        }
    }
    /// Record the state *before* a change.
    pub fn checkpoint(&mut self, before: &Library) {
        if self.undo.last() == Some(before) {
            return;
        }
        self.undo.push(before.clone());
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn undo(&mut self, current: &mut Library) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(current, prev));
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self, current: &mut Library) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(current, next));
                true
            }
            None => false,
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// Split "reflow" text (blank-line separated, optional `[Group]` headers) into slides.
pub fn parse_reflow(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut group = String::from("Slide");
    let mut buf: Vec<&str> = Vec::new();
    let flush = |buf: &mut Vec<&str>, group: &str, out: &mut Vec<(String, String)>| {
        if !buf.is_empty() {
            out.push((buf.join("\n"), group.to_owned()));
            buf.clear();
        }
    };
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
            flush(&mut buf, &group, &mut out);
            group = t[1..t.len() - 1].trim().to_owned();
        } else if t.is_empty() {
            flush(&mut buf, &group, &mut out);
        } else {
            buf.push(t);
        }
    }
    flush(&mut buf, &group, &mut out);
    out
}

pub fn to_reflow(p: &Presentation) -> String {
    let mut s = String::new();
    let mut last_group = String::new();
    for slide in &p.slides {
        if slide.group != last_group {
            s.push_str(&format!("[{}]\n", slide.group));
            last_group = slide.group.clone();
        }
        s.push_str(&slide.text);
        s.push_str("\n\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_headers_load_old_and_new_format() {
        let old: PlaylistItem = serde_json::from_str(r#"{"Header":"Worship"}"#).unwrap();
        assert_eq!(old, PlaylistItem::header("Worship"));
        let item = PlaylistItem::Header(PlaylistHeader { name: "Message".into(), color: Some(HeaderColor::Violet) });
        let json = serde_json::to_string(&item).unwrap();
        assert_eq!(serde_json::from_str::<PlaylistItem>(&json).unwrap(), item);
        let plain = serde_json::to_string(&PlaylistItem::header("Intro")).unwrap();
        assert_eq!(serde_json::from_str::<PlaylistItem>(&plain).unwrap(), PlaylistItem::header("Intro"));
    }

    #[test]
    fn arrangement_order() {
        let mut lib = Library::default();
        let mut p = Presentation { id: 1, ..Default::default() };
        for (t, g) in [("a", "Verse 1"), ("b", "Verse 1"), ("c", "Chorus"), ("d", "Bridge")] {
            p.slides.push(lib.new_slide(t, g));
        }
        assert_eq!(p.order(), vec![0, 1, 2, 3]);
        p.arrangements.push(Arrangement { id: 9, name: "Chorus Only".into(), groups: vec!["Chorus".into(), "Chorus".into()] });
        p.active_arrangement = Some(9);
        assert_eq!(p.order(), vec![2, 2]);
        assert_eq!(p.master_groups().len(), 3);
    }
    #[test]
    fn reflow_roundtrip() {
        let parsed = parse_reflow("[Verse 1]\na\nb\n\nc\n[Chorus]\nd");
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[1], ("c".into(), "Verse 1".into()));
        assert_eq!(parsed[2], ("d".into(), "Chorus".into()));
    }
}

/// Gives a slide's text elements (after its main text) the theme's secondary text
/// styles in order: the first text element gets `extra[0]`, the second `extra[1]`…
/// Text elements beyond the theme's count keep their own style.
pub fn apply_extra_text_styles(elements: &mut [Element], extra: &[TextStyle]) {
    for (el, st) in elements.iter_mut().filter(|e| matches!(e.kind, ElementKind::Text)).zip(extra) {
        el.style = st.clone();
    }
}

#[cfg(test)]
mod media_path_tests {
    use super::*;

    #[test]
    fn local_media_paths() {
        assert!(is_local_media_path(""));
        assert!(!is_local_media_path("http://host/v.mp4"));
        assert!(!is_local_media_path("file://host/share/a.png"));
        assert!(!is_local_media_path("relative/a.png"));
        #[cfg(windows)]
        {
            assert!(is_local_media_path(r"C:\Users\me\Pictures\a.png"));
            assert!(is_local_media_path("D:/media/v.mp4"));
            assert!(is_local_media_path(r"\\?\C:\media\a.png"));
            assert!(!is_local_media_path(r"\\host\share\a.png"));
            assert!(!is_local_media_path("//host/share/a.png"));
            assert!(!is_local_media_path(r"\\?\UNC\host\share\a.png"));
            assert!(!is_local_media_path(r"\\.\pipe\x"));
            assert!(!is_local_media_path("C:a.png"));
            assert!(!is_local_media_path(r"\a.png"));
        }
    }

    /// A library backup pointing media at a network share or web address loses
    /// those links; local ones and everything else stay.
    #[test]
    fn backup_drops_network_media() {
        let unc = || r"\\attacker.invalid\share\x.png".to_string();
        let local = if cfg!(windows) { r"C:\media\ok.png" } else { "/media/ok.png" };
        let mut lib = Library::default();
        let slide = |bg: Option<Background>, els: Vec<Element>| Slide {
            id: 1,
            text: String::new(),
            group: String::new(),
            group_color: Rgba::rgb(0, 0, 0),
            notes: String::new(),
            footer: String::new(),
            parallel: Vec::new(),
            background: bg,
            enabled: true,
            style: None,
            elements: els,
            text_build: BuildPair::default(),
        };
        let media_el = |s: MediaSource| Element { kind: ElementKind::Media { source: s }, ..Default::default() };
        lib.presentations.push(Presentation {
            background: Some(Background::Video { path: "http://attacker.invalid/v.mp4".into() }),
            slides: vec![
                slide(Some(Background::Image { path: unc() }), vec![media_el(MediaSource::Image(unc())), media_el(MediaSource::Image(local.into()))]),
                slide(Some(Background::Image { path: local.into() }), vec![media_el(MediaSource::Background(Background::Video { path: unc() }))]),
            ],
            ..Default::default()
        });
        lib.media.push(MediaItem { id: 7, name: "m".into(), background: Background::Image { path: unc() } });
        lib.audio.push(AudioItem { id: 8, name: "a".into(), path: unc() });
        lib.settings.default_background = Background::Image { path: unc() };

        let n = lib.drop_non_local_media();
        assert_eq!(n, 7);
        let p = &lib.presentations[0];
        assert_eq!(p.background, None);
        assert_eq!(p.slides[0].background, None);
        assert_eq!(p.slides[0].elements.len(), 1);
        assert_eq!(p.slides[1].background, Some(Background::Image { path: local.into() }));
        assert!(p.slides[1].elements.is_empty());
        assert_eq!(lib.media[0].id, 7);
        assert_eq!(lib.media[0].background, Background::NONE);
        assert!(lib.audio[0].path.is_empty());
        assert!(!matches!(lib.settings.default_background, Background::Image { .. }));
        assert_eq!(lib.drop_non_local_media(), 0);
    }
}
