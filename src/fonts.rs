//! Installed system fonts: a catalog of every family/style on the computer,
//! scanned on a background thread (with a small cache so later starts are
//! quick), and an egui font provider that loads a font file only when text
//! actually uses it.

use eframe::egui;
use egui::epaint::text::{FontInsert, FontProvider};
use serde::{Deserialize, Serialize};
use skrifa::{string::StringId, MetadataProvider};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Face {
    pub family: String,
    pub style: String,
    pub weight: f32,
    pub italic: bool,
    pub path: PathBuf,
    pub index: u32,
    /// Size of the font file in bytes.
    #[serde(default)]
    pub file_len: u64,
    /// PostScript name (e.g. "Gotham-Black"), as other programs store it.
    #[serde(default)]
    pub postscript: String,
    /// Full name (e.g. "Gotham Black").
    #[serde(default)]
    pub full_name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Family {
    pub name: String,
    /// Sorted: upright before italic, light to heavy.
    pub faces: Vec<Face>,
}

impl Family {
    /// The face shown for the family as a whole (Regular when there is one).
    pub fn default_face(&self) -> &Face {
        self.faces
            .iter()
            .find(|f| !f.italic && matches!(f.style.to_lowercase().as_str(), "regular" | "normal" | "book" | "roman"))
            .or_else(|| self.faces.iter().filter(|f| !f.italic).min_by(|a, b| (a.weight - 400.0).abs().total_cmp(&(b.weight - 400.0).abs())))
            .unwrap_or(&self.faces[0])
    }
    pub fn face(&self, style: &str) -> Option<&Face> {
        self.faces.iter().find(|f| f.style.eq_ignore_ascii_case(style))
    }
    /// Closest face with the given boldness/italic.
    pub fn nearest(&self, weight: f32, italic: bool) -> Option<&Face> {
        self.faces.iter().filter(|f| f.italic == italic).min_by(|a, b| (a.weight - weight).abs().total_cmp(&(b.weight - weight).abs()))
    }
}

#[derive(Default)]
pub struct Catalog {
    pub families: Vec<Family>,
    index: HashMap<String, usize>,
    /// Other names of a face (PostScript, full name, squashed family+style) → (family, face).
    aliases: HashMap<String, (usize, usize)>,
}

/// Lowercase without spaces, hyphens or underscores: "Gotham-Black" → "gothamblack".
fn squash(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect()
}

impl Catalog {
    pub fn family(&self, name: &str) -> Option<&Family> {
        self.index.get(&name.to_lowercase()).map(|&i| &self.families[i])
    }
    pub fn face(&self, family: &str, style: &str) -> Option<&Face> {
        match self.family(family) {
            Some(fam) => fam.face(style).or_else(|| Some(fam.default_face())),
            // A name written by another program ("Gotham-Black", "Gotham Black Italic"…).
            None => self.lookup(family),
        }
    }

    /// Find a face by any of its names.
    pub fn lookup(&self, name: &str) -> Option<&Face> {
        if let Some(f) = self.family(name) {
            return Some(f.default_face());
        }
        let key = squash(name);
        if let Some(&(fi, xi)) = self.aliases.get(&key) {
            return Some(&self.families[fi].faces[xi]);
        }
        // "Family-Style" where the style part is spelled differently ("Gotham-BoldItalic").
        let (fam, style) = name.rsplit_once(['-', ' '])?;
        let fam = self.family(fam).or_else(|| self.aliases.get(&squash(fam)).map(|&(fi, _)| &self.families[fi]))?;
        let want = squash(style);
        fam.faces.iter().find(|f| squash(&f.style) == want).or_else(|| Some(fam.default_face()))
    }

    /// Installed (family, style) for a font name from another program, honouring bold/italic flags.
    pub fn resolve(&self, name: &str, bold: bool, italic: bool) -> Option<(String, String)> {
        let face = self.lookup(name)?;
        let fam = self.family(&face.family)?;
        let mut pick = face;
        if (bold && face.weight < 600.0) || (italic && !face.italic) {
            let w = if bold { face.weight.max(700.0) } else { face.weight };
            if let Some(f) = fam.nearest(w, italic || face.italic) {
                pick = f;
            }
        }
        Some((pick.family.clone(), pick.style.clone()))
    }
}

static CATALOG: OnceLock<RwLock<Option<Arc<Catalog>>>> = OnceLock::new();

fn slot() -> &'static RwLock<Option<Arc<Catalog>>> {
    CATALOG.get_or_init(|| RwLock::new(None))
}

/// The installed fonts, once the background scan has finished.
pub fn catalog() -> Option<Arc<Catalog>> {
    slot().read().ok()?.clone()
}

const PREFIX: &str = "sysfont\u{1}";

