//! Import from a ProPresenter 7 data folder (usually `Documents\ProPresenter`).
//!
//! ProPresenter 7 stores its documents as Protocol Buffers. The importer does
//! not depend on a compiled schema: it decodes the generic protobuf wire
//! format and recognises the parts it needs by their shape, following the
//! publicly documented layout of ProPresenter 7 documents:
//!
//! * **Presentations** (`Libraries/<library>/*.pro`): name (field 3), cue
//!   groups (name + colour + the cues they contain), cues (each with text
//!   elements stored as RTF plus their bounds), arrangements (name + group
//!   ids) and the selected arrangement.
//! * **Playlists** (`Playlists/*`): named playlists whose items point at
//!   `.pro` files, plus headers.
//! * **Themes** (`Themes/**`): slides with RTF text elements and bounds.
//! * **Configuration** (`Configuration/**`): messages and timers (names,
//!   countdown durations) and screen sizes, offered for review.
//!
//! Everything is best effort: unknown parts are skipped and reported.

use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Generic protobuf wire format
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum Val<'a> {
    Varint(u64),
    F64(u64),
    F32(u32),
    Bytes(&'a [u8]),
}

#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    pub num: u32,
    pub val: Val<'a>,
}

fn varint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*pos)?;
        *pos += 1;
        out |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

/// Strictly parse bytes as a protobuf message (must consume everything).
pub fn parse_msg(b: &[u8]) -> Option<Vec<Field<'_>>> {
    if b.is_empty() {
        return Some(Vec::new());
    }
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < b.len() {
        let key = varint(b, &mut pos)?;
        let num = (key >> 3) as u32;
        if num == 0 || num > 536_870_911 {
            return None;
        }
        let val = match key & 7 {
            0 => Val::Varint(varint(b, &mut pos)?),
            1 => {
                let s = b.get(pos..pos + 8)?;
                pos += 8;
                Val::F64(u64::from_le_bytes(s.try_into().ok()?))
            }
            2 => {
                let len = varint(b, &mut pos)? as usize;
                let s = b.get(pos..pos.checked_add(len)?)?;
                pos += len;
                Val::Bytes(s)
            }
            5 => {
                let s = b.get(pos..pos + 4)?;
                pos += 4;
                Val::F32(u32::from_le_bytes(s.try_into().ok()?))
            }
            _ => return None,
        };
        out.push(Field { num, val });
    }
    Some(out)
}

fn bytes_of<'a>(f: &Field<'a>) -> Option<&'a [u8]> {
    match f.val {
        Val::Bytes(b) => Some(b),
        _ => None,
    }
}

fn f64_of(f: &Field) -> Option<f64> {
    match f.val {
        Val::F64(v) => Some(f64::from_bits(v)),
        _ => None,
    }
}

fn varint_of(f: &Field) -> Option<u64> {
    match f.val {
        Val::Varint(v) => Some(v),
        _ => None,
    }
}

fn f32_of(f: &Field) -> Option<f32> {
    match f.val {
        Val::F32(v) => Some(f32::from_bits(v)),
        _ => None,
    }
}

/// A readable string (UTF-8, no control characters except newlines/tabs).
fn as_text(b: &[u8]) -> Option<&str> {
    let s = std::str::from_utf8(b).ok()?;
    // Nested messages usually start with a key byte below 0x20.
    if s.is_empty() || s.starts_with(|c: char| c.is_control()) || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r') {
        return None;
    }
    Some(s)
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// `UUID { string string = 1; }` → the uuid text.
fn uuid_msg(b: &[u8]) -> Option<String> {
    let f = parse_msg(b)?;
    let s = f.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(as_text)?;
    is_uuid(s).then(|| s.to_uppercase())
}

/// First direct field `num` holding a string.
fn direct_str<'a>(fields: &[Field<'a>], num: u32) -> Option<&'a str> {
    fields.iter().find(|f| f.num == num).and_then(bytes_of).and_then(as_text)
}

/// Every uuid string anywhere below.
fn all_uuids(b: &[u8], depth: usize, out: &mut Vec<String>) {
    if depth > 24 {
        return;
    }
    let Some(fields) = parse_msg(b) else { return };
    for f in &fields {
        if let Some(inner) = bytes_of(f) {
            match as_text(inner) {
                Some(s) if is_uuid(s) => out.push(s.to_uppercase()),
                _ => all_uuids(inner, depth + 1, out),
            }
        }
    }
}

