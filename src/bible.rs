//! Bible engine — unified intermediate model + pluggable importers.
//!
//! Every supported file format is parsed by an implementation of
//! [`BibleImporter`] into the same canonical model
//! ([`BibleTranslation`] → [`Book`] → [`Chapter`] → [`Verse`]). The store
//! persists that model in SQLite (indexed by translation/book/chapter/verse),
//! and the UI keeps translations in memory for instant live lookup.
//!
//! Supported formats (auto-detected; for plain text the layout that yields
//! the most verses wins):
//!
//! | Importer            | Formats                                                          |
//! |---------------------|------------------------------------------------------------------|
//! | [`LineImporter`]    | `Book Ch:Vs Text` lines; TSV / `|` / `;` columns `Book Ch Vs Text`; book/chapter blocks |
//! | [`XmlImporter`]     | Zefania XML, OpenSong XML, Beblia-style `<book><chapter><verse>` XML |
//! | [`OsisImporter`]    | OSIS XML (container and milestone verses)                        |
//! | [`UsfmImporter`]    | USFM (`\id`, `\h`, `\c`, `\v`, footnotes/markup stripped)        |
//!
//! Book names that are not recognised (other languages) are mapped by their
//! order in the file; the translation keeps its own names for display and
//! reference look-up.

use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("no verses could be recognised in this file")]
    NoVerses,
    #[error("this file is not in a supported Bible format")]
    UnknownFormat,
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
}

// ---------------------------------------------------------------------------
// Canonical model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Verse {
    pub number: u16,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub number: u16,
    /// Sorted by verse number.
    pub verses: Vec<Verse>,
}

