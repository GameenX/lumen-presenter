//! Song import from plain lyrics text (clipboard or .txt).
//!
//! Recognises group headers in several common forms and languages:
//! `[Verse 1]`, `Verse 1`, `Verse 1:`, `CHORUS`, `Coro`, `Estrofa 2`, `Puente`,
//! `Pre-Chorus`, `Precoro`, `Tag`, `Intro`, `Outro`, `Final`, `Bridge x2`…
//! Each blank-line-separated paragraph becomes one slide in the current group.
//! A first line followed by a blank line is used as the title when the text
//! also contains group headers (the common "Title / blank / Verse 1" layout).

/// Words that start a group header (lower-case, compared on the first word).
const GROUP_WORDS: [&str; 26] = [
    "verse", "chorus", "pre-chorus", "prechorus", "pre", "bridge", "tag", "intro", "outro", "ending", "interlude",
    "refrain", "hook", "vamp", "coda", "instrumental", "verso", "estrofa", "coro", "precoro", "pre-coro", "puente",
    "final", "estribillo", "puente.", "solo",
];

/// Normalise a possible header line; returns the group name if it is one.
pub fn group_header(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.chars().count() > 32 {
        return None;
    }
    if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
        return Some(tidy(&t[1..t.len() - 1]));
    }
    if t.starts_with('(') && t.ends_with(')') {
        return None; // "(x2)" style notes are lyrics annotations, not groups
    }
    let core = t.trim_end_matches(':').trim();
    let lower = core.to_lowercase();
    let first = lower.split(|c: char| c.is_whitespace() || c.is_ascii_digit()).next().unwrap_or("");
    if !GROUP_WORDS.contains(&first) {
        return None;
    }
    // The rest may only be a number, "x2"/"2x" repeats or short qualifiers.
    let rest = lower[first.len()..].trim();
    let ok_rest = rest.is_empty()
        || rest.split_whitespace().all(|w| {
            w.chars().all(|c| c.is_ascii_digit())
                || (w.starts_with('x') && w[1..].chars().all(|c| c.is_ascii_digit()))
                || (w.ends_with('x') && w[..w.len() - 1].chars().all(|c| c.is_ascii_digit()))
                || ["a", "b", "1a", "1b", "final", "last", "end"].contains(&w)
        });
    if !ok_rest || (first == "pre" && rest.is_empty()) || (first == "final" && t.ends_with('.')) {
        return None;
    }
    Some(tidy(core))
}

/// "VERSE 1" → "Verse 1", "coro x2" → "Coro".
fn tidy(s: &str) -> String {
    let words: Vec<String> = s
        .split_whitespace()
        .filter(|w| {
            let l = w.to_lowercase();
            !((l.starts_with('x') && l.len() > 1 && l[1..].chars().all(|c| c.is_ascii_digit()))
                || (l.ends_with('x') && l.len() > 1 && l[..l.len() - 1].chars().all(|c| c.is_ascii_digit())))
        })
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect();
    let out = words.join(" ");
    if out.is_empty() { s.trim().to_owned() } else { out }
}

/// A parsed song: title (if found) and (text, group) slides.
pub struct ParsedSong {
    pub title: Option<String>,
    pub slides: Vec<(String, String)>,
}

/// How slides are split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    /// Blank line between paragraphs.
    Paragraph,
    /// Every line.
    Line,
}

impl Delimiter {
    pub fn label(self) -> &'static str {
        match self {
            Delimiter::Paragraph => "Paragraph Break",
            Delimiter::Line => "Line Break",
        }
    }
}

pub fn parse_song(text: &str) -> ParsedSong {
    parse_song_with(text, Delimiter::Paragraph, 1)
}

/// Parse lyrics; `per_slide` delimited units are joined into one slide
/// (never across a group header).
pub fn parse_song_with(text: &str, delim: Delimiter, per_slide: usize) -> ParsedSong {
    let per = per_slide.max(1);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let has_headers = lines.iter().any(|l| group_header(l).is_some());
    // Title: a single first line, then a blank line, in a text that has headers.
    let mut start = 0;
    let mut title = None;
    if let Some(f) = lines.iter().position(|l| !l.trim().is_empty()) {
        let next_blank = lines.get(f + 1).is_none_or(|l| l.trim().is_empty());
        if has_headers && next_blank && group_header(lines[f]).is_none() {
            title = Some(lines[f].trim().to_owned());
            start = f + 1;
        }
    }
    // Sections: (group, paragraphs of lines).
    let mut sections: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    let first_group = if has_headers { "Verse 1" } else { "Slide" };
    sections.push((first_group.to_owned(), vec![Vec::new()]));
    for line in &lines[start..] {
        let t = line.trim();
        if let Some(g) = group_header(t) {
            sections.push((g, vec![Vec::new()]));
        } else if t.is_empty() {
            let paras = &mut sections.last_mut().expect("non-empty").1;
            if paras.last().is_some_and(|p| !p.is_empty()) {
                paras.push(Vec::new());
            }
        } else {
            sections.last_mut().expect("non-empty").1.last_mut().expect("non-empty").push(t.to_owned());
        }
    }
    let mut slides = Vec::new();
    for (group, paras) in sections {
        let units: Vec<String> = match delim {
            Delimiter::Paragraph => paras.into_iter().filter(|p| !p.is_empty()).map(|p| p.join("\n")).collect(),
            Delimiter::Line => paras.into_iter().flatten().collect(),
        };
        for chunk in units.chunks(per) {
            slides.push((chunk.join("\n"), group.clone()));
        }
    }
    ParsedSong { title, slides }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        assert_eq!(group_header("Verse 1:").as_deref(), Some("Verse 1"));
        assert_eq!(group_header("CHORUS").as_deref(), Some("Chorus"));
        assert_eq!(group_header("[Puente]").as_deref(), Some("Puente"));
        assert_eq!(group_header("Coro x2").as_deref(), Some("Coro"));
        assert_eq!(group_header("Estrofa 2").as_deref(), Some("Estrofa 2"));
        assert_eq!(group_header("Verse of my heart"), None);
        assert_eq!(group_header("Coro de ángeles cantan"), None);
        assert_eq!(group_header("(x2)"), None);
    }

    #[test]
    fn song() {
        let s = parse_song("Amazing Grace\n\nVerse 1\nLine a\nLine b\n\nLine c\n\nCHORUS:\nLine d\n");
        assert_eq!(s.title.as_deref(), Some("Amazing Grace"));
        assert_eq!(s.slides.len(), 3);
        assert_eq!(s.slides[1], ("Line c".into(), "Verse 1".into()));
        assert_eq!(s.slides[2], ("Line d".into(), "Chorus".into()));
        let plain = parse_song("one\ntwo\n\nthree");
        assert!(plain.title.is_none());
        assert_eq!(plain.slides.len(), 2);
        let lines = parse_song_with("a\nb\nc\n\nd", Delimiter::Line, 2);
        assert_eq!(lines.slides.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), vec!["a\nb", "c\nd"]);
        let paras = parse_song_with("Verse 1\na\n\nb\n\nc\nChorus\nd", Delimiter::Paragraph, 2);
        assert_eq!(paras.slides.len(), 3);
        assert_eq!(paras.slides[0].0, "a\nb");
    }
}