/// Every readable string anywhere below (depth first).
fn all_strings(b: &[u8], depth: usize, out: &mut Vec<String>) {
    if depth > 24 {
        return;
    }
    let Some(fields) = parse_msg(b) else { return };
    for f in &fields {
        if let Some(inner) = bytes_of(f) {
            // Strings can also parse as messages: keep the text and look inside.
            if let Some(s) = as_text(inner) {
                out.push(s.to_owned());
            }
            match parse_msg(inner) {
                Some(_) => all_strings(inner, depth + 1, out),
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RTF → text + first-run style
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RtfText {
    pub text: String,
    /// Font size in points (ProPresenter points = pixels on its canvas).
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub align: Option<TextAlign>,
    /// Font of the first run as written in the RTF font table (e.g. "Gotham-Black").
    pub font: Option<String>,
    font_num: Option<i64>,
}

const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019,
    0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn cp1252(b: u8) -> char {
    if (0x80..0xA0).contains(&b) {
        char::from_u32(CP1252[(b - 0x80) as usize] as u32).unwrap_or('?')
    } else {
        b as char
    }
}

pub fn parse_rtf(src: &str) -> RtfText {
    #[derive(Clone)]
    struct St {
        skip: bool,
        uc: usize,
        fs: Option<f32>,
        cf: usize,
        bold: bool,
        italic: bool,
        align: Option<TextAlign>,
        colortbl: bool,
        fonttbl: bool,
        f: i64,
    }
    let skip_dest = [
        "stylesheet", "info", "pict", "listtable", "listoverridetable", "rsidtbl", "generator", "xmlnstbl", "themedata", "latentstyles",
        "expandedcolortbl", "datastore", "mmathPr", "colorschememapping", "header", "footer", "object", "field",
    ];
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut st = St { skip: false, uc: 1, fs: None, cf: 0, bold: false, italic: false, align: None, colortbl: false, fonttbl: false, f: 0 };
    let mut fonts: HashMap<i64, String> = HashMap::new();
    let mut cur_font = 0i64;
    let mut font_name = String::new();
    let mut stack: Vec<St> = Vec::new();
    let mut out = RtfText::default();
    let mut colors: Vec<Option<[u8; 3]>> = Vec::new();
    let mut cur_rgb = [0u8; 3];
    let mut cur_has = false;
    let mut first_done = false;
    let mut pending_skip = 0usize;
    let push_char = |c: char, st: &St, out: &mut RtfText, first_done: &mut bool, colors: &Vec<Option<[u8; 3]>>| {
        if st.skip || st.colortbl || st.fonttbl {
            return;
        }
        if !*first_done && !c.is_whitespace() {
            *first_done = true;
            out.size = st.fs;
            out.color = colors.get(st.cf).copied().flatten();
            out.bold = st.bold;
            out.italic = st.italic;
            out.align = st.align;
            out.font_num = Some(st.f);
        }
        out.text.push(c);
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => {
                stack.push(st.clone());
                i += 1;
            }
            '}' => {
                if st.colortbl && cur_has {
                    colors.push(Some(cur_rgb));
                }
                st = stack.pop().unwrap_or(st);
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&n) = chars.get(i) else { break };
                if n.is_ascii_alphabetic() {
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    let nstart = i;
                    if i < chars.len() && (chars[i] == '-' || chars[i].is_ascii_digit()) {
                        i += 1;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let num: Option<i64> = if nstart < i { chars[nstart..i].iter().collect::<String>().parse().ok() } else { None };
                    if i < chars.len() && chars[i] == ' ' {
                        i += 1;
                    }
                    if pending_skip > 0 && word != "u" {
                        // An \uN fallback written as a control word.
                        pending_skip -= 1;
                        continue;
                    }
                    match word.as_str() {
                        w if skip_dest.contains(&w) => st.skip = true,
                        "fonttbl" => st.fonttbl = true,
                        "f" if st.fonttbl => {
                            cur_font = num.unwrap_or(0);
                            font_name.clear();
                        }
                        "f" => st.f = num.unwrap_or(0),
                        "colortbl" => {
                            st.colortbl = true;
                            colors.clear();
                            cur_has = false;
                        }
                        "red" | "green" | "blue" if st.colortbl => {
                            let v = num.unwrap_or(0).clamp(0, 255) as u8;
                            match word.as_str() {
                                "red" => cur_rgb[0] = v,
                                "green" => cur_rgb[1] = v,
                                _ => cur_rgb[2] = v,
                            }
                            cur_has = true;
                        }
                        "par" | "line" => push_char('\n', &st, &mut out, &mut first_done, &colors),
                        "tab" => push_char('\t', &st, &mut out, &mut first_done, &colors),
                        "uc" => st.uc = num.unwrap_or(1).max(0) as usize,
                        "u" => {
                            let mut v = num.unwrap_or(63);
                            if v < 0 {
                                v += 65536;
                            }
                            if let Some(ch) = char::from_u32(v as u32) {
                                push_char(ch, &st, &mut out, &mut first_done, &colors);
                            }
                            pending_skip = st.uc;
                        }
                        "fs" => st.fs = num.map(|n| n as f32 / 2.0),
                        "cf" => st.cf = num.unwrap_or(0).max(0) as usize,
                        "b" => st.bold = num != Some(0),
                        "i" => st.italic = num != Some(0),
                        "qc" => st.align = Some(TextAlign::Center),
                        "qr" => st.align = Some(TextAlign::Right),
                        "ql" | "qj" => st.align = Some(TextAlign::Left),
                        "pard" => st.align = None,
                        _ => {}
                    }
                } else {
                    i += 1;
                    match n {
                        '\'' => {
                            let hex: String = chars.get(i..i + 2).map(|s| s.iter().collect()).unwrap_or_default();
                            i += 2;
                            if pending_skip > 0 {
                                pending_skip -= 1;
                            } else if let Ok(b) = u8::from_str_radix(&hex, 16) {
                                push_char(cp1252(b), &st, &mut out, &mut first_done, &colors);
                            }
                        }
                        '*' => st.skip = true,
                        '~' => push_char('\u{a0}', &st, &mut out, &mut first_done, &colors),
                        '\n' | '\r' => push_char('\n', &st, &mut out, &mut first_done, &colors),
                        '\\' | '{' | '}' => push_char(n, &st, &mut out, &mut first_done, &colors),
                        _ => {}
                    }
                }
            }
            ';' if st.colortbl => {
                colors.push(if cur_has { Some(cur_rgb) } else { None });
                cur_rgb = [0, 0, 0];
                cur_has = false;
                i += 1;
            }
            '\r' | '\n' => i += 1,
            _ if st.fonttbl => {
                // Font table entry: "\f0\fnil\fcharset0 Gotham-Black;"
                if !st.skip {
                    if c == ';' {
                        let name = font_name.trim().to_owned();
                        if !name.is_empty() {
                            fonts.insert(cur_font, name);
                        }
                        font_name.clear();
                    } else {
                        font_name.push(c);
                    }
                }
                i += 1;
            }
            _ => {
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else {
                    push_char(c, &st, &mut out, &mut first_done, &colors);
                }
                i += 1;
            }
        }
    }
    out.font = out.font_num.or(Some(0)).and_then(|n| fonts.get(&n).cloned());
    // Leading line breaks are part of the layout (e.g. a blank first line), so only
    // trailing ones and surrounding spaces are dropped.
    let text = out.text.replace("\r\n", "\n");
    let text = text.trim_end_matches(|c: char| c == '\n' || c == ' ');
    let lead = text.len() - text.trim_start_matches('\n').len();
    out.text = format!("{}{}", &text[..lead], text[lead..].trim_start_matches(' '));
    out
}

// ---------------------------------------------------------------------------
// Text elements: RTF + bounds
// ---------------------------------------------------------------------------

/// A text element found in a document.
#[derive(Clone, Debug)]
pub struct TextHit {
    pub rtf: RtfText,
    /// x, y, w, h in ProPresenter canvas pixels (None = not on the slide, e.g. notes).
    pub bounds: Option<[f64; 4]>,
    /// Properties of the graphics element that holds the text (fill, caps…).
    pub el: ElementProps,
}

/// Shape-level properties of a ProPresenter `Graphics.Element`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementProps {
    /// Element name as shown in ProPresenter's Objects list (may be empty).
    pub name: String,
    /// Enabled solid fill of the box, RGBA.
    pub fill: Option<[u8; 4]>,
    /// Element opacity 0..1.
    pub opacity: Option<f32>,
    /// `Text.Attributes.capitalization`: 0 none, 1 all caps, 2 small caps, 3 title, 4 start case.
    pub caps: u8,
    /// Image or video used as the element's fill (`Fill.media`).
    pub media: Option<PpMedia>,
    /// `Text.vertical_alignment`: 0 top, 1 middle, 2 bottom (None = not read).
    pub valign: Option<u8>,
}

/// A media file referenced by a fill.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PpMedia {
    /// Path as saved by ProPresenter (absolute on the computer that saved it).
    pub path: String,
    /// Path relative to the document's folder (e.g. "Assets/Fondo.jpg"), if given.
    pub relative: Option<String>,
    pub video: bool,
}

/// `Media { UUID uuid = 1; URL url = 2 { string absolute_string = 1; …;
/// LocalRelativePath local = 4 { root = 1; string path = 2 } }; …; ImageType image = 5 | VideoType video = 6 }`.
fn media_of(b: &[u8]) -> Option<PpMedia> {
    let f = parse_msg(b)?;
    let url = parse_msg(f.iter().find(|x| x.num == 2).and_then(bytes_of)?)?;
    let mut path = direct_str(&url, 1)?.to_owned();
    // "file:///C:/…" style URLs.
    if let Some(rest) = path.strip_prefix("file://") {
        path = percent_decode(rest.trim_start_matches('/'));
        if !path.contains(':') {
            path = format!("/{path}");
        }
    }
    let relative = url.iter().find(|x| x.num == 4).and_then(bytes_of).and_then(parse_msg).and_then(|l| direct_str(&l, 2).map(str::to_owned));
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let video_ext = ["mp4", "mov", "m4v", "avi", "mkv", "webm", "wmv", "mpg", "mpeg"].contains(&ext.as_str());
    let video = f.iter().any(|x| x.num == 6) || video_ext;
    Some(PpMedia { path, relative, video })
}

/// `Color { float red = 1; green = 2; blue = 3; alpha = 4; }` with alpha.
fn rgba_of(b: &[u8]) -> Option<[u8; 4]> {
    let f = parse_msg(b)?;
    if f.iter().any(|x| x.num > 4 || f32_of(x).is_none()) {
        return None;
    }
    let ch = |n: u32| (f.iter().find(|x| x.num == n).and_then(f32_of).unwrap_or(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Some([ch(1), ch(2), ch(3), ch(4)])
}

/// Reads fill / opacity / name from a `Graphics.Element` (`fields`) whose
/// `text = 13` is the message `text` (with `attributes = 3 { capitalization = 2 }`).
fn element_props(el: &[Field], text: &[Field]) -> ElementProps {
    let mut p = ElementProps::default();
    p.name = direct_str(el, 2).filter(|s| !is_uuid(s)).unwrap_or_default().to_owned();
    p.opacity = el.iter().find(|f| f.num == 5).and_then(f64_of).filter(|v| (0.0..=1.0).contains(v)).map(|v| v as f32);
    // Fill { Color color = 1; …; bool enable = 4 }
    if let Some(fill) = el.iter().find(|f| f.num == 9).and_then(bytes_of).and_then(parse_msg) {
        let enabled = fill.iter().any(|f| f.num == 4 && varint_of(f) == Some(1));
        if enabled {
            p.fill = fill.iter().find(|f| f.num == 1).and_then(bytes_of).and_then(rgba_of);
            p.media = fill.iter().find(|f| f.num == 3).and_then(bytes_of).and_then(media_of);
        }
    }
    p.valign = Some(text.iter().find(|f| f.num == 6).and_then(varint_of).unwrap_or(0).min(2) as u8);
    if let Some(attrs) = text.iter().find(|f| f.num == 3).and_then(bytes_of).and_then(parse_msg) {
        p.caps = attrs.iter().find(|f| f.num == 2).and_then(varint_of).unwrap_or(0).min(255) as u8;
    }
    p
}

/// `Rect { Point origin = 1 {x=1,y=2}; Size size = 2 {w=1,h=2} }` with doubles.
fn rect_of(b: &[u8]) -> Option<[f64; 4]> {
    let f = parse_msg(b)?;
    if f.iter().any(|x| x.num > 2) || f.is_empty() {
        return None;
    }
    let pair = |num: u32| -> Option<Option<(f64, f64)>> {
        match f.iter().find(|x| x.num == num) {
            None => Some(None),
            Some(fd) => {
                let inner = parse_msg(bytes_of(fd)?)?;
                if inner.iter().any(|x| x.num > 2 || f64_of(x).is_none()) {
                    return None;
                }
                let a = inner.iter().find(|x| x.num == 1).and_then(f64_of).unwrap_or(0.0);
                let b = inner.iter().find(|x| x.num == 2).and_then(f64_of).unwrap_or(0.0);
                Some(Some((a, b)))
            }
        }
    };
    let origin = pair(1)?.unwrap_or((0.0, 0.0));
    let size = pair(2)??;
    (size.0 > 0.0 && size.1 > 0.0 && size.0.is_finite() && size.1.is_finite()).then_some([origin.0, origin.1, size.0, size.1])
}

fn direct_rect(fields: &[Field]) -> Option<[f64; 4]> {
    fields.iter().filter_map(bytes_of).find_map(rect_of)
}

/// Depth-first search for RTF texts; bounds come from the nearest ancestor
/// (up to 3 levels) that has a Rect-shaped field.
pub fn text_hits(b: &[u8]) -> Vec<TextHit> {
    fn walk<'a>(b: &'a [u8], depth: usize, ancestors: &mut Vec<Vec<Field<'a>>>, out: &mut Vec<TextHit>) {
        if depth > 28 {
            return;
        }
        let Some(fields) = parse_msg(b) else { return };
        ancestors.push(fields.clone());
        for f in &fields {
            let Some(inner) = bytes_of(f) else { continue };
            if inner.starts_with(b"{\\rtf") {
                let rtf = parse_rtf(&String::from_utf8_lossy(inner));
                let bounds = ancestors.iter().rev().take(3).find_map(|a| direct_rect(a));
                // `Graphics.Element { …; Text text = 13 { …; bytes rtf_data = 5 } }`
                let el = match ancestors.len().checked_sub(2).map(|i| &ancestors[i]) {
                    Some(parent) if f.num == 5 && parent.iter().any(|p| p.num == 13 && bytes_of(p) == Some(b)) => element_props(parent, &fields),
                    _ => ElementProps::default(),
                };
                out.push(TextHit { rtf, bounds, el });
            } else if inner.len() > 2 {
                walk(inner, depth + 1, ancestors, out);
            }
        }
        ancestors.pop();
    }
    let mut out = Vec::new();
    walk(b, 0, &mut Vec::new(), &mut out);
    out
}

// ---------------------------------------------------------------------------
// Presentations
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PpSlide {
    pub group: String,
    pub color: Option<[u8; 3]>,
    pub texts: Vec<TextHit>,
    pub notes: String,
    /// Background colour when the slide draws one (None = transparent).
    pub background: Option<[u8; 4]>,
}

#[derive(Clone, Debug)]
pub struct PpPresentation {
    pub file_stem: String,
    pub name: String,
    pub slides: Vec<PpSlide>,
    pub arrangements: Vec<(String, Vec<String>)>,
    pub active_arrangement: Option<String>,
    /// Presentation-wide background colour, when enabled in ProPresenter.
    pub background: Option<[u8; 4]>,
}

/// Which top-level field holds the repeated messages with the most RTF texts.
fn richest_repeated(fields: &[Field]) -> Option<u32> {
    let mut score: HashMap<u32, usize> = HashMap::new();
    for f in fields {
        if let Some(b) = bytes_of(f) {
            if b.len() > 4 && !b.starts_with(b"{\\rtf") {
                let n = text_hits(b).len();
                if n > 0 {
                    *score.entry(f.num).or_default() += n;
                }
            }
        }
    }
    score.into_iter().max_by_key(|(num, n)| (*n, std::cmp::Reverse(*num))).map(|(num, _)| num)
}

/// Group name + colour + uuid from a cue-group element.
fn group_info(b: &[u8]) -> (Option<String>, Option<[u8; 3]>, Option<String>) {
    fn find(b: &[u8], depth: usize) -> Option<(String, Option<[u8; 3]>, Option<String>)> {
        if depth > 6 {
            return None;
        }
        let fields = parse_msg(b)?;
        if let Some(name) = direct_str(&fields, 2).filter(|s| !is_uuid(s) && s.chars().count() <= 64) {
            let uuid = fields.iter().find(|f| f.num == 1).and_then(bytes_of).and_then(uuid_msg);
            let color = fields.iter().filter_map(bytes_of).find_map(color_of);
            return Some((name.to_owned(), color, uuid));
        }
        fields.iter().filter_map(bytes_of).find_map(|inner| find(inner, depth + 1))
    }
    match find(b, 0) {
        Some((n, c, u)) => (Some(n), c, u),
        None => (None, None, None),
    }
}

/// `Color { float red = 1; green = 2; blue = 3; alpha = 4; }`.
fn color_of(b: &[u8]) -> Option<[u8; 3]> {
    let f = parse_msg(b)?;
    if f.is_empty() || f.iter().any(|x| x.num > 4 || f32_of(x).is_none()) {
        return None;
    }
    let ch = |n: u32| f.iter().find(|x| x.num == n).and_then(f32_of).unwrap_or(0.0);
    let (r, g, bl) = (ch(1), ch(2), ch(3));
    if [r, g, bl].iter().any(|v| !(-0.01..=1.01).contains(v)) {
        return None;
    }
    Some([(r * 255.0).round() as u8, (g * 255.0).round() as u8, (bl * 255.0).round() as u8])
}

pub fn parse_presentation(bytes: &[u8], file_stem: &str) -> Option<PpPresentation> {
    let top = parse_msg(bytes)?;
    let name = direct_str(&top, 3).filter(|s| !is_uuid(s)).unwrap_or(file_stem).to_owned();
    let cue_num = richest_repeated(&top);
    // Cues in file order with their uuids.
    let mut cues: Vec<(Option<String>, Vec<TextHit>, Option<[u8; 4]>)> = Vec::new();
    if let Some(n) = cue_num {
        for f in top.iter().filter(|f| f.num == n) {
            let Some(b) = bytes_of(f) else { continue };
            let uuid = parse_msg(b).and_then(|fs| fs.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(uuid_msg));
            cues.push((uuid, text_hits(b), slide_background(b)));
        }
    }
    let cue_ids: HashSet<String> = cues.iter().filter_map(|(u, _, _)| u.clone()).collect();
    // Groups: repeated elements referencing cue uuids.
    struct G {
        name: String,
        color: Option<[u8; 3]>,
        uuid: Option<String>,
        cues: Vec<String>,
    }
    let mut groups: Vec<G> = Vec::new();
    let mut group_field = None;
    for f in &top {
        if Some(f.num) == cue_num {
            continue;
        }
        let Some(b) = bytes_of(f) else { continue };
        if group_field.is_some_and(|g| g != f.num) {
            continue;
        }
        let mut ids = Vec::new();
        all_uuids(b, 0, &mut ids);
        let refs: Vec<String> = ids.into_iter().filter(|u| cue_ids.contains(u)).collect();
        if refs.is_empty() {
            continue;
        }
        let (gname, color, uuid) = group_info(b);
        group_field = Some(f.num);
        groups.push(G { name: gname.unwrap_or_else(|| "Group".into()), color, uuid, cues: refs });
    }
    let group_ids: HashMap<String, String> = groups.iter().filter_map(|g| g.uuid.clone().map(|u| (u, g.name.clone()))).collect();
    // Arrangements: name + uuids of groups.
    let mut arrangements = Vec::new();
    let mut arr_ids: HashMap<String, String> = HashMap::new();
    for f in &top {
        if Some(f.num) == cue_num || Some(f.num) == group_field {
            continue;
        }
        let Some(b) = bytes_of(f) else { continue };
        let Some(fs) = parse_msg(b) else { continue };
        let Some(aname) = direct_str(&fs, 2).filter(|s| !is_uuid(s)) else { continue };
        let refs: Vec<String> = fs.iter().filter(|x| x.num != 1).filter_map(bytes_of).filter_map(uuid_msg).filter_map(|u| group_ids.get(&u).cloned()).collect();
        if refs.is_empty() {
            continue;
        }
        if let Some(u) = fs.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(uuid_msg) {
            arr_ids.insert(u, aname.to_owned());
        }
        arrangements.push((aname.to_owned(), refs));
    }
    let active_arrangement = top.iter().filter_map(bytes_of).filter_map(uuid_msg).find_map(|u| arr_ids.get(&u).cloned());
    // Slides: groups in order, each with its cues; cues outside any group follow.
    let by_id: HashMap<String, usize> = cues.iter().enumerate().filter_map(|(i, (u, _, _))| u.clone().map(|u| (u, i))).collect();
    let mut used = vec![false; cues.len()];
    let mut slides = Vec::new();
    let make = |hits: &[TextHit], background: Option<[u8; 4]>, group: &str, color: Option<[u8; 3]>| -> PpSlide {
        let (on, off): (Vec<TextHit>, Vec<TextHit>) = hits.iter().cloned().partition(|h| h.bounds.is_some());
        let notes = off.iter().map(|h| h.rtf.text.clone()).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join("\n");
        PpSlide { group: group.to_owned(), color, texts: on, notes, background }
    };
    for g in &groups {
        for cid in &g.cues {
            if let Some(&i) = by_id.get(cid) {
                used[i] = true;
                slides.push(make(&cues[i].1, cues[i].2, &g.name, g.color));
            }
        }
    }
    for (i, (_, hits, bg)) in cues.iter().enumerate() {
        if !used[i] {
            slides.push(make(hits, *bg, "Slide", None));
        }
    }
    // `Background background = 8 { Color color = 1; …; bool is_enabled = 3 }`
    let background = top.iter().find(|f| f.num == 8).and_then(bytes_of).and_then(parse_msg).and_then(|bg| {
        let enabled = bg.iter().any(|x| x.num == 3 && varint_of(x) == Some(1));
        if !enabled {
            return None;
        }
        bg.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(rgba_of).filter(|c| c[3] > 0)
    });
    Some(PpPresentation { file_stem: file_stem.to_owned(), name, slides, arrangements, active_arrangement, background })
}

// ---------------------------------------------------------------------------
// Playlists
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum PpItem {
    Header(String),
    /// Item name + file stem of the referenced `.pro`.
    Presentation { name: String, stem: String },
}

#[derive(Clone, Debug)]
pub struct PpPlaylist {
    pub name: String,
    pub items: Vec<PpItem>,
}

fn pro_stem(s: &str) -> Option<String> {
    let decoded = percent_decode(s);
    let lower = decoded.to_lowercase();
    if !lower.ends_with(".pro") {
        return None;
    }
    let file = decoded.rsplit(['/', '\\']).next()?;
    Some(file[..file.len() - 4].to_owned())
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 0 && i + 2 <= bytes.len() - 1 {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn looks_like_path(s: &str) -> bool {
    s.contains("://") || s.contains('/') || s.contains('\\')
}

pub fn parse_playlists(bytes: &[u8]) -> Vec<PpPlaylist> {
    // Items attach to the nearest named ancestor that is not itself an item.
    fn walk(b: &[u8], depth: usize, current: &mut Vec<usize>, out: &mut Vec<PpPlaylist>) {
        if depth > 30 {
            return;
        }
        let Some(fields) = parse_msg(b) else { return };
        let name = direct_str(&fields, 2).filter(|s| !is_uuid(s) && !looks_like_path(s));
        let has_uuid = fields.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(uuid_msg).is_some();
        if let (Some(name), true) = (name, has_uuid) {
            let mut strings = Vec::new();
            all_strings(b, 0, &mut strings);
            let stem = strings.iter().find_map(|s| pro_stem(s));
            let has_path = strings.iter().any(|s| looks_like_path(s));
            let has_named_children = fields.iter().filter_map(bytes_of).any(|inner| named_with_uuid(inner, 0));
            if let Some(stem) = stem.filter(|_| !has_named_children) {
                if let Some(&pl) = current.last() {
                    out[pl].items.push(PpItem::Presentation { name: name.to_owned(), stem });
                }
                return;
            }
            if !has_path && !has_named_children {
                if let Some(&pl) = current.last() {
                    out[pl].items.push(PpItem::Header(name.to_owned()));
                }
                return;
            }
            if has_named_children {
                out.push(PpPlaylist { name: name.to_owned(), items: Vec::new() });
                current.push(out.len() - 1);
                for f in &fields {
                    if let Some(inner) = bytes_of(f) {
                        walk(inner, depth + 1, current, out);
                    }
                }
                current.pop();
                return;
            }
            return; // media / other item
        }
        for f in &fields {
            if let Some(inner) = bytes_of(f) {
                {
                    walk(inner, depth + 1, current, out);
                }
            }
        }
    }
    fn named_with_uuid(b: &[u8], depth: usize) -> bool {
        if depth > 3 {
            return false;
        }
        let Some(fields) = parse_msg(b) else { return false };
        let named = direct_str(&fields, 2).is_some_and(|s| !is_uuid(s) && !looks_like_path(s))
            && fields.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(uuid_msg).is_some();
        named || fields.iter().filter_map(bytes_of).any(|inner| named_with_uuid(inner, depth + 1))
    }
    let mut out = Vec::new();
    walk(bytes, 0, &mut Vec::new(), &mut out);
    // Keep playlists that hold items (folders become empty and are dropped).
    out.retain(|p| p.items.iter().any(|i| matches!(i, PpItem::Presentation { .. })));
    out
}

// ---------------------------------------------------------------------------
// Themes and configuration
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PpTheme {
    pub name: String,
    pub slides: Vec<PpThemeSlide>,
}

#[derive(Clone, Debug)]
pub struct PpThemeSlide {
    pub label: String,
    /// The text element that carries the theme's look.
    pub hit: TextHit,
    /// Background colour when the slide draws one (None = transparent).
    pub background: Option<[u8; 4]>,
    /// The slide's other elements, front first: further text boxes, and filled
    /// elements without text (e.g. a dimming rectangle) which become shapes.
    pub shapes: Vec<TextHit>,
}

/// `Slide { …; bool draws_background_color = 4; Color background_color = 5; … }` found
/// in a theme cue (the first nested message that has a `size = 6` and elements).
fn slide_background(b: &[u8]) -> Option<[u8; 4]> {
    fn find(b: &[u8], depth: usize) -> Option<Vec<Field<'_>>> {
        if depth > 4 {
            return None;
        }
        let f = parse_msg(b)?;
        let has_size = f.iter().any(|x| x.num == 6 && bytes_of(x).and_then(parse_msg).is_some_and(|s| s.iter().all(|v| f64_of(v).is_some())));
        if has_size && f.iter().any(|x| x.num == 1) {
            return Some(f);
        }
        f.iter().filter_map(bytes_of).find_map(|inner| find(inner, depth + 1))
    }
    let slide = find(b, 0)?;
    let draws = slide.iter().any(|x| x.num == 4 && varint_of(x) == Some(1));
    if !draws {
        return None;
    }
    slide.iter().find(|x| x.num == 5).and_then(bytes_of).and_then(rgba_of).filter(|c| c[3] > 0)
}

/// Splits a slide's on-canvas elements into its main text (the first element with
/// text) and the other elements worth keeping (front first): further text boxes,
/// and filled or picture/video boxes without text. Empty unfilled boxes are dropped.
fn split_hits(hits: &[TextHit]) -> Option<(TextHit, Vec<TextHit>)> {
    let main = hits.iter().position(|h| !h.rtf.text.trim().is_empty()).or(if hits.is_empty() { None } else { Some(0) })?;
    let others = hits
        .iter()
        .enumerate()
        .filter(|(j, h)| *j != main && (!h.rtf.text.trim().is_empty() || h.el.fill.is_some() || h.el.media.is_some()))
        .map(|(_, h)| h.clone())
        .collect();
    Some((hits[main].clone(), others))
}

pub fn parse_theme(bytes: &[u8], name: &str) -> Option<PpTheme> {
    let top = parse_msg(bytes)?;
    let mut slides = Vec::new();
    match richest_repeated(&top) {
        Some(n) => {
            for (i, f) in top.iter().filter(|f| f.num == n).enumerate() {
                let Some(b) = bytes_of(f) else { continue };
                let label = parse_msg(b).and_then(|fs| direct_str(&fs, 2).filter(|s| !is_uuid(s)).map(str::to_owned)).unwrap_or_else(|| format!("Slide {}", i + 1));
                let hits: Vec<TextHit> = text_hits(b).into_iter().filter(|h| h.bounds.is_some()).collect();
                let Some((hit, shapes)) = split_hits(&hits) else { continue };
                slides.push(PpThemeSlide { label, hit, background: slide_background(b), shapes });
            }
        }
        None => return None,
    }
    (!slides.is_empty()).then(|| PpTheme { name: name.to_owned(), slides })
}

/// Messages (texts), timers (name, countdown seconds) and screens (name, size).
#[derive(Clone, Debug, Default)]
pub struct PpConfig {
    pub messages: Vec<String>,
    pub timers: Vec<(String, Option<u32>)>,
    pub screens: Vec<(String, [u32; 2])>,
}

fn named_children(b: &[u8]) -> Vec<(String, Vec<Field<'_>>)> {
    fn walk<'a>(b: &'a [u8], depth: usize, out: &mut Vec<(String, Vec<Field<'a>>)>) {
        if depth > 12 {
            return;
        }
        let Some(fields) = parse_msg(b) else { return };
        let named = direct_str(&fields, 2).filter(|s| !is_uuid(s) && !looks_like_path(s));
        let has_uuid = fields.iter().find(|x| x.num == 1).and_then(bytes_of).and_then(uuid_msg).is_some();
        if let (Some(n), true) = (named, has_uuid) {
            out.push((n.to_owned(), fields));
            return;
        }
        for f in &fields {
            if let Some(inner) = bytes_of(f) {
                {
                    walk(inner, depth + 1, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(b, 0, &mut out);
    out
}

pub fn parse_config_file(bytes: &[u8], file_name: &str, cfg: &mut PpConfig) {
    let lower = file_name.to_lowercase();
    if lower.contains("message") {
        let hits = text_hits(bytes);
        if !hits.is_empty() {
            cfg.messages.extend(hits.into_iter().map(|h| h.rtf.text).filter(|t| !t.trim().is_empty()));
        } else {
            cfg.messages.extend(named_children(bytes).into_iter().map(|(n, _)| n));
        }
    } else if lower.contains("timer") || lower.contains("clock") {
        for (name, fields) in named_children(bytes) {
            fn find_secs(fields: &[Field], depth: usize) -> Option<u32> {
                for f in fields {
                    if let Some(v) = f64_of(f) {
                        if (1.0..=86_400.0).contains(&v) && v.fract() == 0.0 {
                            return Some(v as u32);
                        }
                    }
                    if depth < 4 {
                        if let Some(inner) = bytes_of(f).and_then(parse_msg) {
                            if let Some(s) = find_secs(&inner, depth + 1) {
                                return Some(s);
                            }
                        }
                    }
                }
                None
            }
            cfg.timers.push((name, find_secs(&fields, 0)));
        }
    } else if lower.contains("screen") || lower.contains("workspace") {
        const W: [u32; 10] = [800, 1024, 1280, 1366, 1600, 1680, 1920, 2560, 3840, 4096];
        for (name, fields) in named_children(bytes) {
            fn find_size(fields: &[Field], depth: usize) -> Option<[u32; 2]> {
                let nums: Vec<f64> = fields
                    .iter()
                    .filter_map(|f| match f.val {
                        Val::F64(v) => Some(f64::from_bits(v)),
                        Val::Varint(v) => Some(v as f64),
                        _ => None,
                    })
                    .collect();
                if nums.len() >= 2 {
                    let (w, h) = (nums[0], nums[1]);
                    if W.contains(&(w as u32)) && w.fract() == 0.0 && (240.0..=4320.0).contains(&h) && h.fract() == 0.0 && w > h {
                        return Some([w as u32, h as u32]);
                    }
                }
                if depth < 5 {
                    for f in fields {
                        if let Some(inner) = bytes_of(f).and_then(parse_msg) {
                            if let Some(s) = find_size(&inner, depth + 1) {
                                return Some(s);
                            }
                        }
                    }
                }
                None
            }
            if let Some(size) = find_size(&fields, 0) {
                if !cfg.screens.iter().any(|(n, _)| *n == name) {
                    cfg.screens.push((name, size));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Folder scan
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub root: PathBuf,
    /// (library name, presentations)
    pub libraries: Vec<(String, Vec<PpPresentation>)>,
    pub playlists: Vec<PpPlaylist>,
    pub themes: Vec<PpTheme>,
    pub config: PpConfig,
    /// Files that could not be read.
    pub problems: Vec<String>,
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files_under(&p, out, depth + 1);
        } else {
            out.push(p);
        }
    }
}

fn find_dir(root: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).find(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

/// The usual ProPresenter data folder on this computer, if it exists.
pub fn default_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    let p = home.join("Documents").join("ProPresenter");
    p.is_dir().then_some(p)
}

const MAX_FILE: u64 = 64 * 1024 * 1024;

fn read_small(p: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(p).ok()?;
    if meta.len() > MAX_FILE {
        return None;
    }
    std::fs::read(p).ok()
}

pub fn scan(root: &Path) -> Scan {
    let mut out = Scan { root: root.to_owned(), ..Default::default() };
    // Libraries/<name>/*.pro — or a folder of .pro files picked directly.
    let lib_root = find_dir(root, "Libraries");
    let mut lib_dirs: Vec<PathBuf> = match &lib_root {
        Some(l) => std::fs::read_dir(l).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default(),
        None => vec![root.to_owned()],
    };
    lib_dirs.sort();
    for dir in lib_dirs {
        let mut files = Vec::new();
        files_under(&dir, &mut files, 0);
        let mut pres = Vec::new();
        for f in files.iter().filter(|f| f.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pro"))) {
            let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("Presentation").to_owned();
            match read_small(f).and_then(|b| parse_presentation(&b, &stem)) {
                Some(p) => pres.push(p),
                None => out.problems.push(f.display().to_string()),
            }
        }
        if !pres.is_empty() {
            let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("Library").to_owned();
            out.libraries.push((name, pres));
        }
    }
    // Playlists
    if let Some(pd) = find_dir(root, "Playlists") {
        let mut files = Vec::new();
        files_under(&pd, &mut files, 0);
        for f in files {
            if let Some(b) = read_small(&f) {
                out.playlists.extend(parse_playlists(&b));
            }
        }
    }
    // Themes
    if let Some(td) = find_dir(root, "Themes") {
        let mut files = Vec::new();
        files_under(&td, &mut files, 0);
        for f in files {
            let Some(b) = read_small(&f) else { continue };
            let parent = f.parent().filter(|p| *p != td.as_path()).and_then(|p| p.file_name()).and_then(|n| n.to_str());
            let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("Theme");
            let name = parent.unwrap_or(stem);
            if let Some(mut t) = parse_theme(&b, name) {
                if let Some(dir) = f.parent() {
                    resolve_theme_media(&mut t, dir);
                }
                match out.themes.iter_mut().find(|x| x.name == t.name) {
                    Some(existing) => existing.slides.extend(t.slides),
                    None => out.themes.push(t),
                }
            }
        }
    }
    // Configuration
    if let Some(cd) = find_dir(root, "Configuration") {
        let mut files = Vec::new();
        files_under(&cd, &mut files, 0);
        for f in files {
            if let Some(b) = read_small(&f) {
                let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
                parse_config_file(&b, &name, &mut out.config);
            }
        }
    }
    out.config.messages.dedup();
    out
}

// ---------------------------------------------------------------------------
// Conversion to the app's model (ids left at 0)
// ---------------------------------------------------------------------------

const PP_W: f64 = 1920.0;
const PP_H: f64 = 1080.0;

/// Text style of a ProPresenter text element on a 1920×1080 canvas.
pub fn style_of(hit: &TextHit) -> TextStyle {
    let b = hit.bounds.unwrap_or([96.0, 76.0, 1728.0, 832.0]);
    // The RTF font name ("Gotham-Black") becomes the installed family/style when it is
    // installed; otherwise the name is kept so it works once the font is installed.
    let (font_family, font_style) = match &hit.rtf.font {
        Some(name) => crate::fonts::catalog()
            .and_then(|c| c.resolve(name, hit.rtf.bold, hit.rtf.italic))
            .unwrap_or_else(|| (name.clone(), String::new())),
        None => (String::new(), String::new()),
    };
    let installed = !font_family.is_empty() && crate::fonts::catalog().is_some_and(|c| c.lookup(&font_family).is_some());
    TextStyle {
        font_family,
        font_style,
        size: hit.rtf.size.unwrap_or(72.0),
        color: hit.rtf.color.map(|c| Rgba::rgb(c[0], c[1], c[2])).unwrap_or(Rgba::rgb(255, 255, 255)),
        shadow: false,
        align: hit.rtf.align.unwrap_or(TextAlign::Center),
        font: if hit.rtf.bold { FontFace::Bold } else { FontFace::Regular },
        // A real italic face replaces the slanted look.
        italic: hit.rtf.italic && !installed,
        box_rect: [(b[0] / PP_W) as f32, (b[1] / PP_H) as f32, (b[2] / PP_W) as f32, (b[3] / PP_H) as f32],
        valign: match hit.el.valign {
            Some(0) => VAlign::Top,
            Some(2) => VAlign::Bottom,
            _ => VAlign::Center,
        },
        box_fill: hit.el.fill.filter(|c| c[3] > 0).map(|c| Rgba(c)),
        opacity: hit.el.opacity.unwrap_or(1.0),
        uppercase: hit.el.caps == 1,
        transform: match hit.el.caps {
            2 => TextTransform::SmallCaps,
            3 | 4 => TextTransform::Title,
            _ => TextTransform::None,
        },
        ..TextStyle::default()
    }
}

const SONG_WORDS: [&str; 16] =
    ["verse", "chorus", "bridge", "pre", "tag", "intro", "outro", "ending", "refrain", "coro", "estrofa", "verso", "puente", "precoro", "estribillo", "final"];

pub fn to_presentation(p: &PpPresentation, library: &str) -> Presentation {
    let is_song = p.slides.iter().any(|s| {
        let g = s.group.to_lowercase();
        SONG_WORDS.iter().any(|w| g.starts_with(w))
    });
    let mut slides = Vec::new();
    for s in &p.slides {
        let split = split_hits(&s.texts);
        let main = split.as_ref().map(|(m, _)| m);
        let (elements, media_bg) = split.as_ref().map(|(_, others)| slide_content(others)).unwrap_or_default();
        slides.push(Slide {
            id: 0,
            text: main.map(|h| h.rtf.text.clone()).unwrap_or_default(),
            group: s.group.clone(),
            group_color: s.color.map(|c| Rgba::rgb(c[0], c[1], c[2])).unwrap_or_else(|| group_color(&s.group)),
            notes: s.notes.clone(),
            footer: String::new(),
            parallel: Vec::new(),
            // ProPresenter slides without a background are transparent: the theme or
            // whatever is on the background layer shows through.
            background: media_bg.or_else(|| s.background.map(|c| Background::Solid(Rgba(c)))),
            enabled: true,
            style: main.map(style_of),
            elements,
            text_build: BuildPair::default(),
        });
    }
    let arrangements = p.arrangements.iter().map(|(n, g)| Arrangement { id: 0, name: n.clone(), groups: g.clone() }).collect();
    Presentation {
        name: p.name.clone(),
        kind: if is_song { PresentationKind::Song } else { PresentationKind::Presentation },
        background: p.background.map(|c| Background::Solid(Rgba(c))),
        slides,
        folder: library.to_owned(),
        arrangements,
        ..Default::default()
    }
}

/// Media saved with an absolute path from another computer (or a moved folder) is
/// looked up next to the theme file using its relative path ("Assets/…").
///
/// The document's paths are never touched unless they are on a local drive
/// (checking a `\\host\share` path would already connect to that host), the
/// relative path must stay inside `dir`, and media that still points off this
/// computer is dropped.
pub fn resolve_theme_media(t: &mut PpTheme, dir: &Path) {
    for s in &mut t.slides {
        for h in std::iter::once(&mut s.hit).chain(s.shapes.iter_mut()) {
            let Some(m) = h.el.media.as_mut() else { continue };
            if crate::model::is_local_media_path(&m.path) && Path::new(&m.path).is_file() {
                continue;
            }
            let local = m
                .relative
                .as_deref()
                .and_then(|r| plain_relative(r).then(|| dir.join(r.replace('\\', "/"))))
                .or_else(|| Path::new(&m.path.replace('\\', "/")).file_name().map(|n| dir.join("Assets").join(n)));
            if let Some(p) = local.filter(|p| p.is_file()) {
                m.path = p.to_string_lossy().into_owned();
            }
            if !crate::model::is_local_media_path(&m.path) {
                h.el.media = None;
            }
        }
    }
}

/// A relative path made only of ordinary names ("Assets/bg.jpg"): no drive,
/// root, share or "..", so joining it to a folder stays inside that folder.
fn plain_relative(r: &str) -> bool {
    use std::path::Component;
    let r = r.replace('\\', "/");
    !r.is_empty() && Path::new(&r).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn media_background(m: &PpMedia) -> Background {
    if m.video {
        Background::Video { path: m.path.clone() }
    } else {
        Background::Image { path: m.path.clone() }
    }
}

/// A media element that fills the whole 1920×1080 canvas at full opacity.
fn covers_canvas(h: &TextHit) -> bool {
    let Some([x, y, w, h_]) = h.bounds else { return false };
    let tol = 4.0;
    x <= tol && y <= tol && x + w >= PP_W - tol && y + h_ >= PP_H - tol && h.el.opacity.unwrap_or(1.0) >= 0.999
}

/// Elements for a slide's further boxes (front first), plus the background taken
/// from a full-screen picture/video at the very back.
fn slide_content(shapes: &[TextHit]) -> (Vec<Element>, Option<Background>) {
    // A full-screen picture/video at the very back becomes the slide background.
    let mut shapes: Vec<&TextHit> = shapes.iter().collect();
    let media_bg = match shapes.last() {
        Some(h) if h.rtf.text.trim().is_empty() && covers_canvas(h) => h.el.media.as_ref().map(media_background),
        _ => None,
    };
    if media_bg.is_some() {
        shapes.pop();
    }
    let elements = shapes
        .into_iter()
        .map(|h| {
            if let (Some(m), true) = (&h.el.media, h.rtf.text.trim().is_empty()) {
                let mut style = style_of(h);
                style.uppercase = false;
                style.box_fill = None;
                let name = Path::new(&m.path.replace('\\', "/")).file_stem().and_then(|n| n.to_str()).unwrap_or("Media").to_owned();
                let source = if m.video { MediaSource::Video(m.path.clone()) } else { MediaSource::Image(m.path.clone()) };
                return Element { name: if h.el.name.is_empty() { name } else { h.el.name.clone() }, kind: ElementKind::Media { source }, style, ..Default::default() };
            }
            if !h.rtf.text.trim().is_empty() {
                return Element { name: if h.el.name.is_empty() { "Text".into() } else { h.el.name.clone() }, kind: ElementKind::Text, text: h.rtf.text.clone(), style: style_of(h), ..Default::default() };
            }
            let mut style = style_of(h);
            style.uppercase = false;
            Element {
                name: if h.el.name.is_empty() { "Rectangle".into() } else { h.el.name.clone() },
                kind: ElementKind::Shape { shape: ShapeKind::Rectangle, sides: 4 },
                style,
                ..Default::default()
            }
        })
        .collect();
    (elements, media_bg)
}

pub fn theme_to_presentation(t: &PpTheme) -> Presentation {
    let slides = t
        .slides
        .iter()
        .map(|ts| {
            let hit = &ts.hit;
            let (elements, media_bg) = slide_content(&ts.shapes);
            Slide {
                id: 0,
                text: if hit.rtf.text.trim().is_empty() { "Sample text".into() } else { hit.rtf.text.clone() },
                group: ts.label.clone(),
                group_color: Rgba::rgb(90, 90, 100),
                notes: String::new(),
                footer: String::new(),
                parallel: Vec::new(),
                // No background in ProPresenter = transparent (only the text shows).
                background: media_bg.or_else(|| ts.background.map(|c| Background::Solid(Rgba(c)))),
                enabled: true,
                style: Some(style_of(hit)),
                elements,
                text_build: BuildPair::default(),
            }
        })
        .collect();
    Presentation { name: t.name.clone(), kind: PresentationKind::Theme, background: None, slides, ..Default::default() }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    // --- tiny protobuf writer for building sample documents ---
    pub fn key(num: u32, wt: u8, out: &mut Vec<u8>) {
        put_varint(((num as u64) << 3) | wt as u64, out);
    }
    pub fn put_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
    }
    pub fn bytes(num: u32, b: &[u8]) -> Vec<u8> {
        let mut o = Vec::new();
        key(num, 2, &mut o);
        put_varint(b.len() as u64, &mut o);
        o.extend_from_slice(b);
        o
    }
    pub fn dbl(num: u32, v: f64) -> Vec<u8> {
        let mut o = Vec::new();
        key(num, 1, &mut o);
        o.extend_from_slice(&v.to_le_bytes());
        o
    }
    pub fn flt(num: u32, v: f32) -> Vec<u8> {
        let mut o = Vec::new();
        key(num, 5, &mut o);
        o.extend_from_slice(&v.to_le_bytes());
        o
    }
    pub fn uuid(num: u32, s: &str) -> Vec<u8> {
        bytes(num, &bytes(1, s.as_bytes()))
    }
    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        parts.concat()
    }
    pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<u8> {
        cat(&[bytes(1, &cat(&[dbl(1, x), dbl(2, y)])), bytes(2, &cat(&[dbl(1, w), dbl(2, h)]))])
    }
    /// A cue holding one text element (Element { uuid, name, bounds, …, text { rtf } }).
    pub fn cue(id: &str, rtf: &str, notes: &str) -> Vec<u8> {
        let element = cat(&[uuid(1, "AAAAAAAA-0000-0000-0000-000000000001"), bytes(2, b"Text"), bytes(3, &rect(160.0, 140.0, 1600.0, 800.0)), bytes(13, &bytes(5, rtf.as_bytes()))]);
        let slide = bytes(1, &bytes(1, &element));
        let mut pres_slide = bytes(1, &slide);
        if !notes.is_empty() {
            pres_slide.extend(bytes(2, &bytes(1, notes.as_bytes())));
        }
        let action = cat(&[uuid(1, "BBBBBBBB-0000-0000-0000-000000000001"), bytes(23, &bytes(2, &pres_slide))]);
        cat(&[uuid(1, id), bytes(10, &action)])
    }
    pub fn rtf(text: &str) -> String {
        format!("{{\\rtf1\\ansi{{\\fonttbl\\f0\\fnil Georgia-Bold;}}{{\\colortbl;\\red255\\green220\\blue0;}}\\pard\\qc\\f0\\fs120\\cf1\\b {text}}}")
    }
    pub fn group(id: &str, name: &str, rgb: [f32; 3], cues: &[&str]) -> Vec<u8> {
        let color = cat(&[flt(1, rgb[0]), flt(2, rgb[1]), flt(3, rgb[2]), flt(4, 1.0)]);
        let g = cat(&[uuid(1, id), bytes(2, name.as_bytes()), bytes(3, &color)]);
        let mut out = bytes(1, &g);
        for c in cues {
            out.extend(uuid(2, c));
        }
        out
    }
    const C1: &str = "11111111-0000-0000-0000-000000000001";
    const C2: &str = "11111111-0000-0000-0000-000000000002";
    const C3: &str = "11111111-0000-0000-0000-000000000003";
    const G1: &str = "22222222-0000-0000-0000-000000000001";
    const G2: &str = "22222222-0000-0000-0000-000000000002";
    const A1: &str = "33333333-0000-0000-0000-000000000001";

    fn varint_field(num: u32, v: u64) -> Vec<u8> {
        let mut o = Vec::new();
        key(num, 0, &mut o);
        put_varint(v, &mut o);
        o
    }

    /// Mirrors ProPresenter 7's stock "Custom" theme: a lower third with a black
    /// (94 % alpha) box on a transparent slide, and an ALL CAPS centred title over a
    /// 60 % black full-screen rectangle.
    #[test]
    fn theme_fill_caps_and_transparency() {
        let color = |r: f32, g: f32, b: f32, a: f32| cat(&[flt(1, r), flt(2, g), flt(3, b), flt(4, a)]);
        let element = |bounds: Vec<u8>, opacity: f64, fill: Vec<u8>, caps: u64, text: &str| {
            let attrs = cat(&[bytes(1, &bytes(1, b"Gotham-Black")), if caps > 0 { varint_field(2, caps) } else { Vec::new() }]);
            let txt = cat(&[bytes(3, &attrs), bytes(5, rtf(text).as_bytes()), varint_field(6, 1)]);
            cat(&[uuid(1, "AAAAAAAA-0000-0000-0000-000000000009"), bytes(3, &bounds), dbl(5, opacity), bytes(9, &fill), bytes(13, &txt)])
        };
        let slide = |els: &[Vec<u8>], name: &str| {
            let mut sl: Vec<u8> = els.iter().flat_map(|e| bytes(1, &bytes(1, e))).collect();
            sl.extend(bytes(5, &flt(4, 1.0)));
            sl.extend(bytes(6, &cat(&[dbl(1, 1920.0), dbl(2, 1080.0)])));
            bytes(3, &cat(&[bytes(1, &sl), bytes(2, name.as_bytes())]))
        };
        let lower = element(rect(110.0, 871.0, 1700.0, 163.0), 1.0, cat(&[bytes(1, &flt(4, 0.94)), varint_field(4, 1)]), 0, "Line 1");
        // Blue fill colour but disabled (no `enable`).
        let title = element(rect(240.0, 135.0, 1440.0, 810.0), 1.0, bytes(1, &color(0.1, 0.5, 1.0, 1.0)), 1, "Title");
        let dim = element(rect(0.0, 0.0, 1920.0, 1080.0), 0.6, cat(&[bytes(1, &flt(4, 1.0)), varint_field(4, 1)]), 0, "");
        let verse = element(rect(100.0, 400.0, 1700.0, 400.0), 1.0, Vec::new(), 0, "Texto del versículo");
        let label = element(rect(400.0, 180.0, 1100.0, 200.0), 1.0, Vec::new(), 0, "LIBRO NN");
        let file = cat(&[slide(&[lower], "Low Third"), slide(&[title, dim], "Centered"), slide(&[verse, label], "Verse")]);

        let t = parse_theme(&file, "Custom").expect("theme");
        assert_eq!(t.slides.len(), 3);
        let p = theme_to_presentation(&t);
        assert!(p.background.is_none());
        let s0 = &p.slides[0];
        assert!(s0.background.is_none(), "no background drawn = transparent");
        let st0 = s0.style.as_ref().unwrap();
        assert_eq!(st0.box_fill, Some(Rgba([0, 0, 0, 240])));
        assert!(!st0.uppercase);
        assert!(s0.elements.is_empty());

        let s1 = &p.slides[1];
        assert_eq!(s1.text, "Title");
        let st1 = s1.style.as_ref().unwrap();
        assert!(st1.uppercase);
        assert_eq!(st1.box_fill, None, "disabled fill is ignored");
        assert_eq!(s1.elements.len(), 1);
        let rect_el = &s1.elements[0];
        assert!(matches!(rect_el.kind, ElementKind::Shape { shape: ShapeKind::Rectangle, .. }));
        assert_eq!(rect_el.style.box_fill, Some(Rgba([0, 0, 0, 255])));
        assert!((rect_el.style.opacity - 0.6).abs() < 1e-4);
        assert_eq!(st1.valign, VAlign::Center);
        // A second text box is kept as a text element, not dropped.
        let s2 = &p.slides[2];
        assert_eq!(s2.text, "Texto del versículo");
        assert_eq!(s2.elements.len(), 1);
        assert!(matches!(s2.elements[0].kind, ElementKind::Text));
        assert_eq!(s2.elements[0].text, "LIBRO NN");
    }

    #[test]
    fn rtf_keeps_leading_line_break() {
        let r = parse_rtf(r"{\rtf1\ansi\pard\qc\fs80 \par RESALTADO\par}");
        assert_eq!(r.text, "\nRESALTADO");
    }

    /// A full-screen picture at the back of a theme slide becomes its background;
    /// a smaller video stays a media element.
    #[test]
    fn theme_media_fills() {
        let media = |path: &str, video: bool| {
            let url = cat(&[bytes(1, path.as_bytes()), bytes(4, &cat(&[varint_field(1, 12), bytes(2, b"Assets/x")]))]);
            let kind = if video { bytes(6, &[]) } else { bytes(5, &[]) };
            cat(&[bytes(9, &cat(&[bytes(3, &cat(&[uuid(1, "CCCCCCCC-0000-0000-0000-000000000001"), bytes(2, &url), kind])), varint_field(4, 1)]))])
        };
        let el = |r: Vec<u8>, fill: Vec<u8>, text: &str| cat(&[uuid(1, "AAAAAAAA-0000-0000-0000-000000000009"), bytes(3, &r), dbl(5, 1.0), fill, bytes(13, &bytes(5, rtf(text).as_bytes()))]);
        let verse = el(rect(100.0, 100.0, 1700.0, 800.0), Vec::new(), "Juan 3:16");
        let clip = el(rect(1500.0, 50.0, 300.0, 200.0), media("C:/x/clip.mp4", true), "");
        let pic = el(rect(0.0, 0.5, 1920.0, 1080.0), media("C:/x/fondo.jpg", false), "");
        let mut sl: Vec<u8> = [verse, clip, pic].iter().flat_map(|e| bytes(1, &bytes(1, e))).collect();
        sl.extend(bytes(6, &cat(&[dbl(1, 1920.0), dbl(2, 1080.0)])));
        let file = bytes(3, &cat(&[bytes(1, &sl), bytes(2, b"Biblia")]));
        let p = theme_to_presentation(&parse_theme(&file, "T").unwrap());
        let s = &p.slides[0];
        assert_eq!(s.background, Some(Background::Image { path: "C:/x/fondo.jpg".into() }));
        assert_eq!(s.elements.len(), 1);
        assert!(matches!(&s.elements[0].kind, ElementKind::Media { source: MediaSource::Video(v) } if v == "C:/x/clip.mp4"));
    }

    #[test]
    fn theme_text_styles_apply_in_order() {
        let st = |size: f32| TextStyle { size, ..TextStyle::default() };
        let text = |s: &str| Element { text: s.into(), style: st(10.0), ..Default::default() };
        let shape = Element { kind: ElementKind::Shape { shape: ShapeKind::Rectangle, sides: 4 }, style: st(10.0), ..Default::default() };
        let mut els = vec![text("a"), shape, text("b"), text("c")];
        apply_extra_text_styles(&mut els, &[st(20.0), st(30.0)]);
        assert_eq!(els.iter().map(|e| e.style.size).collect::<Vec<_>>(), vec![20.0, 10.0, 30.0, 10.0]);
    }

    pub fn sample_pro() -> Vec<u8> {
        let rtf_notes = "{\\rtf1\\ansi Saludar}";
        cat(&[
            uuid(2, "99999999-0000-0000-0000-000000000001"),
            bytes(3, "Cuán Grande Es Él".as_bytes()),
            uuid(10, A1),
            bytes(11, &cat(&[uuid(1, A1), bytes(2, b"Short"), uuid(3, G2), uuid(3, G1), uuid(3, G2)])),
            bytes(12, &group(G1, "Verse 1", [0.0, 0.4, 0.8], &[C1, C2])),
            bytes(12, &group(G2, "Chorus", [0.8, 0.1, 0.35], &[C3])),
            bytes(13, &cue(C1, &rtf("Se\\'f1or mi Dios"), rtf_notes)),
            bytes(13, &cue(C2, &rtf("al contemplar\\par los cielos"), "")),
            bytes(13, &cue(C3, &rtf("Cu\\u225?n grande es \\u201?l"), "")),
        ])
    }

    #[test]
    fn rtf_basics() {
        let r = parse_rtf(&rtf("Se\\'f1or\\par mi \\u8212?Dios"));
        assert_eq!(r.text, "Señor\nmi —Dios");
        assert_eq!(r.size, Some(60.0));
        assert_eq!(r.color, Some([255, 220, 0]));
        assert!(r.bold);
        assert_eq!(r.align, Some(TextAlign::Center));
        assert_eq!(r.font.as_deref(), Some("Georgia-Bold"));
        let r = parse_rtf("{\\rtf1\\ansi{\\fonttbl{\\f0\\fnil\\fcharset0 Helvetica;}{\\f1\\fnil\\fcharset0 Gotham-Black;}}\\f1\\fs120 A Dios}");
        assert_eq!(r.text, "A Dios");
        assert_eq!(r.font.as_deref(), Some("Gotham-Black"));
    }

    #[test]
    fn presentation() {
        let p = parse_presentation(&sample_pro(), "file").unwrap();
        assert_eq!(p.name, "Cuán Grande Es Él");
        assert_eq!(p.slides.len(), 3);
        assert_eq!(p.slides[0].group, "Verse 1");
        assert_eq!(p.slides[0].texts[0].rtf.text, "Señor mi Dios");
        assert_eq!(p.slides[0].notes, "Saludar");
        assert_eq!(p.slides[1].texts[0].rtf.text, "al contemplar\nlos cielos");
        assert_eq!(p.slides[2].group, "Chorus");
        assert_eq!(p.slides[2].texts[0].rtf.text, "Cuán grande es Él");
        assert_eq!(p.slides[2].color, Some([204, 26, 89]));
        assert_eq!(p.slides[0].texts[0].bounds, Some([160.0, 140.0, 1600.0, 800.0]));
        assert_eq!(p.arrangements, vec![("Short".into(), vec!["Chorus".into(), "Verse 1".into(), "Chorus".into()])]);
        assert_eq!(p.active_arrangement.as_deref(), Some("Short"));
        let m = to_presentation(&p, "Canciones");
        assert_eq!(m.kind, PresentationKind::Song);
        assert_eq!(m.folder, "Canciones");
        assert!((m.slides[0].style.as_ref().unwrap().box_rect[0] - 160.0 / 1920.0).abs() < 1e-5);
        // No background in the file: no black background added.
        assert!(m.background.is_none());
        assert!(m.slides.iter().all(|s| s.background.is_none()));
    }

    pub fn sample_playlist() -> Vec<u8> {
        let item = |id: &str, name: &str, url: Option<&str>| {
            let mut v = cat(&[uuid(1, id), bytes(2, name.as_bytes())]);
            if let Some(u) = url {
                v.extend(bytes(8, &bytes(1, &bytes(1, u.as_bytes()))));
            }
            v
        };
        let items = cat(&[
            bytes(1, &item("44444444-0000-0000-0000-000000000001", "Alabanza", None)),
            bytes(1, &item("44444444-0000-0000-0000-000000000002", "Cuán Grande Es Él", Some("file:///C:/Users/x/Documents/ProPresenter/Libraries/Canciones/Cu%C3%A1n%20Grande.pro"))),
        ]);
        let playlist = cat(&[uuid(1, "55555555-0000-0000-0000-000000000001"), bytes(2, b"Domingo"), bytes(13, &items)]);
        let folder = cat(&[uuid(1, "55555555-0000-0000-0000-000000000002"), bytes(2, b"Servicios"), bytes(12, &bytes(1, &playlist))]);
        let root = cat(&[uuid(1, "55555555-0000-0000-0000-000000000003"), bytes(2, b"Library"), bytes(12, &bytes(1, &folder))]);
        bytes(3, &root)
    }

    #[test]
    fn playlists() {
        let pls = parse_playlists(&sample_playlist());
        assert_eq!(pls.len(), 1);
        assert_eq!(pls[0].name, "Domingo");
        assert_eq!(pls[0].items, vec![PpItem::Header("Alabanza".into()), PpItem::Presentation { name: "Cuán Grande Es Él".into(), stem: "Cuán Grande".into() }]);
    }

    /// Writes a small ProPresenter-style folder to `shots/pp7` and scans it.
    #[test]
    fn scan_sample_folder() {
        let root = Path::new("shots").join("pp7");
        let _ = std::fs::remove_dir_all(&root);
        let w = |rel: &str, b: &[u8]| {
            let f = root.join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap();
        };
        w("Libraries/Canciones/Cuán Grande.pro", &sample_pro());
        let second = cat(&[
            bytes(3, b"Bienvenida"),
            bytes(13, &cue("66666666-0000-0000-0000-000000000001", &rtf("Bienvenidos"), "")),
            bytes(13, &cue("66666666-0000-0000-0000-000000000002", &rtf("Anuncios"), "")),
        ]);
        w("Libraries/Servicio/Bienvenida.pro", &second);
        w("Playlists/Playlists", &sample_playlist());
        let theme_slide = |id: &str, name: &str, text: &str| cat(&[bytes(2, name.as_bytes()), cue(id, &rtf(text), "")]);
        let theme = cat(&[
            bytes(5, &theme_slide("77777777-0000-0000-0000-000000000001", "Letras", "Texto de la letra")),
            bytes(5, &theme_slide("77777777-0000-0000-0000-000000000002", "Título", "Título")),
        ]);
        w("Themes/Iglesia/Theme", &theme);
        let msg = cat(&[uuid(1, "88888888-0000-0000-0000-000000000001"), bytes(2, b"Parking"), bytes(3, &bytes(1, rtf("Auto mal estacionado").as_bytes()))]);
        w("Configuration/Messages", &bytes(1, &msg));
        let timer = cat(&[uuid(1, "88888888-0000-0000-0000-000000000002"), bytes(2, b"Cuenta regresiva"), bytes(4, &dbl(1, 300.0))]);
        w("Configuration/Timers", &bytes(1, &timer));
        let screen = cat(&[uuid(1, "88888888-0000-0000-0000-000000000003"), bytes(2, b"Proyector"), bytes(5, &cat(&[dbl(1, 1920.0), dbl(2, 1080.0)]))]);
        w("Configuration/Screens", &bytes(1, &screen));

        let s = scan(&root);
        assert_eq!(s.libraries.iter().map(|(n, p)| (n.as_str(), p.len())).collect::<Vec<_>>(), vec![("Canciones", 1), ("Servicio", 1)]);
        assert_eq!(s.libraries[1].1[0].slides.len(), 2);
        assert_eq!(s.playlists.len(), 1);
        assert_eq!(s.themes.len(), 1);
        assert_eq!(s.themes[0].name, "Iglesia");
        assert_eq!(s.themes[0].slides.len(), 2);
        assert_eq!(s.config.messages, vec!["Auto mal estacionado".to_string()]);
        assert_eq!(s.config.timers, vec![("Cuenta regresiva".to_string(), Some(300))]);
        assert_eq!(s.config.screens, vec![("Proyector".to_string(), [1920, 1080])]);
        assert!(s.problems.is_empty(), "{:?}", s.problems);
    }
}

#[cfg(test)]
mod media_path_tests {
    use super::*;

    fn theme_with(path: &str, relative: Option<&str>) -> PpTheme {
        let el = ElementProps { media: Some(PpMedia { path: path.into(), relative: relative.map(Into::into), video: false }), ..Default::default() };
        let hit = TextHit { rtf: RtfText::default(), bounds: None, el };
        PpTheme { name: "t".into(), slides: vec![PpThemeSlide { label: "s".into(), hit, background: None, shapes: Vec::new() }] }
    }

    fn media(t: &PpTheme) -> Option<&PpMedia> {
        t.slides[0].hit.el.media.as_ref()
    }

    /// Network-share and "../" media from a shared theme are dropped (never
    /// joined or checked); plain relative media next to the theme still works.
    #[test]
    fn theme_media_stays_local() {
        let root = std::env::temp_dir().join(format!("lumen_pp_media_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Themes");
        std::fs::create_dir_all(dir.join("Assets")).unwrap();
        std::fs::write(dir.join("Assets").join("bg.jpg"), b"x").unwrap();
        std::fs::write(root.join("outside.jpg"), b"x").unwrap();

        // Relative "Assets/bg.jpg" next to the theme: resolved.
        let mut t = theme_with("/Users/someone/Assets/bg.jpg", Some("Assets/bg.jpg"));
        resolve_theme_media(&mut t, &dir);
        assert_eq!(media(&t).map(|m| Path::new(&m.path).to_path_buf()), Some(dir.join("Assets/bg.jpg")));

        // "..\outside.jpg" may not leave the theme folder: dropped.
        let mut t = theme_with("/Users/someone/outside.jpg", Some(r"..\outside.jpg"));
        resolve_theme_media(&mut t, &dir);
        assert!(media(&t).is_none());

        // UNC path and UNC relative value: dropped. (With a non-routable name and
        // no matching file in Assets, nothing is found locally either way.)
        let mut t = theme_with(r"\\lumen-test.invalid\share\nothere.jpg", Some(r"\\lumen-test.invalid\share\nothere.jpg"));
        resolve_theme_media(&mut t, &dir);
        assert!(media(&t).is_none());

        // Web address: dropped.
        let mut t = theme_with("http://lumen-test.invalid/nothere.jpg", None);
        resolve_theme_media(&mut t, &dir);
        assert!(media(&t).is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_relative_only() {
        assert!(plain_relative("Assets/bg.jpg"));
        assert!(plain_relative(r"Assets\bg.jpg"));
        assert!(!plain_relative("../bg.jpg"));
        assert!(!plain_relative(r"Assets\..\..\bg.jpg"));
        assert!(!plain_relative(r"\\host\share\bg.jpg"));
        assert!(!plain_relative(r"C:\bg.jpg"));
        assert!(!plain_relative("/abs/bg.jpg"));
        assert!(!plain_relative(""));
    }
}
