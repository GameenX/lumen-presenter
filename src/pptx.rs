//! PowerPoint (.pptx) import.
//!
//! A .pptx is a zip of XML parts. This module reads, in slide order:
//! text boxes and placeholders (positions inherited from the layout/master
//! when the slide doesn't set them), preset shapes with fill and line,
//! pictures, group shapes, tables (as text), slide backgrounds (colour or
//! picture), theme colours and speaker notes.
//!
//! Two conversions are offered:
//! * [`to_presentation`] — every slide becomes a slide with positioned elements.
//! * [`to_text_presentation`] — one plain text slide per PowerPoint slide.
//!
//! Old binary `.ppt` files are handed to [`crate::ppt`]: converted to .pptx
//! with an installed PowerPoint/LibreOffice, or read natively (text only).

use crate::model::*;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PptxError {
    #[error("could not open file: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a PowerPoint (.pptx) file: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the file has no slides")]
    NoSlides,
}

// ---------------------------------------------------------------------------
// Tiny XML tree
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// Follow a path of child names.
    pub fn path(&self, names: &[&str]) -> Option<&Node> {
        let mut n = self;
        for name in names {
            n = n.child(name)?;
        }
        Some(n)
    }
    /// First descendant with this name (depth first).
    pub fn find(&self, name: &str) -> Option<&Node> {
        for c in &self.children {
            if c.name == name {
                return Some(c);
            }
            if let Some(f) = c.find(name) {
                return Some(f);
            }
        }
        None
    }
}

/// Parse XML into a tree of local names (namespace prefixes dropped; attribute
/// prefixes kept only for `r:` relationship ids, as `r:id` / `r:embed`).
pub fn parse_xml(xml: &str) -> Node {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node { name: "#root".into(), ..Default::default() }];
    let make = |e: &quick_xml::events::BytesStart| -> Node {
        let name = e.local_name().as_ref().to_owned();
        let attrs = e
            .attributes()
            .flatten()
            .map(|a| {
                let full = a.key.as_ref().to_owned();
                let local = a.key.local_name().as_ref().to_owned();
                let key = if full.starts_with("r:") { full } else { local };
                (key, a.unescape_value().map(|v| v.into_owned()).unwrap_or_default())
            })
            .collect();
        Node { name, attrs, ..Default::default() }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => stack.push(make(&e)),
            Ok(Event::Empty(e)) => {
                let n = make(&e);
                if let Some(top) = stack.last_mut() {
                    top.children.push(n);
                }
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    let n = stack.pop().unwrap_or_default();
                    if let Some(top) = stack.last_mut() {
                        top.children.push(n);
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t.xml10_content());
                }
            }
            Ok(Event::CData(t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t.into_inner());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(top) = stack.last_mut() {
                    let s = match r.resolve_char_ref() {
                        Ok(Some(c)) => c.to_string(),
                        _ => match r.xml10_content().as_ref() {
                            "lt" => "<".into(),
                            "gt" => ">".into(),
                            "amp" => "&".into(),
                            "quot" => "\"".into(),
                            "apos" => "'".into(),
                            _ => String::new(),
                        },
                    };
                    top.text.push_str(&s);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap_or_default();
        if let Some(top) = stack.last_mut() {
            top.children.push(n);
        }
    }
    stack.pop().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Parsed deck
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum ShapeType {
    /// Text box / placeholder / plain rectangle.
    Text,
    /// Preset geometry name (`ellipse`, `star5`, `rightArrow`…).
    Geom(String),
    /// Picture: path inside the zip.
    Picture(String),
}

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub size_pt: Option<f32>,
    pub color: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Debug, Clone)]
pub struct Para {
    pub text: String,
    pub align: Option<TextAlign>,
    pub run: Run,
}