impl Chapter {
    pub fn verse(&self, n: u16) -> Option<&Verse> {
        self.verses
            .binary_search_by_key(&n, |v| v.number)
            .ok()
            .map(|i| &self.verses[i])
    }
    pub fn last_verse(&self) -> u16 {
        self.verses.last().map(|v| v.number).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    /// Canonical number 1–66 (higher for extra books).
    pub number: u16,
    pub name: String,
    /// Sorted by chapter number.
    pub chapters: Vec<Chapter>,
}

impl Book {
    pub fn chapter(&self, n: u16) -> Option<&Chapter> {
        self.chapters
            .binary_search_by_key(&n, |c| c.number)
            .ok()
            .map(|i| &self.chapters[i])
    }
    pub fn verse_count(&self) -> usize {
        self.chapters.iter().map(|c| c.verses.len()).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BibleTranslation {
    /// Database id (0 until stored).
    pub id: i64,
    pub name: String,
    pub abbrev: String,
    /// Sorted by book number.
    pub books: Vec<Book>,
    /// Set by importers when the file named its books only by number or id
    /// (e.g. `<BIBLEBOOK bnumber="1">`), so a language has to be picked.
    pub generic_names: bool,
}

impl BibleTranslation {
    pub fn book(&self, number: u16) -> Option<&Book> {
        self.books
            .binary_search_by_key(&number, |b| b.number)
            .ok()
            .map(|i| &self.books[i])
    }
    pub fn verse(&self, book: u16, chapter: u16, verse: u16) -> Option<&str> {
        self.book(book)?
            .chapter(chapter)?
            .verse(verse)
            .map(|v| v.text.as_str())
    }
    /// Verses in an inclusive range (end clamped to the chapter).
    pub fn range(&self, r: &VerseRef) -> Vec<&Verse> {
        match self.book(r.book).and_then(|b| b.chapter(r.chapter)) {
            Some(c) => c
                .verses
                .iter()
                .filter(|v| v.number >= r.start && v.number <= r.end)
                .collect(),
            None => Vec::new(),
        }
    }
    pub fn verse_count(&self) -> usize {
        self.books.iter().map(Book::verse_count).sum()
    }
    pub fn book_name(&self, number: u16) -> String {
        self.book(number)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| canonical_name(number).to_owned())
    }

    /// Find a book by user input: own names, canonical names/abbreviations, then prefixes.
    pub fn find_book(&self, input: &str) -> Option<u16> {
        let n = normalize(input);
        if n.is_empty() {
            return None;
        }
        if let Some(b) = self.books.iter().find(|b| normalize(&b.name) == n) {
            return Some(b.number);
        }
        if let Some(b) = canonical_book(input) {
            return Some(b);
        }
        if let Some(b) = self
            .books
            .iter()
            .find(|b| normalize(&b.name).starts_with(&n))
        {
            return Some(b.number);
        }
        for (i, entry) in BOOKS.iter().enumerate() {
            if normalize(entry.split('|').next().unwrap_or("")).starts_with(&n) {
                return Some(i as u16 + 1);
            }
        }
        None
    }

    /// Case-insensitive phrase search; at most `limit` hits.
    pub fn search(&self, query: &str, limit: usize) -> Vec<(VerseRef, String)> {
        let q = query.trim().to_lowercase();
        let mut out = Vec::new();
        if q.chars().count() < 2 {
            return out;
        }
        for b in &self.books {
            for c in &b.chapters {
                for v in &c.verses {
                    if v.text.to_lowercase().contains(&q) {
                        out.push((
                            VerseRef {
                                book: b.number,
                                chapter: c.number,
                                start: v.number,
                                end: v.number,
                            },
                            v.text.clone(),
                        ));
                        if out.len() >= limit {
                            return out;
                        }
                    }
                }
            }
        }
        out
    }
}

/// Canonical 66-book order with common English abbreviations (incl. OSIS ids).
pub const BOOKS: [&str; 66] = [
    "Genesis|gen|ge|gn",
    "Exodus|exo|ex|exod",
    "Leviticus|lev|le|lv",
    "Numbers|num|nu|nm|nb",
    "Deuteronomy|deut|dt|deu",
    "Joshua|josh|jos|jsh",
    "Judges|judg|jdg|jg|jdgs",
    "Ruth|rth|ru|rut",
    "1 Samuel|1sam|1sa|1sm",
    "2 Samuel|2sam|2sa|2sm",
    "1 Kings|1kgs|1ki|1kin|1kings",
    "2 Kings|2kgs|2ki|2kin|2kings",
    "1 Chronicles|1chr|1ch|1chron",
    "2 Chronicles|2chr|2ch|2chron",
    "Ezra|ezr",
    "Nehemiah|neh|ne",
    "Esther|esth|est|es",
    "Job|jb",
    "Psalms|ps|psa|psalm|pss|psm",
    "Proverbs|prov|pr|prv|pro",
    "Ecclesiastes|eccl|ecc|ec|qoh",
    "Song of Solomon|song|sos|so|songofsongs|canticles|sng",
    "Isaiah|isa|is",
    "Jeremiah|jer|je|jr",
    "Lamentations|lam|la",
    "Ezekiel|ezek|eze|ezk",
    "Daniel|dan|da|dn",
    "Hosea|hos|ho",
    "Joel|jl|joe|jol",
    "Amos|am|amo",
    "Obadiah|obad|ob|oba",
    "Jonah|jon|jnh",
    "Micah|mic|mc",
    "Nahum|nah|na|nam",
    "Habakkuk|hab|hb",
    "Zephaniah|zeph|zep|zp",
    "Haggai|hag|hg",
    "Zechariah|zech|zec|zc",
    "Malachi|mal|ml",
    "Matthew|matt|mt|mat",
    "Mark|mrk|mk|mr|mar",
    "Luke|luk|lk",
    "John|jn|jhn|joh",
    "Acts|act|ac",
    "Romans|rom|ro|rm",
    "1 Corinthians|1cor|1co",
    "2 Corinthians|2cor|2co",
    "Galatians|gal|ga",
    "Ephesians|eph|ephes",
    "Philippians|phil|php|pp",
    "Colossians|col",
    "1 Thessalonians|1thess|1th|1thes",
    "2 Thessalonians|2thess|2th|2thes",
    "1 Timothy|1tim|1ti",
    "2 Timothy|2tim|2ti",
    "Titus|tit",
    "Philemon|philem|phm|phlm",
    "Hebrews|heb|he",
    "James|jas|jm|jam",
    "1 Peter|1pet|1pe|1pt",
    "2 Peter|2pet|2pe|2pt",
    "1 John|1jn|1jhn|1jo|1joh",
    "2 John|2jn|2jhn|2jo|2joh",
    "3 John|3jn|3jhn|3jo|3joh",
    "Jude|jud|jd",
    "Revelation|rev|re|rv|apocalypse|revelations",
];

/// Languages whose book names can be applied to a translation with generic names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookLanguage {
    English,
    Spanish,
}

impl BookLanguage {
    pub const ALL: [BookLanguage; 2] = [BookLanguage::English, BookLanguage::Spanish];
    pub fn label(self) -> &'static str {
        match self {
            BookLanguage::English => "English",
            BookLanguage::Spanish => "Español",
        }
    }
    /// Name of a canonical book (1–66) in this language.
    pub fn book_name(self, book: u16) -> Option<&'static str> {
        let i = (book as usize).checked_sub(1)?;
        match self {
            BookLanguage::English => BOOKS.get(i).and_then(|s| s.split('|').next()),
            BookLanguage::Spanish => BOOKS_ES.get(i).copied(),
        }
    }
}

/// Rename every canonical book (1–66) to its name in `lang`; extra books keep theirs.
pub fn apply_book_names(t: &mut BibleTranslation, lang: BookLanguage) {
    for b in &mut t.books {
        if let Some(n) = lang.book_name(b.number) {
            b.name = n.to_owned();
        }
    }
    t.generic_names = false;
}

/// Spanish book names in canonical order.
pub const BOOKS_ES: [&str; 66] = [
    "Génesis", "Éxodo", "Levítico", "Números", "Deuteronomio", "Josué", "Jueces", "Rut",
    "1 Samuel", "2 Samuel", "1 Reyes", "2 Reyes", "1 Crónicas", "2 Crónicas", "Esdras",
    "Nehemías", "Ester", "Job", "Salmos", "Proverbios", "Eclesiastés", "Cantares", "Isaías",
    "Jeremías", "Lamentaciones", "Ezequiel", "Daniel", "Oseas", "Joel", "Amós", "Abdías",
    "Jonás", "Miqueas", "Nahúm", "Habacuc", "Sofonías", "Hageo", "Zacarías", "Malaquías",
    "Mateo", "Marcos", "Lucas", "Juan", "Hechos", "Romanos", "1 Corintios", "2 Corintios",
    "Gálatas", "Efesios", "Filipenses", "Colosenses", "1 Tesalonicenses", "2 Tesalonicenses",
    "1 Timoteo", "2 Timoteo", "Tito", "Filemón", "Hebreos", "Santiago", "1 Pedro", "2 Pedro",
    "1 Juan", "2 Juan", "3 Juan", "Judas", "Apocalipsis",
];

