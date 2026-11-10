//! Old binary PowerPoint (.ppt / .pps / .pot, PowerPoint 97–2003) import.
//!
//! Two routes, both ending in the same [`Deck`] the .pptx importer produces:
//! * [`convert_to_pptx`] — ask an installed PowerPoint (or LibreOffice) to
//!   save a .pptx copy, which keeps positions, colours and pictures.
//! * [`read_native`] — read the file ourselves: an OLE compound file whose
//!   "PowerPoint Document" stream holds records. We take each slide's text
//!   boxes (with positions when the slide stores them) and speaker notes.
//!   No pictures, colours or fonts.

use crate::pptx::{Deck, DeckSlide, Para, PptxError, Run, Shape, ShapeType};
use crate::model::VAlign;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// OLE compound file signature (also used by .doc / .xls).
pub const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

// ---------------------------------------------------------------------------
// Conversion through an installed office suite
// ---------------------------------------------------------------------------

/// Save `path` as a .pptx in a temporary folder using PowerPoint (Windows) or
/// LibreOffice. Returns the new file, or `None` when neither is available or
/// the conversion fails.
pub fn convert_to_pptx(path: &Path) -> Option<PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("lumen_ppt_{stamp}"));
    std::fs::create_dir_all(&dir).ok()?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("deck");
    let out = dir.join(format!("{stem}.pptx"));
    #[cfg(windows)]
    if convert_with_powerpoint(path, &out) {
        return Some(out);
    }
    if convert_with_libreoffice(path, &dir) && out.is_file() {
        return Some(out);
    }
    let _ = std::fs::remove_dir_all(&dir);
    None
}

/// Run a command, killing it if it takes longer than `limit`.
fn run_with_timeout(mut cmd: std::process::Command, limit: Duration) -> bool {
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else { return false };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(windows)]
fn convert_with_powerpoint(input: &Path, output: &Path) -> bool {
    // Paths go in through environment variables so no quoting is needed.
    // PowerPoint is only closed if it wasn't already showing other decks.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$app = New-Object -ComObject PowerPoint.Application
$deck = $app.Presentations.Open($env:LUMEN_PPT_IN, -1, 0, 0)
try { $deck.SaveAs($env:LUMEN_PPT_OUT, 24) } finally { $deck.Close() }
if ($app.Presentations.Count -eq 0) { $app.Quit() }
"#;
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT]).env("LUMEN_PPT_IN", input).env("LUMEN_PPT_OUT", output);
    run_with_timeout(cmd, Duration::from_secs(120)) && output.is_file()
}

fn convert_with_libreoffice(input: &Path, out_dir: &Path) -> bool {
    let mut candidates: Vec<PathBuf> = vec!["soffice".into(), "libreoffice".into()];
    for base in ["C:\\Program Files", "C:\\Program Files (x86)"] {
        candidates.push(Path::new(base).join("LibreOffice").join("program").join("soffice.exe"));
    }
    candidates.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
    for exe in candidates {
        if exe.is_absolute() && !exe.is_file() {
            continue;
        }
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("--headless").arg("--convert-to").arg("pptx").arg("--outdir").arg(out_dir).arg(input);
        if run_with_timeout(cmd, Duration::from_secs(120)) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// OLE compound file
// ---------------------------------------------------------------------------

const FREESECT: u32 = 0xFFFF_FFFF;
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    u32_at(b, o).map(|v| v as i32)
}
fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}

struct Cfb<'a> {
    data: &'a [u8],
    sector: usize,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini_stream: Vec<u8>,
    mini_cutoff: u32,
    mini_shift: u16,
    /// (name, start sector, size)
    entries: Vec<(String, u32, u64)>,
}