/// The egui family for an installed face (None until scanned / when missing).
pub fn egui_family(family: &str, style: &str) -> Option<egui::FontFamily> {
    if family.is_empty() {
        return None;
    }
    let cat = catalog()?;
    let face = cat.face(family, style)?;
    Some(egui::FontFamily::Name(format!("{PREFIX}{}\u{1}{}", face.path.display(), face.index).into()))
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if cfg!(windows) {
        v.push(env("WINDIR").unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("Fonts"));
        if let Some(l) = env("LOCALAPPDATA") {
            v.push(l.join(r"Microsoft\Windows\Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        v.push("/System/Library/Fonts".into());
        v.push("/Library/Fonts".into());
        if let Some(h) = env("HOME") {
            v.push(h.join("Library/Fonts"));
        }
    } else {
        v.push("/usr/share/fonts".into());
        v.push("/usr/local/share/fonts".into());
        if let Some(h) = env("HOME") {
            v.push(h.join(".local/share/fonts"));
            v.push(h.join(".fonts"));
        }
    }
    v
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out, depth + 1);
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc")) {
            out.push(p);
        }
    }
}

fn name_of(font: &skrifa::FontRef, id: StringId) -> Option<String> {
    let s = font.localized_strings(id).english_or_first()?.to_string();
    let s = s.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

/// Every face in one font file.
pub fn faces_in(path: &Path, data: &[u8]) -> Vec<Face> {
    let Ok(file) = skrifa::raw::FileRef::new(data) else { return Vec::new() };
    let mut out = Vec::new();
    for (index, font) in file.fonts().enumerate() {
        let Ok(font) = font else { continue };
        // Only fonts egui can draw: outline glyphs and a character map.
        if font.charmap().mappings().next().is_none() {
            continue;
        }
        let Some(family) = name_of(&font, StringId::FAMILY_NAME) else { continue };
        if family.starts_with('.') || family.starts_with('@') {
            continue; // hidden system / vertical fonts
        }
        let style = name_of(&font, StringId::SUBFAMILY_NAME).unwrap_or_else(|| "Regular".into());
        let postscript = name_of(&font, StringId::POSTSCRIPT_NAME).unwrap_or_default();
        let full_name = name_of(&font, StringId::FULL_NAME).unwrap_or_default();
        let attrs = font.attributes();
        let italic = !matches!(attrs.style, skrifa::attribute::Style::Normal) || style.to_lowercase().contains("italic") || style.to_lowercase().contains("oblique");
        out.push(Face { family, style, weight: attrs.weight.value(), italic, path: path.to_owned(), index: index as u32, file_len: data.len() as u64, postscript, full_name });
    }
    out
}

/// Bump when `Face` gains fields so old caches are re-read.
const CACHE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize, Default)]
struct CacheFile {
    #[serde(default)]
    version: u32,
    files: Vec<CachedFont>,
}

#[derive(Serialize, Deserialize, Clone)]
struct CachedFont {
    path: PathBuf,
    len: u64,
    modified: u64,
    faces: Vec<Face>,
}

fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((m.len(), t))
}

/// Scan the font folders (re-reading only files that changed since `cache`).
pub fn scan(cache_path: Option<&Path>) -> Catalog {
    let old: HashMap<PathBuf, CachedFont> = cache_path
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
        .filter(|c| c.version == CACHE_VERSION)
        .map(|c| c.files.into_iter().map(|f| (f.path.clone(), f)).collect())
        .unwrap_or_default();
    let mut files = Vec::new();
    for d in font_dirs() {
        walk(&d, &mut files, 0);
    }
    files.sort();
    files.dedup();
    let mut cache = CacheFile { version: CACHE_VERSION, ..Default::default() };
    let mut changed = false;
    for path in files {
        let Some((len, modified)) = stamp(&path) else { continue };
        let entry = match old.get(&path) {
            Some(c) if c.len == len && c.modified == modified => c.clone(),
            _ => {
                changed = true;
                let faces = if len < 80 * 1024 * 1024 { std::fs::read(&path).map(|d| faces_in(&path, &d)).unwrap_or_default() } else { Vec::new() };
                CachedFont { path: path.clone(), len, modified, faces }
            }
        };
        cache.files.push(entry);
    }
    if changed || old.len() != cache.files.len() {
        if let Some(p) = cache_path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_vec(&cache) {
                let _ = std::fs::write(p, json);
            }
        }
    }
    build_catalog(cache.files.into_iter().flat_map(|f| f.faces))
}

pub fn build_catalog(faces: impl IntoIterator<Item = Face>) -> Catalog {
    let mut map: HashMap<String, Family> = HashMap::new();
    for f in faces {
        let fam = map.entry(f.family.to_lowercase()).or_insert_with(|| Family { name: f.family.clone(), faces: Vec::new() });
        // Same family+style in two files (e.g. user + system copy): keep the first.
        if !fam.faces.iter().any(|x| x.style.eq_ignore_ascii_case(&f.style)) {
            fam.faces.push(f);
        }
    }
    let mut families: Vec<Family> = map.into_values().collect();
    for f in &mut families {
        f.faces.sort_by(|a, b| a.italic.cmp(&b.italic).then(a.weight.total_cmp(&b.weight)).then(a.style.cmp(&b.style)));
    }
    families.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let index = families.iter().enumerate().map(|(i, f)| (f.name.to_lowercase(), i)).collect();
    let mut aliases = HashMap::new();
    for (fi, fam) in families.iter().enumerate() {
        for (xi, f) in fam.faces.iter().enumerate() {
            let regular = matches!(f.style.to_lowercase().as_str(), "regular" | "normal" | "roman" | "book");
            let mut names = vec![f.postscript.clone(), f.full_name.clone(), format!("{} {}", f.family, f.style)];
            if regular {
                names.push(f.family.clone());
            }
            for n in names.into_iter().filter(|n| !n.is_empty()) {
                aliases.entry(squash(&n)).or_insert((fi, xi));
            }
        }
    }
    Catalog { families, index, aliases }
}