/// USFM / Paratext three-letter book ids in canonical order.
const USFM_IDS: [&str; 66] = [
    "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH",
    "2CH", "EZR", "NEH", "EST", "JOB", "PSA", "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK",
    "DAN", "HOS", "JOL", "AMO", "OBA", "JON", "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL",
    "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH",
    "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD",
    "REV",
];

pub fn canonical_name(book: u16) -> &'static str {
    BOOKS
        .get((book as usize).wrapping_sub(1))
        .map(|s| s.split('|').next().unwrap_or(""))
        .unwrap_or("Book")
}

/// Lower-case, strip spaces/dots, roman numeral prefixes I/II/III → 1/2/3.
pub fn normalize(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let lower = if let Some(r) = lower.strip_prefix("iii ") {
        format!("3{r}")
    } else if let Some(r) = lower.strip_prefix("ii ") {
        format!("2{r}")
    } else if let Some(r) = lower.strip_prefix("i ") {
        format!("1{r}")
    } else {
        lower
    };
    lower
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

/// Exact match against canonical names, abbreviations and USFM ids.
pub fn canonical_book(name: &str) -> Option<u16> {
    let n = normalize(name);
    if n.is_empty() {
        return None;
    }
    for (i, entry) in BOOKS.iter().enumerate() {
        if entry.split('|').any(|alias| normalize(alias) == n) {
            return Some(i as u16 + 1);
        }
    }
    USFM_IDS
        .iter()
        .position(|id| id.eq_ignore_ascii_case(&n))
        .map(|i| i as u16 + 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerseRef {
    pub book: u16,
    pub chapter: u16,
    pub start: u16,
    /// Inclusive; `u16::MAX` means "to the end of the chapter".
    pub end: u16,
}

impl VerseRef {
    pub fn label(&self, t: Option<&BibleTranslation>) -> String {
        let name = t
            .map(|t| t.book_name(self.book))
            .unwrap_or_else(|| canonical_name(self.book).to_owned());
        if self.end == u16::MAX {
            format!("{name} {}", self.chapter)
        } else if self.start == self.end {
            format!("{name} {}:{}", self.chapter, self.start)
        } else {
            format!("{name} {}:{}-{}", self.chapter, self.start, self.end)
        }
    }
}

/// Parse "John 3:16-18", "jn 3 16", "1 Cor 13", "Psalm 23.1-3".
pub fn parse_reference(input: &str, t: &BibleTranslation) -> Option<VerseRef> {
    let s = input.trim();
    let mut seen_letter = false;
    let mut split = None;
    for (i, c) in s.char_indices() {
        if c.is_alphabetic() {
            seen_letter = true;
        } else if c.is_ascii_digit() && seen_letter {
            split = Some(i);
            break;
        }
    }
    let (book_part, nums) = match split {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    };
    let book = t.find_book(book_part)?;
    let numbers: Vec<u16> = nums
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect();
    let chapter = *numbers.first().unwrap_or(&1);
    let (start, end) = match numbers.len() {
        0 | 1 => (1, u16::MAX),
        2 => (numbers[1], numbers[1]),
        _ => (numbers[1], numbers[2].max(numbers[1])),
    };
    Some(VerseRef {
        book,
        chapter: chapter.max(1),
        start: start.max(1),
        end,
    })
}

// ---------------------------------------------------------------------------
// Importers
// ---------------------------------------------------------------------------

/// A pluggable Bible file parser producing the canonical model.
pub trait BibleImporter {
    fn import(&self, raw_content: &str) -> Result<BibleTranslation, ImportError>;
    /// Short name shown to the person ("USFM", "Zefania / OpenSong XML", …).
    fn format_name(&self) -> &'static str;
    /// Cheap check whether this importer should be tried for the content.
    fn sniff(&self, raw_content: &str) -> bool;
}

/// All built-in importers, most specific first.
pub fn importers() -> Vec<Box<dyn BibleImporter>> {
    vec![
        Box::new(UsfmImporter),
        Box::new(OsisImporter),
        Box::new(XmlImporter),
        Box::new(LineImporter),
    ]
}

/// Detect the format and import; returns the translation and the format used.
pub fn import_any(raw: &str) -> Result<(BibleTranslation, &'static str), ImportError> {
    let raw = raw.trim_start_matches('\u{feff}');
    let mut best: Option<(BibleTranslation, &'static str)> = None;
    for imp in importers() {
        if !imp.sniff(raw) {
            continue;
        }
        if let Ok(t) = imp.import(raw) {
            let better = best
                .as_ref()
                .is_none_or(|(b, _)| t.verse_count() > b.verse_count());
            if better {
                best = Some((t, imp.format_name()));
            }
        }
    }
    best.ok_or(ImportError::UnknownFormat)
}

/// Decode bytes as UTF-8 (with/without BOM), UTF-16 (with BOM) or Latin-1.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |le: bool, b: &[u8]| {
        let units: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(true, rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(false, rest);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Collects verses in any order and produces a sorted [`BibleTranslation`].
#[derive(Default)]
pub struct Builder {
    /// (number, display name, chapters, name is generic — a number or id, not a real name)
    #[allow(clippy::type_complexity)]
    books: Vec<(
        u16,
        String,
        std::collections::BTreeMap<u16, std::collections::BTreeMap<u16, String>>,
        bool,
    )>,
    order_counter: u16,
    pub name: String,
    verses: usize,
}

impl Builder {
    fn book_index(&mut self, name: &str) -> usize {
        let name = name.trim();
        if let Some(i) = self.books.iter().position(|b| b.1 == name) {
            return i;
        }
        let known = name.parse::<u16>().ok().or_else(|| canonical_book(name));
        if let Some(n) = known {
            if let Some(i) = self.books.iter().position(|b| b.0 == n) {
                return i;
            }
        }
        let mut number = known.unwrap_or(self.order_counter + 1);
        if self.books.iter().any(|b| b.0 == number) {
            number = self.books.iter().map(|b| b.0).max().unwrap_or(0) + 1;
        }
        self.order_counter = self.order_counter.max(number);
        // Numbers, USFM ids and abbreviations ("Gen", "1Cor") are not real book names.
        let generic = name.parse::<u16>().is_ok()
            || known.is_some_and(|n| normalize(name) != normalize(canonical_name(n)));
        let display = if name.parse::<u16>().is_ok()
            || (known.is_some()
                && name.len() <= 3
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
        {
            canonical_name(number).to_owned()
        } else {
            name.to_owned()
        };
        self.books.push((number, display, Default::default(), generic));
        self.books.len() - 1
    }

    /// Rename a book (e.g. from a USFM `\h` header) after it was created.
    fn rename(&mut self, key: &str, display: &str) {
        let i = self.book_index(key);
        if !display.trim().is_empty() {
            self.books[i].1 = display.trim().to_owned();
            self.books[i].3 = false;
        }
    }

    pub fn add(&mut self, book_name: &str, chapter: u16, verse: u16, text: &str) {
        let text = collapse_ws(text);
        if chapter == 0 || verse == 0 || text.is_empty() {
            return;
        }
        let bi = self.book_index(book_name);
        let slot = self.books[bi]
            .2
            .entry(chapter)
            .or_default()
            .entry(verse)
            .or_default();
        if slot.is_empty() {
            self.verses += 1;
            *slot = text;
        } else {
            slot.push(' ');
            slot.push_str(&text);
        }
    }

    pub fn finish(self) -> Result<BibleTranslation, ImportError> {
        if self.verses == 0 {
            return Err(ImportError::NoVerses);
        }
        let kept = self.books.into_iter().filter(|b| !b.2.is_empty());
        let mut generic_names = false;
        let mut books: Vec<Book> = kept
            .map(|(number, name, chapters, generic)| {
                generic_names |= generic;
                (number, name, chapters)
            })
            .map(|(number, name, chapters)| Book {
                number,
                name,
                chapters: chapters
                    .into_iter()
                    .map(|(cn, verses)| Chapter {
                        number: cn,
                        verses: verses
                            .into_iter()
                            .map(|(vn, text)| Verse { number: vn, text })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        books.sort_by_key(|b| b.number);
        Ok(BibleTranslation {
            id: 0,
            name: self.name,
            abbrev: String::new(),
            books,
            generic_names,
        })
    }
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Plain text: reference lines, separated columns (TSV etc.) or book/chapter blocks.
pub struct LineImporter;

impl BibleImporter for LineImporter {
    fn format_name(&self) -> &'static str {
        "Plain text / TSV"
    }
    fn sniff(&self, raw: &str) -> bool {
        !raw.trim_start().starts_with('<')
    }
    fn import(&self, raw: &str) -> Result<BibleTranslation, ImportError> {
        [
            parse_reference_lines(raw),
            parse_columns(raw),
            parse_blocks(raw),
        ]
        .into_iter()
        .filter_map(|b| b.finish().ok())
        .max_by_key(BibleTranslation::verse_count)
        .ok_or(ImportError::NoVerses)
    }
}

/// Split "Book Ch:Vs Text" → (book, ch, v, text).
fn split_reference_line(line: &str) -> Option<(&str, u16, u16, &str)> {
    let bytes = line.as_bytes();
    let colon = line.find(':')?;
    let mut s = colon;
    while s > 0 && bytes[s - 1].is_ascii_digit() {
        s -= 1;
    }
    if s == colon || s == 0 || !bytes[s - 1].is_ascii_whitespace() {
        return None;
    }
    let mut e = colon + 1;
    while e < bytes.len() && bytes[e].is_ascii_digit() {
        e += 1;
    }
    if e == colon + 1 {
        return None;
    }
    let book = line[..s].trim();
    if !book.chars().any(char::is_alphabetic) {
        return None;
    }
    Some((
        book,
        line[s..colon].parse().ok()?,
        line[colon + 1..e].parse().ok()?,
        &line[e..],
    ))
}

fn parse_reference_lines(content: &str) -> Builder {
    let mut b = Builder::default();
    for line in content.lines() {
        if let Some((book, ch, v, text)) = split_reference_line(line.trim()) {
            b.add(book, ch, v, text);
        }
    }
    b
}

fn parse_columns(content: &str) -> Builder {
    let mut b = Builder::default();
    for line in content.lines() {
        for sep in ['\t', '|', ';', ','] {
            let parts: Vec<&str> = line.splitn(4, sep).collect();
            if parts.len() == 4 {
                if let (Ok(c), Ok(v)) = (parts[1].trim().parse(), parts[2].trim().parse()) {
                    b.add(
                        parts[0].trim().trim_matches('"'),
                        c,
                        v,
                        parts[3].trim().trim_matches('"'),
                    );
                    break;
                }
            }
        }
    }
    b
}

const CHAPTER_WORDS: [&str; 8] = [
    "chapter",
    "capítulo",
    "capitulo",
    "kapitel",
    "chapitre",
    "hoofdstuk",
    "rozdział",
    "glava",
];

/// Leading verse number: "12 text", "12. text", "[12] text", "12) text".
fn leading_verse(line: &str) -> Option<(u16, &str)> {
    let t = line.trim_start_matches(['[', '(']);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let n: u16 = t[..digits].parse().ok()?;
    let rest = t[digits..].trim_start_matches([']', ')', '.', ':']);
    if rest.chars().next().is_some_and(char::is_alphabetic) {
        return None; // "1John"
    }
    let rest = rest.trim();
    (!rest.is_empty()).then_some((n, rest))
}

fn parse_blocks(content: &str) -> Builder {
    let mut b = Builder::default();
    let mut book = String::new();
    let mut chapter: u16 = 0;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        let words: Vec<&str> = line.split_whitespace().collect();
        let last_num = words.last().and_then(|w| w.parse::<u16>().ok());
        if words.len() == 2
            && last_num.is_some()
            && CHAPTER_WORDS.iter().any(|w| lower.starts_with(w))
        {
            chapter = last_num.unwrap_or(1);
            if book.is_empty() {
                book = "1".into();
            }
            continue;
        }
        let short = line.chars().count() <= 40 && words.len() <= 5;
        if short {
            if canonical_book(line).is_some() {
                book = line.to_owned();
                chapter = 1;
                continue;
            }
            if let Some(n) = last_num {
                let head = words[..words.len() - 1].join(" ");
                if head.chars().any(char::is_alphabetic)
                    && (canonical_book(&head).is_some() || head == book)
                {
                    book = head;
                    chapter = n;
                    continue;
                }
            }
        }
        if let Some((v, text)) = leading_verse(line) {
            if !book.is_empty() {
                b.add(&book, chapter.max(1), v, text);
            }
            continue;
        }
        if short
            && !line.chars().any(|c| c.is_ascii_digit())
            && line.chars().any(char::is_alphabetic)
        {
            book = line.to_owned();
            chapter = 1;
        }
    }
    b
}

/// Zefania XML, OpenSong XML and Beblia-style XML.
pub struct XmlImporter;

impl BibleImporter for XmlImporter {
    fn format_name(&self) -> &'static str {
        "Zefania / OpenSong XML"
    }
    fn sniff(&self, raw: &str) -> bool {
        raw.trim_start().starts_with('<')
    }
    fn import(&self, raw: &str) -> Result<BibleTranslation, ImportError> {
        let mut b = Builder::default();
        let mut book = String::new();
        let mut chapter = 0u16;
        let mut book_seq = 0u16;
        let mut tags = TagScanner::new(raw);
        while let Some((tag, name)) = tags.next_tag() {
            match name.as_str() {
                "biblebook" | "book" | "b" => {
                    book_seq += 1;
                    chapter = 0;
                    book = attr(tag, &["bname", "name", "n"])
                        .or_else(|| attr(tag, &["bnumber", "number"]))
                        .map(str::to_owned)
                        .unwrap_or_else(|| book_seq.to_string());
                }
                "chapter" | "c" => {
                    chapter = attr(tag, &["cnumber", "number", "n"])
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(chapter + 1);
                }
                "vers" | "verse" | "v" => {
                    let v: u16 = attr(tag, &["vnumber", "number", "n"])
                        .and_then(|v| v.split('-').next().and_then(|n| n.parse().ok()))
                        .unwrap_or(0);
                    if !tag.ends_with('/') {
                        let text = tags.body_until_close(&name);
                        if !book.is_empty() {
                            b.add(&book, chapter.max(1), v, &strip_tags(&text));
                        }
                    }
                }
                "title" | "biblename" if b.name.is_empty() => {
                    if !tag.ends_with('/') {
                        b.name = strip_tags(&tags.body_until_close(&name)).trim().to_owned();
                    }
                }
                _ => {}
            }
        }
        b.finish()
    }
}

/// OSIS XML: `<verse osisID="Gen.1.1">…</verse>` or milestone `sID`/`eID` pairs.
pub struct OsisImporter;

impl BibleImporter for OsisImporter {
    fn format_name(&self) -> &'static str {
        "OSIS XML"
    }
    fn sniff(&self, raw: &str) -> bool {
        let head: String = raw.chars().take(4000).collect::<String>().to_lowercase();
        head.contains("<osis") || head.contains("osisid=")
    }
    fn import(&self, raw: &str) -> Result<BibleTranslation, ImportError> {
        let mut b = Builder::default();
        let mut tags = TagScanner::new(raw);
        while let Some((tag, name)) = tags.next_tag() {
            if name == "title" && b.name.is_empty() && !tag.ends_with('/') {
                b.name = strip_tags(&tags.body_until_close("title"))
                    .trim()
                    .to_owned();
                continue;
            }
            if name != "verse" || attr(tag, &["eID"]).is_some() {
                continue;
            }
            let Some(id) = attr(tag, &["osisID", "sID"]) else {
                continue;
            };
            let id = id.split_whitespace().next().unwrap_or("");
            let parts: Vec<&str> = id.split('.').collect();
            if parts.len() < 3 {
                continue;
            }
            let (Ok(c), Ok(v)) = (parts[1].parse::<u16>(), parts[2].parse::<u16>()) else {
                continue;
            };
            // Text runs until the closing tag (container) or the next verse tag (milestone).
            let text = if tag.ends_with('/') {
                tags.body_until_any("<verse")
            } else {
                tags.body_until_close("verse")
            };
            b.add(parts[0], c, v, &strip_notes_and_tags(&text));
        }
        b.finish()
    }
}

/// USFM: `\id GEN`, `\h Genesis`, `\c 1`, `\v 1 text`; other markers stripped.
pub struct UsfmImporter;

impl BibleImporter for UsfmImporter {
    fn format_name(&self) -> &'static str {
        "USFM"
    }
    fn sniff(&self, raw: &str) -> bool {
        raw.contains("\\id ") && raw.contains("\\c ") && raw.contains("\\v ")
    }
    fn import(&self, raw: &str) -> Result<BibleTranslation, ImportError> {
        let mut b = Builder::default();
        let mut book = String::new();
        let mut chapter = 0u16;
        let mut verse = 0u16;
        let mut text = String::new();
        let flush = |b: &mut Builder, book: &str, c: u16, v: &mut u16, text: &mut String| {
            if !book.is_empty() && *v > 0 {
                b.add(book, c, *v, &clean_usfm(text));
            }
            text.clear();
            *v = 0;
        };
        for line in raw.lines() {
            let line = line.trim();
            // Split a line into marker segments: "\v 1 In the beginning \q2 more".
            for seg in split_markers(line) {
                let (marker, rest) = seg;
                match marker {
                    "id" => {
                        flush(&mut b, &book, chapter, &mut verse, &mut text);
                        book = rest.split_whitespace().next().unwrap_or("").to_uppercase();
                        chapter = 0;
                    }
                    "h" | "toc2" if !book.is_empty() => b.rename(&book, rest),
                    "c" => {
                        flush(&mut b, &book, chapter, &mut verse, &mut text);
                        chapter = rest
                            .split_whitespace()
                            .next()
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(chapter + 1);
                    }
                    "v" => {
                        flush(&mut b, &book, chapter, &mut verse, &mut text);
                        let mut it = rest.splitn(2, char::is_whitespace);
                        verse = it
                            .next()
                            .and_then(|n| n.split('-').next())
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(0);
                        text.push_str(it.next().unwrap_or(""));
                        text.push(' ');
                    }
                    // Headings, intro and other non-verse paragraphs are ignored.
                    "s" | "s1" | "s2" | "s3" | "ms" | "mt" | "mt1" | "mt2" | "imt" | "ip"
                    | "is" | "r" | "d" | "toc1" | "toc3" | "rem" | "ide" | "sts" | "cl" | "cp"
                    | "h" | "toc2" => {}
                    _ => {
                        if verse > 0 {
                            text.push_str(rest);
                            text.push(' ');
                        }
                    }
                }
            }
        }
        flush(&mut b, &book, chapter, &mut verse, &mut text);
        b.finish()
    }
}

/// Split a USFM line into `(marker, text)` segments. Text before any marker gets marker "".
fn split_markers(line: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = line;
    if !rest.starts_with('\\') {
        let end = rest.find('\\').unwrap_or(rest.len());
        out.push(("", &rest[..end]));
        rest = &rest[end..];
    }
    // Only paragraph-level markers split; inline character markers stay in text.
    while let Some(stripped) = rest.strip_prefix('\\') {
        let name_end = stripped
            .find(|c: char| c.is_whitespace() || c == '\\')
            .unwrap_or(stripped.len());
        let marker = &stripped[..name_end];
        let after = stripped[name_end..].trim_start();
        // Find the next block marker (\v, \c, \p, \q…) — inline ones (\w, \f, \x, \add…) stay.
        let mut cut = after.len();
        let mut search = 0;
        while let Some(p) = after[search..].find('\\') {
            let at = search + p;
            let m: String = after[at + 1..]
                .chars()
                .take_while(|c| c.is_alphanumeric())
                .collect();
            if is_block_marker(&m) {
                cut = at;
                break;
            }
            search = at + 1;
        }
        out.push((marker, &after[..cut]));
        rest = &after[cut..];
    }
    out
}

fn is_block_marker(m: &str) -> bool {
    let base = m.trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(
        base,
        "v" | "c"
            | "p"
            | "q"
            | "m"
            | "pi"
            | "li"
            | "s"
            | "id"
            | "h"
            | "toc"
            | "mt"
            | "ms"
            | "b"
            | "nb"
            | "pmo"
            | "pm"
            | "pc"
            | "qr"
            | "qc"
            | "qa"
            | "d"
            | "r"
            | "rem"
            | "ide"
            | "mi"
            | "cl"
            | "cp"
    )
}

/// Remove footnotes/cross-references and inline markers; keep `\w word|attrs\w*` words.
fn clean_usfm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('\\') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '+')
            .collect();
        let base = name.trim_start_matches('+');
        if (base == "f" || base == "x" || base == "fe") && !after[name.len()..].starts_with('*') {
            // Skip to the matching closing marker.
            let close = format!("\\{name}*");
            match after.find(&close) {
                Some(e) => rest = &after[e + close.len()..],
                None => rest = "",
            }
            continue;
        }
        // Drop the marker itself (and its trailing '*' or space).
        let mut skip = name.len();
        if after[skip..].starts_with('*') {
            skip += 1;
        } else if after[skip..].starts_with(' ') {
            skip += 1;
        }
        rest = &after[skip..];
    }
    out.push_str(rest);
    // `\w gracious|strong="H2587"\w*` → keep the word only.
    let cleaned: Vec<String> = out
        .split_whitespace()
        .map(|w| match w.find('|') {
            Some(i) => w[..i].to_owned(),
            None => w.to_owned(),
        })
        .filter(|w| !w.contains("=\""))
        .collect();
    cleaned.join(" ")
}

/// Minimal forward-only XML tag scanner.
struct TagScanner<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> TagScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }
    /// Next start/empty tag: (raw tag contents, lowercase local name).
    fn next_tag(&mut self) -> Option<(&'a str, String)> {
        loop {
            let rel = self.src[self.pos..].find('<')?;
            let start = self.pos + rel;
            let end = start + self.src[start..].find('>')?;
            self.pos = end + 1;
            let tag = &self.src[start + 1..end];
            if tag.starts_with('/') || tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            let qname = tag
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            let local = qname.rsplit(':').next().unwrap_or(qname).to_lowercase();
            return Some((tag, local));
        }
    }
    /// Text up to the matching `</name>` (nesting-aware), advancing past it.
    fn body_until_close(&mut self, name: &str) -> String {
        let lower_src = &self.src[self.pos..];
        let mut depth = 0usize;
        let mut i = 0usize;
        while let Some(rel) = lower_src[i..].find('<') {
            let at = i + rel;
            let Some(end_rel) = lower_src[at..].find('>') else {
                break;
            };
            let tag = &lower_src[at + 1..at + end_rel];
            let qname = tag
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            let local = qname.rsplit(':').next().unwrap_or(qname);
            if local.eq_ignore_ascii_case(name) {
                if tag.starts_with('/') {
                    if depth == 0 {
                        let body = lower_src[..at].to_owned();
                        self.pos += at + end_rel + 1;
                        return body;
                    }
                    depth -= 1;
                } else if !tag.ends_with('/') {
                    depth += 1;
                }
            }
            i = at + end_rel + 1;
        }
        let body = lower_src.to_owned();
        self.pos = self.src.len();
        body
    }
    /// Text up to the next occurrence of `marker` (not consumed).
    fn body_until_any(&mut self, marker: &str) -> String {
        let rest = &self.src[self.pos..];
        let end = rest.find(marker).unwrap_or(rest.len());
        self.pos += end;
        rest[..end].to_owned()
    }
}

fn attr<'a>(tag: &'a str, names: &[&str]) -> Option<&'a str> {
    for name in names {
        let mut from = 0;
        while let Some(pos) = tag[from..].find(name) {
            let at = from + pos;
            let before_ok = at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace();
            let rest = tag[at + name.len()..].trim_start();
            if before_ok && rest.starts_with('=') {
                let v = rest[1..].trim_start();
                let quote = v.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let end = v[1..].find(quote)?;
                    return Some(&v[1..1 + end]);
                }
            }
            from = at + name.len();
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    unescape(&out)
}