impl<'a> Cfb<'a> {
    fn open(data: &'a [u8]) -> Option<Self> {
        if !data.starts_with(&OLE_MAGIC) {
            return None;
        }
        let shift = u16_at(data, 0x1E)?;
        if !(7..=16).contains(&shift) {
            return None;
        }
        let sector = 1usize << shift;
        let mini_shift = u16_at(data, 0x20)?;
        if mini_shift > 12 {
            return None;
        }
        let mut cfb = Cfb { data, sector, fat: Vec::new(), mini_fat: Vec::new(), mini_stream: Vec::new(), mini_cutoff: u32_at(data, 0x38)?, mini_shift, entries: Vec::new() };
        // DIFAT: 109 entries in the header, then a chain of DIFAT sectors.
        let mut fat_sectors: Vec<u32> = (0..109).filter_map(|i| u32_at(data, 0x4C + i * 4)).filter(|&s| s != FREESECT).collect();
        let mut difat = u32_at(data, 0x44)?;
        let per = sector / 4 - 1;
        let mut guard = 0;
        while difat != ENDOFCHAIN && difat != FREESECT && guard < 100_000 {
            let s = cfb.sector_bytes(difat)?;
            fat_sectors.extend((0..per).filter_map(|i| u32_at(s, i * 4)).filter(|&v| v != FREESECT));
            difat = u32_at(s, per * 4)?;
            guard += 1;
        }
        for fs in fat_sectors {
            if let Some(s) = cfb.sector_bytes(fs) {
                cfb.fat.extend((0..sector / 4).filter_map(|i| u32_at(s, i * 4)));
            }
        }
        // Directory.
        let dir = cfb.chain(u32_at(data, 0x30)?, None);
        for e in dir.chunks_exact(128) {
            let name_len = (u16_at(e, 0x40).unwrap_or(0) as usize).min(64);
            let name: String = String::from_utf16_lossy(&e[..name_len.saturating_sub(2)].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
            let start = u32_at(e, 0x74).unwrap_or(ENDOFCHAIN);
            let size = u32_at(e, 0x78).unwrap_or(0) as u64;
            cfb.entries.push((name, start, size));
        }
        // Mini FAT and mini stream (root entry's data).
        let mini_fat_start = u32_at(data, 0x3C)?;
        if mini_fat_start != ENDOFCHAIN {
            let mf = cfb.chain(mini_fat_start, None);
            cfb.mini_fat = (0..mf.len() / 4).filter_map(|i| u32_at(&mf, i * 4)).collect();
        }
        if let Some((_, start, size)) = cfb.entries.first().cloned() {
            if start != ENDOFCHAIN {
                cfb.mini_stream = cfb.chain(start, Some(size as usize));
            }
        }
        Some(cfb)
    }

    fn sector_bytes(&self, s: u32) -> Option<&'a [u8]> {
        let off = (s as usize + 1).checked_mul(self.sector)?;
        self.data.get(off..off + self.sector)
    }

    fn chain(&self, start: u32, size: Option<usize>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut s = start;
        let mut guard = 0;
        while s != ENDOFCHAIN && s != FREESECT && guard <= self.fat.len() {
            let Some(b) = self.sector_bytes(s) else { break };
            out.extend_from_slice(b);
            if size.is_some_and(|n| out.len() >= n) {
                break;
            }
            s = self.fat.get(s as usize).copied().unwrap_or(ENDOFCHAIN);
            guard += 1;
        }
        if let Some(n) = size {
            out.truncate(n);
        }
        out
    }

    fn mini_chain(&self, start: u32, size: usize) -> Vec<u8> {
        let ms = 1usize << self.mini_shift;
        let mut out = Vec::new();
        let mut s = start;
        let mut guard = 0;
        while s != ENDOFCHAIN && s != FREESECT && guard <= self.mini_fat.len() && out.len() < size {
            let off = s as usize * ms;
            let Some(b) = self.mini_stream.get(off..off + ms) else { break };
            out.extend_from_slice(b);
            s = self.mini_fat.get(s as usize).copied().unwrap_or(ENDOFCHAIN);
            guard += 1;
        }
        out.truncate(size);
        out
    }

    fn stream(&self, name: &str) -> Option<Vec<u8>> {
        let (_, start, size) = self.entries.iter().skip(1).find(|(n, _, _)| n.eq_ignore_ascii_case(name))?.clone();
        Some(if size < self.mini_cutoff as u64 { self.mini_chain(start, size as usize) } else { self.chain(start, Some(size as usize)) })
    }
}

// ---------------------------------------------------------------------------
// PowerPoint records
// ---------------------------------------------------------------------------