#[derive(Debug, Clone)]
pub struct Shape {
    pub kind: ShapeType,
    /// EMU on the slide.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: f32,
    pub fill: Option<[u8; 4]>,
    pub line: Option<([u8; 3], f64)>,
    pub paragraphs: Vec<Para>,
    pub anchor: VAlign,
    /// Placeholder type ("title", "ctrTitle", "body", "subTitle"…), if any.
    pub placeholder: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct DeckSlide {
    pub shapes: Vec<Shape>,
    pub background: Option<[u8; 3]>,
    /// Background picture (zip path).
    pub background_image: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct Deck {
    pub width: f64,
    pub height: f64,
    pub slides: Vec<DeckSlide>,
    /// Zip paths of pictures with their bytes (only supported formats).
    pub media: HashMap<String, Vec<u8>>,
}

type Archive = zip::ZipArchive<std::io::Cursor<Vec<u8>>>;

fn read_part(zip: &mut Archive, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn read_bytes(zip: &mut Archive, name: &str) -> Option<Vec<u8>> {
    let mut f = zip.by_name(name).ok()?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// Relationship id → absolute zip path, for a part like `ppt/slides/slide1.xml`.
fn rels(zip: &mut Archive, part: &str) -> HashMap<String, String> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let rel_path = format!("{dir}/_rels/{file}.rels");
    let mut out = HashMap::new();
    if let Some(xml) = read_part(zip, &rel_path) {
        let root = parse_xml(&xml);
        if let Some(r) = root.child("Relationships") {
            for rel in r.children_named("Relationship") {
                if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                    if rel.attr("TargetMode") == Some("External") {
                        continue;
                    }
                    out.insert(id.to_owned(), resolve(dir, target));
                }
            }
        }
    }
    out
}

/// Resolve `../media/image1.png` against `ppt/slides`.
fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_owned();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Theme colours by scheme name (dk1, lt1, accent1… plus tx1/bg1 aliases).
fn theme_colors(zip: &mut Archive, master_part: &str) -> HashMap<String, [u8; 3]> {
    let mut out = HashMap::new();
    let master_rels = rels(zip, master_part);
    let theme_path = master_rels.values().find(|t| t.contains("theme/")).cloned().unwrap_or_else(|| "ppt/theme/theme1.xml".into());
    if let Some(xml) = read_part(zip, &theme_path) {
        let root = parse_xml(&xml);
        if let Some(scheme) = root.find("clrScheme") {
            for c in &scheme.children {
                let val = c.child("srgbClr").and_then(|s| s.attr("val")).or_else(|| c.child("sysClr").and_then(|s| s.attr("lastClr")));
                if let Some(rgb) = val.and_then(hex) {
                    out.insert(c.name.clone(), rgb);
                }
            }
        }
    }
    for (alias, base) in [("tx1", "dk1"), ("bg1", "lt1"), ("tx2", "dk2"), ("bg2", "lt2")] {
        if let Some(c) = out.get(base).copied() {
            out.insert(alias.into(), c);
        }
    }
    out
}

fn hex(s: &str) -> Option<[u8; 3]> {
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Colour of a fill-like node (`solidFill`, `bgPr/solidFill`…) with alpha.
fn color_of(node: &Node, theme: &HashMap<String, [u8; 3]>) -> Option<[u8; 4]> {
    let (rgb, mods) = if let Some(c) = node.child("srgbClr") {
        (hex(c.attr("val")?)?, c)
    } else if let Some(c) = node.child("schemeClr") {
        (theme.get(c.attr("val")?).copied().unwrap_or([0, 0, 0]), c)
    } else if let Some(c) = node.child("sysClr") {
        (hex(c.attr("lastClr").unwrap_or("000000"))?, c)
    } else if let Some(c) = node.child("prstClr") {
        let rgb = match c.attr("val")? {
            "white" => [255, 255, 255],
            "red" => [255, 0, 0],
            "green" => [0, 128, 0],
            "blue" => [0, 0, 255],
            "yellow" => [255, 255, 0],
            "gray" | "grey" => [128, 128, 128],
            _ => [0, 0, 0],
        };
        (rgb, c)
    } else {
        return None;
    };
    // lumMod / lumOff / alpha modifiers (approximate).
    let mut out = [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32];
    let pct = |n: &str| mods.child(n).and_then(|m| m.attr("val")).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100000.0);
    if let Some(m) = pct("lumMod") {
        out = out.map(|c| c * m);
    }
    if let Some(o) = pct("lumOff") {
        out = out.map(|c| c + 255.0 * o);
    }
    if let Some(t) = pct("tint") {
        out = out.map(|c| c + (255.0 - c) * (1.0 - t));
    }
    if let Some(s) = pct("shade") {
        out = out.map(|c| c * s);
    }
    let a = pct("alpha").unwrap_or(1.0);
    Some([out[0].clamp(0.0, 255.0) as u8, out[1].clamp(0.0, 255.0) as u8, out[2].clamp(0.0, 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8])
}

/// Affine map from a group's child space to slide space.
#[derive(Clone, Copy)]
struct Xf {
    sx: f64,
    sy: f64,
    tx: f64,
    ty: f64,
}

impl Xf {
    const ID: Xf = Xf { sx: 1.0, sy: 1.0, tx: 0.0, ty: 0.0 };
    fn apply(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
        (x * self.sx + self.tx, y * self.sy + self.ty, w * self.sx, h * self.sy)
    }
}

fn xfrm_of(sp_pr: Option<&Node>) -> Option<(f64, f64, f64, f64, f32)> {
    let x = sp_pr?.child("xfrm")?;
    let off = x.child("off")?;
    let ext = x.child("ext")?;
    let n = |node: &Node, a: &str| node.attr(a).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let rot = x.attr("rot").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 60000.0;
    Some((n(off, "x"), n(off, "y"), n(ext, "cx"), n(ext, "cy"), rot as f32))
}

/// Placeholder key: type (default "body") + idx.
fn ph_key(sp: &Node) -> Option<(String, String)> {
    let ph = sp.path(&["nvSpPr", "nvPr", "ph"]).or_else(|| sp.path(&["nvPicPr", "nvPr", "ph"]))?;
    Some((ph.attr("type").unwrap_or("body").to_owned(), ph.attr("idx").unwrap_or("").to_owned()))
}

/// Placeholder positions defined in a layout or master.
fn placeholder_frames(root: &Node) -> Vec<((String, String), (f64, f64, f64, f64))> {
    let mut out = Vec::new();
    if let Some(tree) = root.find("spTree") {
        for sp in tree.children_named("sp") {
            if let (Some(k), Some((x, y, w, h, _))) = (ph_key(sp), xfrm_of(sp.child("spPr"))) {
                out.push((k, (x, y, w, h)));
            }
        }
    }
    out
}

fn lookup_frame(frames: &[((String, String), (f64, f64, f64, f64))], key: &(String, String)) -> Option<(f64, f64, f64, f64)> {
    let norm = |t: &str| match t {
        "ctrTitle" => "title".to_owned(),
        "subTitle" => "body".to_owned(),
        o => o.to_owned(),
    };
    // Same idx first, then same type.
    frames
        .iter()
        .find(|(k, _)| !key.1.is_empty() && k.1 == key.1)
        .or_else(|| frames.iter().find(|(k, _)| k.0 == key.0))
        .or_else(|| frames.iter().find(|(k, _)| norm(&k.0) == norm(&key.0)))
        .map(|(_, f)| *f)
}

fn background_of(root: &Node, theme: &HashMap<String, [u8; 3]>) -> (Option<[u8; 3]>, Option<String>) {
    let Some(bg) = root.path(&["cSld", "bg"]) else { return (None, None) };
    if let Some(pr) = bg.child("bgPr") {
        if let Some(c) = pr.child("solidFill").and_then(|f| color_of(f, theme)) {
            return (Some([c[0], c[1], c[2]]), None);
        }
        if let Some(id) = pr.path(&["blipFill", "blip"]).and_then(|b| b.attr("r:embed")) {
            return (None, Some(id.to_owned()));
        }
        if let Some(g) = pr.child("gradFill") {
            // Use the first gradient stop as a flat colour.
            if let Some(c) = g.find("gs").and_then(|gs| color_of(gs, theme)) {
                return (Some([c[0], c[1], c[2]]), None);
            }
        }
    }
    if let Some(r) = bg.child("bgRef") {
        if let Some(c) = color_of(r, theme) {
            return (Some([c[0], c[1], c[2]]), None);
        }
    }
    (None, None)
}

/// Read a PowerPoint file (.pptx, or an old binary .ppt).
///
/// For a .ppt, `text_only` decides the order of the two routes: the text
/// import reads the file natively first (fast, no Office needed) and only
/// converts when that finds nothing; the full import converts first (keeps
/// layout and pictures) and falls back to the native text reader.
pub fn read_deck(path: &Path, text_only: bool) -> Result<Deck, PptxError> {
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(&crate::ppt::OLE_MAGIC) {
        let convert = || -> Option<Deck> {
            let pptx = crate::ppt::convert_to_pptx(path)?;
            let deck = read_pptx_bytes(std::fs::read(&pptx).ok()?).ok();
            if let Some(dir) = pptx.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
            deck
        };
        let has_text = |d: &Deck| d.slides.iter().any(|s| !slide_text(s).trim().is_empty());
        return if text_only {
            match crate::ppt::read_native(&bytes) {
                Ok(d) if has_text(&d) => Ok(d),
                native => convert().map(Ok).unwrap_or(native),
            }
        } else {
            convert().map(Ok).unwrap_or_else(|| crate::ppt::read_native(&bytes))
        };
    }
    read_pptx_bytes(bytes)
}

fn read_pptx_bytes(bytes: Vec<u8>) -> Result<Deck, PptxError> {
    let mut zip: Archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    let pres_xml = read_part(&mut zip, "ppt/presentation.xml").ok_or(PptxError::NoSlides)?;
    let pres = parse_xml(&pres_xml);
    let pnode = pres.child("presentation").cloned().unwrap_or_default();
    let (mut width, mut height) = (12192000.0, 6858000.0);
    if let Some(sz) = pnode.child("sldSz") {
        width = sz.attr("cx").and_then(|v| v.parse().ok()).unwrap_or(width);
        height = sz.attr("cy").and_then(|v| v.parse().ok()).unwrap_or(height);
    }
    let pres_rels = rels(&mut zip, "ppt/presentation.xml");
    let mut slide_parts: Vec<String> = pnode
        .child("sldIdLst")
        .map(|l| l.children_named("sldId").filter_map(|s| s.attr("r:id")).filter_map(|id| pres_rels.get(id).cloned()).collect())
        .unwrap_or_default();
    if slide_parts.is_empty() {
        // Fallback: slide1.xml, slide2.xml…
        let mut names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml")).collect();
        names.sort_by_key(|n| n.trim_start_matches("ppt/slides/slide").trim_end_matches(".xml").parse::<u32>().unwrap_or(0));
        slide_parts = names;
    }
    if slide_parts.is_empty() {
        return Err(PptxError::NoSlides);
    }
    let mut media = HashMap::new();
    let mut slides = Vec::new();
    for part in &slide_parts {
        let Some(xml) = read_part(&mut zip, part) else { continue };
        let root = parse_xml(&xml);
        let sld = root.child("sld").cloned().unwrap_or_default();
        let srels = rels(&mut zip, part);
        // Layout and master: inherited placeholder frames, background, theme.
        let layout_part = srels.values().find(|t| t.contains("slideLayouts/")).cloned();
        let (mut layout_frames, mut master_frames) = (Vec::new(), Vec::new());
        let (mut layout_bg, mut master_bg) = ((None, None), (None, None));
        let mut theme = HashMap::new();
        let (mut layout_rels, mut master_rels) = (HashMap::new(), HashMap::new());
        if let Some(lp) = &layout_part {
            if let Some(lx) = read_part(&mut zip, lp) {
                let l = parse_xml(&lx);
                let lnode = l.child("sldLayout").cloned().unwrap_or_default();
                layout_frames = placeholder_frames(&lnode);
                layout_rels = rels(&mut zip, lp);
                if let Some(mp) = layout_rels.values().find(|t| t.contains("slideMasters/")).cloned() {
                    theme = theme_colors(&mut zip, &mp);
                    master_rels = rels(&mut zip, &mp);
                    if let Some(mx) = read_part(&mut zip, &mp) {
                        let m = parse_xml(&mx);
                        let mnode = m.child("sldMaster").cloned().unwrap_or_default();
                        master_frames = placeholder_frames(&mnode);
                        master_bg = background_of(&mnode, &theme);
                    }
                }
                layout_bg = background_of(&lnode, &theme);
            }
        }
        // Background: slide → layout → master (picture ids resolve in their own part).
        let slide_bg = background_of(&sld, &theme);
        let (background, background_image) = if slide_bg.0.is_some() || slide_bg.1.is_some() {
            (slide_bg.0, slide_bg.1.and_then(|id| srels.get(&id).cloned()))
        } else if layout_bg.0.is_some() || layout_bg.1.is_some() {
            (layout_bg.0, layout_bg.1.and_then(|id| layout_rels.get(&id).cloned()))
        } else {
            (master_bg.0, master_bg.1.and_then(|id| master_rels.get(&id).cloned()))
        };
        if let Some(img) = &background_image {
            load_media(&mut zip, img, &mut media);
        }
        let mut shapes = Vec::new();
        if let Some(tree) = sld.find("spTree") {
            collect_shapes(tree, Xf::ID, &theme, &srels, &layout_frames, &master_frames, &mut shapes);
        }
        for s in &shapes {
            if let ShapeType::Picture(p) = &s.kind {
                load_media(&mut zip, p, &mut media);
            }
        }
        // Speaker notes.
        let mut notes = String::new();
        if let Some(np) = srels.values().find(|t| t.contains("notesSlides/")).cloned() {
            if let Some(nx) = read_part(&mut zip, &np) {
                let n = parse_xml(&nx);
                if let Some(tree) = n.find("spTree") {
                    for sp in tree.children_named("sp") {
                        if ph_key(sp).is_some_and(|k| k.0 == "body") {
                            notes = paragraphs(sp, &theme).iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("\n").trim().to_owned();
                        }
                    }
                }
            }
        }
        slides.push(DeckSlide { shapes, background, background_image, notes });
    }
    if slides.is_empty() {
        return Err(PptxError::NoSlides);
    }
    Ok(Deck { width, height, slides, media })
}

fn load_media(zip: &mut Archive, path: &str, media: &mut HashMap<String, Vec<u8>>) {
    if media.contains_key(path) || !is_supported_image(path) {
        return;
    }
    if let Some(b) = read_bytes(zip, path) {
        media.insert(path.to_owned(), b);
    }
}

fn is_supported_image(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    ["png", "jpg", "jpeg", "gif", "bmp", "webp"].contains(&ext.as_str())
}

#[allow(clippy::too_many_arguments)]
fn collect_shapes(
    tree: &Node,
    xf: Xf,
    theme: &HashMap<String, [u8; 3]>,
    srels: &HashMap<String, String>,
    layout_frames: &[((String, String), (f64, f64, f64, f64))],
    master_frames: &[((String, String), (f64, f64, f64, f64))],
    out: &mut Vec<Shape>,
) {
    for node in &tree.children {
        match node.name.as_str() {
            "sp" => {
                let sp_pr = node.child("spPr");
                let key = ph_key(node);
                let frame = xfrm_of(sp_pr).or_else(|| {
                    let k = key.as_ref()?;
                    lookup_frame(layout_frames, k).or_else(|| lookup_frame(master_frames, k)).map(|(x, y, w, h)| (x, y, w, h, 0.0))
                });
                let Some((x, y, w, h, rot)) = frame else { continue };
                let (x, y, w, h) = xf.apply(x, y, w, h);
                let geom = sp_pr.and_then(|p| p.child("prstGeom")).and_then(|g| g.attr("prst")).unwrap_or("rect").to_owned();
                let fill = sp_pr.and_then(|p| p.child("solidFill")).and_then(|f| color_of(f, theme));
                let line = sp_pr
                    .and_then(|p| p.child("ln"))
                    .filter(|ln| ln.child("noFill").is_none())
                    .and_then(|ln| {
                        let c = ln.child("solidFill").and_then(|f| color_of(f, theme))?;
                        let w = ln.attr("w").and_then(|v| v.parse::<f64>().ok()).unwrap_or(12700.0);
                        Some(([c[0], c[1], c[2]], w))
                    });
                let paras = paragraphs(node, theme);
                let has_text = paras.iter().any(|p| !p.text.trim().is_empty());
                let is_textbox = node.path(&["nvSpPr", "cNvSpPr"]).and_then(|c| c.attr("txBox")) == Some("1");
                let kind = if is_textbox || geom == "rect" { ShapeType::Text } else { ShapeType::Geom(geom) };
                if kind == ShapeType::Text && !has_text && fill.is_none() && line.is_none() {
                    continue; // empty placeholder
                }
                let anchor = match node.path(&["txBody", "bodyPr"]).and_then(|b| b.attr("anchor")) {
                    Some("ctr") => VAlign::Center,
                    Some("b") => VAlign::Bottom,
                    Some(_) => VAlign::Top,
                    None if key.as_ref().is_some_and(|k| k.0.contains("itle")) => VAlign::Center,
                    None => VAlign::Top,
                };
                let name = node.path(&["nvSpPr", "cNvPr"]).and_then(|c| c.attr("name")).unwrap_or("Shape").to_owned();
                out.push(Shape { kind, x, y, w, h, rotation: rot, fill, line, paragraphs: paras, anchor, placeholder: key.map(|k| k.0), name });
            }
            "pic" => {
                let Some((x, y, w, h, rot)) = xfrm_of(node.child("spPr")) else { continue };
                let (x, y, w, h) = xf.apply(x, y, w, h);
                let Some(target) = node.path(&["blipFill", "blip"]).and_then(|b| b.attr("r:embed")).and_then(|id| srels.get(id)) else { continue };
                if !is_supported_image(target) {
                    continue;
                }
                let name = node.path(&["nvPicPr", "cNvPr"]).and_then(|c| c.attr("name")).unwrap_or("Picture").to_owned();
                out.push(Shape {
                    kind: ShapeType::Picture(target.clone()),
                    x,
                    y,
                    w,
                    h,
                    rotation: rot,
                    fill: None,
                    line: None,
                    paragraphs: Vec::new(),
                    anchor: VAlign::Top,
                    placeholder: None,
                    name,
                });
            }
            "grpSp" => {
                // Child coordinates are mapped from chOff/chExt into off/ext.
                let gx = node.path(&["grpSpPr", "xfrm"]);
                let inner = match gx {
                    Some(g) => {
                        let n = |child: &str, a: &str| g.child(child).and_then(|c| c.attr(a)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                        let (ox, oy, ex, ey) = (n("off", "x"), n("off", "y"), n("ext", "cx"), n("ext", "cy"));
                        let (cox, coy, cex, cey) = (n("chOff", "x"), n("chOff", "y"), n("chExt", "cx"), n("chExt", "cy"));
                        let sx = if cex > 0.0 { ex / cex } else { 1.0 };
                        let sy = if cey > 0.0 { ey / cey } else { 1.0 };
                        let local = Xf { sx, sy, tx: ox - cox * sx, ty: oy - coy * sy };
                        Xf { sx: local.sx * xf.sx, sy: local.sy * xf.sy, tx: local.tx * xf.sx + xf.tx, ty: local.ty * xf.sy + xf.ty }
                    }
                    None => xf,
                };
                collect_shapes(node, inner, theme, srels, layout_frames, master_frames, out);
            }
            "graphicFrame" => {
                // Tables become a text box with one line per row.
                let Some(tbl) = node.find("tbl") else { continue };
                let n = |child: &str, a: &str| node.path(&["xfrm", child]).and_then(|c| c.attr(a)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let (x, y, w, h) = xf.apply(n("off", "x"), n("off", "y"), n("ext", "cx"), n("ext", "cy"));
                let rows: Vec<String> = tbl
                    .children_named("tr")
                    .map(|tr| tr.children_named("tc").map(|tc| paragraphs(tc, theme).iter().map(|p| p.text.clone()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("   "))
                    .collect();
                let paras = rows.into_iter().map(|t| Para { text: t, align: Some(TextAlign::Left), run: Run { size_pt: Some(18.0), ..Default::default() } }).collect();
                out.push(Shape {
                    kind: ShapeType::Text,
                    x,
                    y,
                    w,
                    h,
                    rotation: 0.0,
                    fill: None,
                    line: None,
                    paragraphs: paras,
                    anchor: VAlign::Top,
                    placeholder: None,
                    name: "Table".into(),
                });
            }
            _ => {}
        }
    }
}

/// Paragraphs of a shape's (or table cell's) text body.
fn paragraphs(node: &Node, theme: &HashMap<String, [u8; 3]>) -> Vec<Para> {
    let Some(body) = node.child("txBody") else { return Vec::new() };
    let mut out = Vec::new();
    for p in body.children_named("p") {
        let mut text = String::new();
        let mut first_run: Option<Run> = None;
        for c in &p.children {
            match c.name.as_str() {
                "r" | "fld" => {
                    let t = c.child("t").map(|t| t.text.as_str()).unwrap_or("");
                    text.push_str(t);
                    if first_run.is_none() && !t.trim().is_empty() {
                        first_run = Some(run_props(c.child("rPr"), theme));
                    }
                }
                "br" => text.push('\n'),
                _ => {}
            }
        }
        let run = first_run.unwrap_or_else(|| run_props(p.child("endParaRPr"), theme));
        let align = p.child("pPr").and_then(|pp| pp.attr("algn")).map(|a| match a {
            "ctr" => TextAlign::Center,
            "r" => TextAlign::Right,
            _ => TextAlign::Left,
        });
        out.push(Para { text, align, run });
    }
    out
}

fn run_props(rpr: Option<&Node>, theme: &HashMap<String, [u8; 3]>) -> Run {
    let Some(r) = rpr else { return Run::default() };
    Run {
        size_pt: r.attr("sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0),
        color: r.child("solidFill").and_then(|f| color_of(f, theme)).map(|c| [c[0], c[1], c[2]]),
        bold: r.attr("b") == Some("1"),
        italic: r.attr("i") == Some("1"),
        underline: r.attr("u").is_some_and(|u| u != "none"),
    }
}

// ---------------------------------------------------------------------------
// Conversion to the app's model
// ---------------------------------------------------------------------------

/// Plain text of a slide: title placeholders first, then the rest top-to-bottom.
pub fn slide_text(s: &DeckSlide) -> String {
    let mut shapes: Vec<&Shape> = s.shapes.iter().filter(|sh| sh.paragraphs.iter().any(|p| !p.text.trim().is_empty())).collect();
    shapes.sort_by(|a, b| {
        let ta = a.placeholder.as_deref().is_some_and(|p| p.contains("itle"));
        let tb = b.placeholder.as_deref().is_some_and(|p| p.contains("itle"));
        tb.cmp(&ta).then(a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal)).then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
    });
    shapes
        .iter()
        .map(|sh| sh.paragraphs.iter().map(|p| p.text.trim_end()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n"))
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where imported pictures are copied (next to the library).
pub fn media_dir(deck_name: &str) -> PathBuf {
    let safe: String = deck_name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let base = crate::store::default_db_path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
    base.join("imported").join(format!("{safe}-{stamp}"))
}

fn rgba(c: [u8; 3]) -> Rgba {
    Rgba::rgb(c[0], c[1], c[2])
}

fn shape_kind(prst: &str) -> (ShapeKind, u8) {
    match prst {
        "roundRect" | "snipRoundRect" | "round2SameRect" => (ShapeKind::RoundedRect, 5),
        "ellipse" | "donut" | "pie" | "chord" => (ShapeKind::Ellipse, 5),
        "triangle" => (ShapeKind::Triangle, 5),
        "rtTriangle" => (ShapeKind::RightTriangle, 5),
        "diamond" => (ShapeKind::Rhombus, 5),
        "pentagon" | "homePlate" => (ShapeKind::Polygon, 5),
        "hexagon" => (ShapeKind::Polygon, 6),
        "heptagon" => (ShapeKind::Polygon, 7),
        "octagon" => (ShapeKind::Polygon, 8),
        "decagon" => (ShapeKind::Polygon, 10),
        "dodecagon" => (ShapeKind::Polygon, 12),
        "star4" => (ShapeKind::Star, 4),
        "star5" => (ShapeKind::Star, 5),
        "star6" => (ShapeKind::Star, 6),
        "star7" => (ShapeKind::Star, 7),
        "star8" | "star10" | "star12" | "star16" | "star24" | "star32" => (ShapeKind::Star, 8),
        "rightArrow" | "leftArrow" | "notchedRightArrow" | "stripedRightArrow" => (ShapeKind::Arrow, 5),
        "leftRightArrow" | "upDownArrow" => (ShapeKind::DoubleArrow, 5),
        _ => (ShapeKind::Rectangle, 5),
    }
}

/// Full import: positioned elements. `files` maps zip media paths to saved files.
/// Ids are left at 0; the caller assigns them.
pub fn to_presentation(name: &str, deck: &Deck, files: &HashMap<String, PathBuf>) -> Presentation {
    let (w, h) = (deck.width.max(1.0), deck.height.max(1.0));
    // 1 pt on the slide → px on the 1080-high canvas.
    let pt_px = 12700.0 / h * 1080.0;
    let mut slides = Vec::new();
    for (n, ds) in deck.slides.iter().enumerate() {
        let mut els: Vec<Element> = Vec::new();
        for sh in &ds.shapes {
            let box_rect = [(sh.x / w) as f32, (sh.y / h) as f32, (sh.w / w) as f32, (sh.h / h) as f32];
            let first = sh.paragraphs.iter().find(|p| !p.text.trim().is_empty()).cloned();
            let run = first.as_ref().map(|p| p.run.clone()).unwrap_or_default();
            let default_pt = match sh.placeholder.as_deref() {
                Some(p) if p.contains("itle") => 40.0,
                Some(_) => 24.0,
                None => 18.0,
            };
            let mut style = TextStyle {
                box_rect,
                size: (run.size_pt.unwrap_or(default_pt) as f64 * pt_px) as f32,
                // No colour given: black or white, whichever reads on what's behind the text.
                color: run.color.map(rgba).unwrap_or_else(|| {
                    let behind = sh.fill.map(|f| [f[0], f[1], f[2]]).or(ds.background).unwrap_or([255, 255, 255]);
                    let lum = 0.299 * behind[0] as f32 + 0.587 * behind[1] as f32 + 0.114 * behind[2] as f32;
                    if lum < 128.0 { Rgba::rgb(255, 255, 255) } else { Rgba::rgb(0, 0, 0) }
                }),
                shadow: false,
                align: first.as_ref().and_then(|p| p.align).unwrap_or(if sh.placeholder.as_deref().is_some_and(|p| p.contains("itle")) { TextAlign::Center } else { TextAlign::Left }),
                valign: sh.anchor,
                font: if run.bold { FontFace::Bold } else { FontFace::Regular },
                italic: run.italic,
                underline: run.underline,
                rotation: sh.rotation,
                box_fill: sh.fill.map(Rgba),
                box_stroke: sh.line.map(|(c, wd)| (rgba(c), (wd / 12700.0 * pt_px) as f32)),
                padding: 0.007,
                ..TextStyle::default()
            };
            let text = sh.paragraphs.iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("\n").trim_end().to_owned();
            let kind = match &sh.kind {
                ShapeType::Text => ElementKind::Text,
                ShapeType::Geom(g) => {
                    let (shape, sides) = shape_kind(g);
                    ElementKind::Shape { shape, sides }
                }
                ShapeType::Picture(p) => match files.get(p) {
                    Some(f) => {
                        style.padding = 0.0;
                        ElementKind::Media { source: MediaSource::Image(f.display().to_string()) }
                    }
                    None => continue,
                },
            };
            els.push(Element { id: 0, name: sh.name.clone(), kind, text, style, build: BuildPair::default() });
        }
        if let Some(f) = ds.background_image.as_ref().and_then(|p| files.get(p)) {
            els.insert(
                0,
                Element {
                    name: "Background picture".into(),
                    kind: ElementKind::Media { source: MediaSource::Image(f.display().to_string()) },
                    style: TextStyle { box_rect: [0.0, 0.0, 1.0, 1.0], shadow: false, ..TextStyle::default() },
                    ..Default::default()
                },
            );
        }
        // PowerPoint lists back-to-front; elements are front-first.
        els.reverse();
        let bg = ds.background.map(rgba).unwrap_or(Rgba::rgb(255, 255, 255));
        slides.push(Slide {
            id: 0,
            text: String::new(),
            group: format!("Slide {}", n + 1),
            group_color: Rgba::rgb(110, 110, 120),
            notes: ds.notes.clone(),
            footer: String::new(),
            parallel: Vec::new(),
            background: Some(Background::Solid(bg)),
            enabled: true,
            style: None,
            elements: els,
            text_build: BuildPair::default(),
        });
    }
    let width_px = (1080.0 * w / h).round() as u32;
    Presentation {
        name: name.to_owned(),
        kind: PresentationKind::Presentation,
        background: None,
        slides,
        size: [width_px.max(1), 1080],
        ..Default::default()
    }
}

/// Text-only import: one slide per PowerPoint slide with its text.
pub fn to_text_presentation(name: &str, deck: &Deck) -> Presentation {
    let slides = deck
        .slides
        .iter()
        .map(|ds| (slide_text(ds), ds.notes.clone()))
        .filter(|(t, _)| !t.trim().is_empty())
        .map(|(text, notes)| Slide {
            id: 0,
            text,
            group: "Slide".into(),
            group_color: group_color("Slide"),
            notes,
            footer: String::new(),
            parallel: Vec::new(),
            background: None,
            enabled: true,
            style: None,
            elements: Vec::new(),
            text_build: BuildPair::default(),
        })
        .collect();
    Presentation { name: name.to_owned(), kind: PresentationKind::Presentation, style: TextStyle { size: 72.0, ..TextStyle::default() }, slides, ..Default::default() }
}

/// A file name for the `n`-th picture that is always a single plain name inside
/// the import folder. The zip path comes from the document, so it is never used
/// as a path: only letters, digits, '-' and '_' of its last part are kept (any
/// '/', '\\', ':', '..' or drive/UNC prefix is dropped), the number keeps names
/// unique, and the extension must be one we read.
fn media_file_name(n: usize, zip_path: &str) -> String {
    let last = zip_path.rsplit(['/', '\\']).next().unwrap_or("");
    let (stem, ext) = last.rsplit_once('.').unwrap_or((last, ""));
    let ext = ext.to_ascii_lowercase();
    let ext = if ["png", "jpg", "jpeg", "gif", "bmp", "webp"].contains(&ext.as_str()) { ext } else { "png".into() };
    let safe: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    let safe = if safe.is_empty() { "image".to_owned() } else { safe };
    format!("{n:03}-{safe}.{ext}")
}

/// Save the deck's pictures to `dir`; returns zip path → saved file.
/// Every file lands directly inside `dir`, whatever names the deck uses.
pub fn save_media(deck: &Deck, dir: &Path) -> std::io::Result<HashMap<String, PathBuf>> {
    let mut out = HashMap::new();
    if deck.media.is_empty() {
        return Ok(out);
    }
    std::fs::create_dir_all(dir)?;
    // Sorted so the numbering is the same on every import of the same deck.
    let mut entries: Vec<(&String, &Vec<u8>)> = deck.media.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (n, (zip_path, bytes)) in entries.into_iter().enumerate() {
        let dest = dir.join(media_file_name(n + 1, zip_path));
        if dest.parent() != Some(dir) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "picture name leaves the import folder"));
        }
        std::fs::write(&dest, bytes)?;
        out.insert(zip_path.clone(), dest);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn sample_pptx() -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let mut add = |name: &str, body: &str| {
                z.start_file(name, opt).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            };
            add("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#);
            add("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId2" Target="slides/slide1.xml"/><Relationship Id="rId3" Target="slides/slide2.xml"/></Relationships>"#);
            add("ppt/slides/slide1.xml", r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="102030"/></a:solidFill></p:bgPr></p:bg><p:spTree>
                <p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="609600" y="304800"/><a:ext cx="10972800" cy="1143000"/></a:xfrm></p:spPr>
                  <p:txBody><a:bodyPr anchor="ctr"/><a:p><a:pPr algn="ctr"/><a:r><a:rPr sz="4400" b="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>Welcome &amp; hello</a:t></a:r></a:p></p:txBody></p:sp>
                <p:sp><p:nvSpPr><p:cNvPr id="3" name="Star"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="2700000"><a:off x="0" y="0"/><a:ext cx="1000000" cy="1000000"/></a:xfrm><a:prstGeom prst="star5"/><a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill></p:spPr></p:sp>
              </p:spTree></p:cSld></p:sld>"#);
            add("ppt/slides/slide2.xml", r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="2" name="Text"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="3429000"/><a:ext cx="6096000" cy="1000000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Line one</a:t></a:r><a:br/><a:r><a:t>Line two</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#);
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn reads_deck() {
        let dir = std::env::temp_dir().join("lumen_pptx_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.pptx");
        std::fs::write(&path, sample_pptx()).unwrap();
        let deck = read_deck(&path, false).unwrap();
        assert_eq!(deck.slides.len(), 2);
        assert_eq!(deck.slides[0].background, Some([0x10, 0x20, 0x30]));
        assert_eq!(deck.slides[0].shapes.len(), 2);
        assert_eq!(slide_text(&deck.slides[0]), "Welcome & hello");
        assert_eq!(slide_text(&deck.slides[1]), "Line one\nLine two");
        let p = to_presentation("t", &deck, &HashMap::new());
        let title = p.slides[0].elements.iter().find(|e| e.name == "Title 1").unwrap();
        assert_eq!(title.style.font, FontFace::Bold);
        assert!((title.style.box_rect[0] - 0.05).abs() < 0.001);
        assert!(p.slides[0].elements.iter().any(|e| matches!(e.kind, ElementKind::Shape { shape: ShapeKind::Star, .. })));
        let t = to_text_presentation("t", &deck);
        assert_eq!(t.slides.len(), 2);
        assert_eq!(t.slides[1].text, "Line one\nLine two");
    }

    #[test]
    fn media_names_stay_plain() {
        assert_eq!(media_file_name(1, "ppt/media/image1.png"), "001-image1.png");
        assert_eq!(media_file_name(2, "ppt/media/..\\..\\escape.png"), "002-escape.png");
        assert_eq!(media_file_name(3, "C:\\Users\\x\\Pictures\\a.JPG"), "003-a.jpg");
        assert_eq!(media_file_name(4, "\\\\host\\share\\b.gif"), "004-b.gif");
        assert_eq!(media_file_name(5, "ppt/media/x.png:stream.png"), "005-xpngstream.png");
        assert_eq!(media_file_name(6, "ppt/media/..png"), "006-image.png");
        assert_eq!(media_file_name(7, "ppt/media/evil.exe"), "007-evil.png");
    }

    /// A deck whose picture is named `..\..\escape.png` (and other escaping names)
    /// must still save every picture inside the import folder.
    #[test]
    fn save_media_stays_in_folder() {
        let root = std::env::temp_dir().join(format!("lumen_pptx_escape_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("a").join("b");

        // Full route: rels target and zip entry name with backslashes.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let mut add = |name: &str, body: &[u8]| {
                z.start_file(name, opt).unwrap();
                z.write_all(body).unwrap();
            };
            add("ppt/presentation.xml", br#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#);
            add("ppt/_rels/presentation.xml.rels", br#"<Relationships><Relationship Id="rId2" Target="slides/slide1.xml"/></Relationships>"#);
            add("ppt/slides/slide1.xml", br#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="r"><p:cSld><p:spTree><p:pic><p:nvPicPr><p:cNvPr id="2" name="Pic"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId9"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm></p:spPr></p:pic></p:spTree></p:cSld></p:sld>"#);
            add("ppt/slides/_rels/slide1.xml.rels", br#"<Relationships><Relationship Id="rId9" Target="../media/..\..\escape.png"/></Relationships>"#);
            add("ppt/media/..\\..\\escape.png", b"\x89PNG");
            z.finish().unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("t.pptx");
        std::fs::write(&path, buf.into_inner()).unwrap();
        let mut deck = read_deck(&path, false).unwrap();
        assert!(deck.media.contains_key("ppt/media/..\\..\\escape.png"), "fixture should reach save_media: {:?}", deck.media.keys());

        // Direct route: drive-absolute and UNC names too (never touched: only the name is used).
        deck.media.insert("C:\\Windows\\Temp\\lumen_abs.png".into(), b"x".to_vec());
        deck.media.insert("\\\\127.0.0.1\\share\\lumen_unc.png".into(), b"x".to_vec());

        let saved = save_media(&deck, &dir).unwrap();
        assert_eq!(saved.len(), 3);
        for p in saved.values() {
            assert_eq!(p.parent(), Some(dir.as_path()), "{} escaped the import folder", p.display());
            assert!(p.is_file());
        }
        assert!(!root.join("escape.png").exists());
        assert!(!root.join("a").join("escape.png").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