/// Strip `<note>…</note>` (footnotes) and then all tags.
fn strip_notes_and_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find("<note") {
        out.push_str(&rest[..p]);
        match rest[p..].find("</note>") {
            Some(e) => rest = &rest[p + e + 7..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    strip_tags(&out)
}

pub fn into_arc(
    mut t: BibleTranslation,
    id: i64,
    name: &str,
    abbrev: &str,
) -> Arc<BibleTranslation> {
    t.id = id;
    t.name = name.to_owned();
    t.abbrev = abbrev.to_owned();
    Arc::new(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_lines() {
        let (tr, f) = import_any(
            "Genesis 1:1 In the beginning.\nGenesis 1:2 And the earth.\n1 John 3:16 Hereby.",
        )
        .unwrap();
        assert_eq!(f, "Plain text / TSV");
        assert_eq!(tr.verse(1, 1, 2), Some("And the earth."));
        assert_eq!(tr.verse(62, 3, 16), Some("Hereby."));
    }

    #[test]
    fn columns() {
        let (tr, _) = import_any("1\t1\t1\tIn the beginning\n43\t3\t16\tFor God so loved").unwrap();
        assert_eq!(tr.verse(43, 3, 16), Some("For God so loved"));
        assert_eq!(tr.book_name(43), "John");
    }

    #[test]
    fn blocks_foreign() {
        let src = "Gênesis\nCapítulo 1\n1 No princípio\n2 A terra\nÊxodo\nCapítulo 1\n1 Estes são";
        let (tr, _) = import_any(src).unwrap();
        assert_eq!(tr.verse(1, 1, 2), Some("A terra"));
        assert_eq!(tr.verse(2, 1, 1), Some("Estes são"));
        assert_eq!(tr.book_name(2), "Êxodo");
        assert_eq!(parse_reference("êxo 1:1", &tr).unwrap().book, 2);
    }

    #[test]
    fn zefania() {
        let src = r#"<?xml version="1.0"?><XMLBIBLE><INFORMATION><title>Test</title></INFORMATION><BIBLEBOOK bnumber="43" bname="John"><CHAPTER cnumber="3"><VERS vnumber="16">For <STYLE>God</STYLE></VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
        let (tr, f) = import_any(src).unwrap();
        assert_eq!(f, "Zefania / OpenSong XML");
        assert_eq!(tr.verse(43, 3, 16), Some("For God"));
    }

    #[test]
    fn opensong() {
        let src = r#"<bible><b n="Genesis"><c n="1"><v n="1">In the beginning</v><v n="2">And the earth</v></c></b></bible>"#;
        let (tr, _) = import_any(src).unwrap();
        assert_eq!(tr.verse(1, 1, 2), Some("And the earth"));
    }

    #[test]
    fn osis() {
        let src = r#"<osis><osisText><div type="book" osisID="John"><chapter osisID="John.3"><verse osisID="John.3.16">For God<note>fn</note> so loved</verse><verse sID="John.3.17" osisID="John.3.17"/>For God sent<verse eID="John.3.17"/></chapter></div></osisText></osis>"#;
        let (tr, f) = import_any(src).unwrap();
        assert_eq!(f, "OSIS XML");
        assert_eq!(tr.verse(43, 3, 16), Some("For God so loved"));
        assert_eq!(tr.verse(43, 3, 17), Some("For God sent"));
    }

    #[test]
    fn usfm() {
        let src = "\\id JHN Test\n\\h Juan\n\\c 3\n\\p\n\\v 16 Porque de tal \\w manera|strong=\"G3779\"\\w* amó\\f + \\fr 3.16 \\ft note\\f* Dios\n\\q1 al mundo\n\\v 17 Porque no envió";
        let (tr, f) = import_any(src).unwrap();
        assert_eq!(f, "USFM");
        assert_eq!(
            tr.verse(43, 3, 16),
            Some("Porque de tal manera amó Dios al mundo")
        );
        assert_eq!(tr.book_name(43), "Juan");
    }

    #[test]
    fn numbered_books_need_a_language() {
        let xml = r#"<XMLBIBLE><BIBLEBOOK bnumber="1"><CHAPTER cnumber="1"><VERS vnumber="1">En el principio</VERS></CHAPTER></BIBLEBOOK><BIBLEBOOK bnumber="43"><CHAPTER cnumber="3"><VERS vnumber="16">Porque de tal manera</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
        let (mut tr, _) = import_any(xml).unwrap();
        assert!(tr.generic_names);
        apply_book_names(&mut tr, BookLanguage::Spanish);
        assert_eq!(tr.book_name(1), "Génesis");
        assert_eq!(tr.book_name(43), "Juan");
        assert!(!tr.generic_names);
        assert_eq!(normalize("Éxodo"), "exodo");
        assert_eq!(parse_reference("juan 3:16", &tr).unwrap().book, 43);
        let named = r#"<XMLBIBLE><BIBLEBOOK bname="Genesis"><CHAPTER cnumber="1"><VERS vnumber="1">In the beginning</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
        assert!(!import_any(named).unwrap().0.generic_names);
        let usfm = "\\id GEN\n\\h Génesis\n\\c 1\n\\v 1 En el principio";
        assert!(!import_any(usfm).unwrap().0.generic_names);
        let usfm_no_h = "\\id GEN\n\\c 1\n\\v 1 In the beginning";
        assert!(import_any(usfm_no_h).unwrap().0.generic_names);
    }

    #[test]
    fn refs() {
        let tr = BibleTranslation {
            id: 1,
            name: "T".into(),
            abbrev: "T".into(),
            books: vec![],
            generic_names: false,
        };
        assert_eq!(
            parse_reference("1 Cor 13:4-7", &tr),
            Some(VerseRef {
                book: 46,
                chapter: 13,
                start: 4,
                end: 7
            })
        );
        assert_eq!(parse_reference("jn 3 16", &tr).unwrap().book, 43);
        assert_eq!(parse_reference("psalm 23", &tr).unwrap().end, u16::MAX);
    }
}