mod rt {
    pub const DOCUMENT: u16 = 0x03E8;
    pub const DOCUMENT_ATOM: u16 = 0x03E9;
    pub const SLIDE: u16 = 0x03EE;
    pub const SLIDE_ATOM: u16 = 0x03EF;
    pub const NOTES: u16 = 0x03F0;
    pub const SLIDE_PERSIST_ATOM: u16 = 0x03F3;
    pub const PLACEHOLDER_ATOM: u16 = 0x0BC3;
    pub const OUTLINE_TEXT_REF: u16 = 0x0F9E;
    pub const TEXT_HEADER: u16 = 0x0F9F;
    pub const TEXT_CHARS: u16 = 0x0FA0;
    pub const TEXT_BYTES: u16 = 0x0FA8;
    pub const SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
    pub const USER_EDIT: u16 = 0x0FF5;
    pub const PERSIST_DIRECTORY: u16 = 0x1772;
    pub const SP_CONTAINER: u16 = 0xF004;
    pub const CLIENT_TEXTBOX: u16 = 0xF00D;
    pub const CHILD_ANCHOR: u16 = 0xF00F;
    pub const CLIENT_ANCHOR: u16 = 0xF010;
    pub const CLIENT_DATA: u16 = 0xF011;
}

#[derive(Clone, Copy)]
struct Rec<'a> {
    ver: u16,
    inst: u16,
    typ: u16,
    body: &'a [u8],
    /// Offset of the header in the stream.
    at: usize,
}

impl<'a> Rec<'a> {
    fn at(stream: &'a [u8], at: usize) -> Option<Rec<'a>> {
        let vi = u16_at(stream, at)?;
        let typ = u16_at(stream, at + 2)?;
        let len = u32_at(stream, at + 4)? as usize;
        let body = stream.get(at + 8..(at + 8).checked_add(len)?)?;
        Some(Rec { ver: vi & 0xF, inst: vi >> 4, typ, body, at })
    }
    fn is_container(&self) -> bool {
        self.ver == 0xF
    }
    /// Direct children (empty for atoms).
    fn children(&self) -> Vec<Rec<'a>> {
        let mut out = Vec::new();
        if !self.is_container() {
            return out;
        }
        let mut o = 0;
        while o + 8 <= self.body.len() {
            match Rec::at(self.body, o) {
                Some(mut r) => {
                    r.at += self.at + 8;
                    o += 8 + r.body.len();
                    out.push(r);
                }
                None => break,
            }
        }
        out
    }
    fn child(&self, typ: u16) -> Option<Rec<'a>> {
        self.children().into_iter().find(|c| c.typ == typ)
    }
    /// Depth-first search for records of a type (not descending into matches).
    fn find_all(&self, typ: u16, out: &mut Vec<Rec<'a>>) {
        for c in self.children() {
            if c.typ == typ {
                out.push(c);
            } else if c.is_container() {
                c.find_all(typ, out);
            }
        }
    }
}