/// Start the background scan; `done` runs when the catalog is ready.
pub fn start_scan(cache_path: PathBuf, done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let cat = scan(Some(&cache_path));
        if let Ok(mut w) = slot().write() {
            *w = Some(Arc::new(cat));
        }
        done();
    });
}

/// Block until the catalog is ready (screenshot/test runs).
pub fn wait_ready(max: std::time::Duration) {
    let t = std::time::Instant::now();
    while catalog().is_none() && t.elapsed() < max {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

// ---------------------------------------------------------------------------
// egui font provider
// ---------------------------------------------------------------------------

/// Loads an installed font the first time a `sysfont` family is laid out.
/// Each family falls back to the app's own fonts for missing characters.
pub struct Provider {
    fallback: Vec<FontInsert>,
    loaded: Mutex<HashMap<(PathBuf, u32), Option<egui::FontData>>>,
}

impl Provider {
    pub fn new() -> Self {
        let defs = egui::FontDefinitions::default();
        let fallback = defs
            .families
            .get(&egui::FontFamily::Proportional)
            .into_iter()
            .flatten()
            .filter_map(|name| defs.font_data.get(name).map(|d| FontInsert { name: name.clone(), data: (**d).clone(), families: Vec::new() }))
            .collect();
        Self { fallback, loaded: Mutex::new(HashMap::new()) }
    }

    fn load(&self, path: &Path, index: u32) -> Option<egui::FontData> {
        let mut map = self.loaded.lock().ok()?;
        map.entry((path.to_owned(), index))
            .or_insert_with(|| {
                let bytes = std::fs::read(path).ok()?;
                // Only hand egui fonts that parse; a broken font would stop text drawing.
                skrifa::FontRef::from_index(&bytes, index).ok()?;
                let mut d = egui::FontData::from_owned(bytes);
                d.index = index;
                Some(d)
            })
            .clone()
    }
}

impl FontProvider for Provider {
    fn fonts_for_family(&self, family: &egui::FontFamily) -> Vec<FontInsert> {
        let egui::FontFamily::Name(name) = family else { return Vec::new() };
        let Some(rest) = name.strip_prefix(PREFIX) else { return Vec::new() };
        let Some((path, index)) = rest.rsplit_once('\u{1}') else { return Vec::new() };
        let index: u32 = index.parse().unwrap_or(0);
        let mut out = Vec::new();
        if let Some(data) = self.load(Path::new(path), index) {
            out.push(FontInsert { name: format!("{PREFIX}{path}#{index}"), data, families: Vec::new() });
        }
        out.extend(self.fallback.iter().cloned());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_groups_styles() {
        let f = |fam: &str, style: &str, w: f32, it: bool| Face { family: fam.into(), style: style.into(), weight: w, italic: it, path: "x".into(), index: 0, file_len: 0, postscript: format!("{}-{}", fam.replace(' ', ""), style.replace(' ', "")), full_name: String::new() };
        let c = build_catalog([f("Zeta", "Bold", 700.0, false), f("Alpha", "Regular", 400.0, false), f("Zeta", "Italic", 400.0, true), f("Zeta", "Regular", 400.0, false)]);
        assert_eq!(c.families.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Zeta"]);
        let z = c.family("zeta").unwrap();
        assert_eq!(z.faces.iter().map(|f| f.style.as_str()).collect::<Vec<_>>(), ["Regular", "Bold", "Italic"]);
        assert_eq!(z.nearest(700.0, false).unwrap().style, "Bold");
        assert_eq!(z.default_face().style, "Regular");
        // Names other programs store.
        assert_eq!(c.lookup("Zeta-Bold").unwrap().style, "Bold");
        assert_eq!(c.lookup("zeta bold").unwrap().style, "Bold");
        assert_eq!(c.resolve("Zeta", true, false), Some(("Zeta".into(), "Bold".into())));
        assert_eq!(c.resolve("Zeta-Regular", false, true), Some(("Zeta".into(), "Italic".into())));
        assert!(c.lookup("Missing-Font").is_none());
    }

    #[test]
    fn reads_installed_fonts() {
        // Whatever is installed must parse without panicking.
        let c = scan(None);
        if let Some(fam) = c.families.first() {
            assert!(!fam.faces.is_empty());
        }
    }
}