/// Text of a TextCharsAtom / TextBytesAtom, with PowerPoint's separators
/// turned into newlines.
fn atom_text(r: &Rec) -> Option<String> {
    let raw = match r.typ {
        rt::TEXT_CHARS => String::from_utf16_lossy(&r.body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        rt::TEXT_BYTES => r.body.iter().map(|&b| b as char).collect(),
        _ => return None,
    };
    Some(raw.chars().filter_map(|c| match c { '\r' | '\u{0B}' => Some('\n'), '\u{0}'..='\u{08}' | '\u{0E}'..='\u{1F}' => None, c => Some(c) }).collect())
}

/// Text block from SlideListWithText: (TextHeaderAtom type, text).
#[derive(Clone)]
struct ListText {
    kind: u32,
    text: String,
}

/// Slides or notes from one SlideListWithText: (persist id, slide id, texts).
fn slide_list(list: &Rec) -> Vec<(u32, u32, Vec<ListText>)> {
    let mut out: Vec<(u32, u32, Vec<ListText>)> = Vec::new();
    let mut kind = 4;
    for c in list.children() {
        match c.typ {
            rt::SLIDE_PERSIST_ATOM => out.push((u32_at(c.body, 0).unwrap_or(0), u32_at(c.body, 12).unwrap_or(0), Vec::new())),
            rt::TEXT_HEADER => kind = u32_at(c.body, 0).unwrap_or(4),
            rt::TEXT_CHARS | rt::TEXT_BYTES => {
                if let (Some(last), Some(text)) = (out.last_mut(), atom_text(&c)) {
                    last.2.push(ListText { kind, text });
                }
            }
            _ => {}
        }
    }
    out
}

/// Persist id → stream offset, following the edit chain from the newest save.
fn persist_directory(doc: &[u8], current_user: Option<&[u8]>) -> HashMap<u32, usize> {
    let mut map = HashMap::new();
    let mut edit = current_user.and_then(|cu| u32_at(cu, 16)).map(|o| o as usize);
    let mut seen = 0;
    while let Some(off) = edit {
        let Some(ue) = Rec::at(doc, off).filter(|r| r.typ == rt::USER_EDIT) else { break };
        if let Some(pd) = u32_at(ue.body, 12).and_then(|o| Rec::at(doc, o as usize)).filter(|r| r.typ == rt::PERSIST_DIRECTORY) {
            let b = pd.body;
            let mut o = 0;
            while o + 4 <= b.len() {
                let head = u32_at(b, o).unwrap_or(0);
                let (first, count) = (head & 0xF_FFFF, (head >> 20) as usize);
                o += 4;
                for i in 0..count {
                    if let Some(v) = u32_at(b, o + i * 4) {
                        map.entry(first + i as u32).or_insert(v as usize);
                    }
                }
                o += count * 4;
            }
        }
        let last = u32_at(ue.body, 8).unwrap_or(0) as usize;
        edit = (last != 0 && last != off).then_some(last);
        seen += 1;
        if seen > 10_000 {
            break;
        }
    }
    map
}

/// One text box found in a slide's drawing.
struct BoxText {
    rect: Option<(f64, f64, f64, f64)>,
    placeholder: Option<u8>,
    paragraphs: Vec<String>,
}

fn anchor_rect(r: &Rec) -> Option<(f64, f64, f64, f64)> {
    // Client anchor: SmallRectStruct (top, left, right, bottom as i16) or
    // RectStruct (i32). Child anchor: RectStruct (left, top, right, bottom).
    let (l, t, rr, b) = match (r.typ, r.body.len()) {
        (rt::CLIENT_ANCHOR, 8) => (i16_at(r.body, 2)? as f64, i16_at(r.body, 0)? as f64, i16_at(r.body, 4)? as f64, i16_at(r.body, 6)? as f64),
        (rt::CLIENT_ANCHOR, 16) => (i32_at(r.body, 4)? as f64, i32_at(r.body, 0)? as f64, i32_at(r.body, 8)? as f64, i32_at(r.body, 12)? as f64),
        (rt::CHILD_ANCHOR, 16) => (i32_at(r.body, 0)? as f64, i32_at(r.body, 4)? as f64, i32_at(r.body, 8)? as f64, i32_at(r.body, 12)? as f64),
        _ => return None,
    };
    (rr > l && b > t).then_some((l, t, rr - l, b - t))
}

/// Text boxes of a slide/notes container, in drawing order. `list` resolves
/// OutlineTextRefAtom indexes into the SlideListWithText texts.
fn drawing_texts(container: &Rec, list: &[ListText]) -> Vec<BoxText> {
    let mut shapes = Vec::new();
    container.find_all(rt::SP_CONTAINER, &mut shapes);
    let mut out = Vec::new();
    for sp in shapes {
        let kids = sp.children();
        let Some(tb) = kids.iter().find(|c| c.typ == rt::CLIENT_TEXTBOX) else { continue };
        let mut text = String::new();
        let mut kind = None;
        for c in tb.children() {
            match c.typ {
                rt::TEXT_HEADER => kind = u32_at(c.body, 0),
                rt::TEXT_CHARS | rt::TEXT_BYTES => text.push_str(&atom_text(&c).unwrap_or_default()),
                rt::OUTLINE_TEXT_REF => {
                    if let Some(lt) = i32_at(c.body, 0).and_then(|i| list.get(i as usize)) {
                        text.push_str(&lt.text);
                        kind = Some(lt.kind);
                    }
                }
                _ => {}
            }
        }
        if text.trim().is_empty() {
            continue;
        }
        let rect = kids.iter().filter(|c| c.typ == rt::CLIENT_ANCHOR || c.typ == rt::CHILD_ANCHOR).find_map(anchor_rect);
        let ph = kids.iter().find(|c| c.typ == rt::CLIENT_DATA).and_then(|cd| cd.child(rt::PLACEHOLDER_ATOM)).and_then(|p| p.body.get(4).copied());
        // TextHeaderAtom: 0 title, 6 centre title.
        let placeholder = ph.or(match kind {
            Some(0) => Some(0x0D),
            Some(6) => Some(0x0F),
            _ => None,
        });
        out.push(BoxText { rect, placeholder, paragraphs: text.trim_end_matches('\n').split('\n').map(str::to_owned).collect() });
    }
    out
}

/// PlacementId → the .pptx placeholder names the importer understands.
fn placeholder_name(id: u8) -> Option<String> {
    Some(
        match id {
            0x01 | 0x0D | 0x11 => "title",
            0x0F => "ctrTitle",
            0x10 => "subTitle",
            0x00 => return None,
            _ => "body",
        }
        .into(),
    )
}

fn list_kind_placeholder(kind: u32) -> Option<String> {
    match kind {
        0 => Some("title".into()),
        6 => Some("ctrTitle".into()),
        1 | 5 | 7 | 8 => Some("body".into()),
        _ => None,
    }
}

fn paras(lines: &[String]) -> Vec<Para> {
    lines.iter().map(|t| Para { text: t.clone(), align: None, run: Run::default() }).collect()
}

/// Read a binary .ppt without any external program (text and notes only).
pub fn read_native(bytes: &[u8]) -> Result<Deck, PptxError> {
    let bad = || PptxError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a PowerPoint 97–2003 file"));
    let cfb = Cfb::open(bytes).ok_or_else(bad)?;
    let doc = cfb.stream("PowerPoint Document").ok_or_else(bad)?;
    let current_user = cfb.stream("Current User");
    let persist = persist_directory(&doc, current_user.as_deref());

    // The document container: through the persist directory, else the last one in the stream.
    let mut document = None;
    if let Some(cu) = &current_user {
        let off = u32_at(cu, 16).map(|o| o as usize);
        let doc_ref = off.and_then(|o| Rec::at(&doc, o)).filter(|r| r.typ == rt::USER_EDIT).and_then(|ue| u32_at(ue.body, 16));
        document = doc_ref.and_then(|id| persist.get(&id)).and_then(|&o| Rec::at(&doc, o)).filter(|r| r.typ == rt::DOCUMENT);
    }
    if document.is_none() {
        let mut o = 0;
        while let Some(r) = Rec::at(&doc, o) {
            if r.typ == rt::DOCUMENT {
                document = Some(r);
            }
            o += 8 + r.body.len();
        }
    }
    let document = document.ok_or(PptxError::NoSlides)?;

    // Slide size in master units (576 per inch); EMU = 1587.5 per unit.
    const EMU: f64 = 914400.0 / 576.0;
    let (mut width, mut height) = (5760.0, 4320.0);
    if let Some(da) = document.child(rt::DOCUMENT_ATOM) {
        width = i32_at(da.body, 0).filter(|&v| v > 0).map(f64::from).unwrap_or(width);
        height = i32_at(da.body, 4).filter(|&v| v > 0).map(f64::from).unwrap_or(height);
    }

    let lists: Vec<Rec> = document.children().into_iter().filter(|c| c.typ == rt::SLIDE_LIST_WITH_TEXT).collect();
    let slides_list = lists.iter().find(|l| l.inst == 0).map(slide_list).unwrap_or_default();
    let notes_list = lists.iter().find(|l| l.inst == 2).map(slide_list).unwrap_or_default();
    let container = |persist_id: u32, typ: u16| persist.get(&persist_id).and_then(|&o| Rec::at(&doc, o)).filter(|r| r.typ == typ);

    let mut slides = Vec::new();
    for (persist_id, _slide_id, texts) in &slides_list {
        let sc = container(*persist_id, rt::SLIDE);
        let mut boxes = sc.as_ref().map(|s| drawing_texts(s, texts)).unwrap_or_default();
        if boxes.is_empty() {
            // No drawing found: use the outline text, stacked down the slide.
            boxes = texts
                .iter()
                .filter(|t| !t.text.trim().is_empty())
                .map(|t| BoxText { rect: None, placeholder: list_kind_placeholder(t.kind).map(|_| if t.kind == 0 || t.kind == 6 { 0x0D } else { 0x0E }), paragraphs: t.text.trim_end_matches('\n').split('\n').map(str::to_owned).collect() })
                .collect();
        }
        let n = boxes.len().max(1) as f64;
        let shapes = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (x, y, w, h) = b.rect.unwrap_or((width * 0.08, height * (0.08 + 0.84 * i as f64 / n), width * 0.84, height * 0.84 / n));
                let placeholder = b.placeholder.and_then(placeholder_name);
                let is_title = matches!(placeholder.as_deref(), Some("title" | "ctrTitle"));
                Shape {
                    kind: ShapeType::Text,
                    x: x * EMU,
                    y: y * EMU,
                    w: w * EMU,
                    h: h * EMU,
                    rotation: 0.0,
                    fill: None,
                    line: None,
                    paragraphs: paras(&b.paragraphs),
                    anchor: if is_title { VAlign::Center } else { VAlign::Top },
                    name: if is_title { "Title".into() } else { format!("Text {}", i + 1) },
                    placeholder,
                }
            })
            .collect();

        // Speaker notes: SlideAtom.notesIdRef → notes persist → notes drawing.
        let notes_id = sc.as_ref().and_then(|s| s.child(rt::SLIDE_ATOM)).and_then(|a| u32_at(a.body, 16)).filter(|&id| id != 0);
        let mut notes = String::new();
        if let Some((np, _, ntexts)) = notes_id.and_then(|id| notes_list.iter().find(|(_, sid, _)| *sid == id)) {
            let from_drawing = container(*np, rt::NOTES).map(|nc| drawing_texts(&nc, ntexts)).unwrap_or_default();
            // The body placeholder (not the slide image) holds the notes.
            let body = from_drawing.iter().find(|b| b.placeholder.is_some_and(|p| p == 0x0C || p == 0x0E)).or_else(|| from_drawing.first());
            notes = match body {
                Some(b) => b.paragraphs.join("\n"),
                None => ntexts.iter().map(|t| t.text.clone()).collect::<Vec<_>>().join("\n"),
            };
            notes = notes.trim().to_owned();
        }
        slides.push(DeckSlide { shapes, background: None, background_image: None, notes });
    }
    if slides.is_empty() {
        return Err(PptxError::NoSlides);
    }
    Ok(Deck { width: width * EMU, height: height * EMU, slides, media: HashMap::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pptx::{read_deck, slide_text, to_presentation, to_text_presentation};

    /// Set LUMEN_PPT_SAMPLE to a real .ppt file to run this.
    #[test]
    fn reads_sample_ppt() {
        let Some(path) = std::env::var_os("LUMEN_PPT_SAMPLE").map(PathBuf::from) else { return };
        let bytes = std::fs::read(&path).unwrap();
        let native = read_native(&bytes).unwrap();
        for (i, s) in native.slides.iter().enumerate() {
            println!("native {i}: {:?} | notes {:?}", slide_text(s), s.notes);
            for sh in &s.shapes {
                println!("   {} {:?} at {:.0},{:.0} {:.0}x{:.0}", sh.name, sh.placeholder, sh.x, sh.y, sh.w, sh.h);
            }
        }
        assert!(!native.slides.is_empty());
        let t = to_text_presentation("t", &read_deck(&path, true).unwrap());
        println!("text import: {:?}", t.slides.iter().map(|s| &s.text).collect::<Vec<_>>());
        let t0 = std::time::Instant::now();
        let converted = convert_to_pptx(&path);
        println!("converted via office: {:?} in {:?}", converted.is_some(), t0.elapsed());
        let full = read_deck(&path, false).unwrap();
        let p = to_presentation("t", &full, &HashMap::new());
        println!("full import: {} slides, {} elements on first", p.slides.len(), p.slides[0].elements.len());
    }
}
