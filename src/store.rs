//! Persistence (SQLite via rusqlite).
//!
//! The database is opened once on the main thread to load the library, then
//! handed to a dedicated store thread. The UI talks to it only through
//! channels, so saving or importing a large Bible never stalls a frame.

use crate::bible::{self, BibleTranslation, Book, Chapter, Verse};
use crate::model::Library;
use crossbeam_channel::{Receiver, Sender, unbounded};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("data error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("bible import: {0}")]
    Bible(#[from] bible::ImportError),
}

pub enum StoreCmd {
    SaveLibrary(Box<Library>),
    /// Several files are concatenated (e.g. one USFM file per book).
    ImportBibleFiles {
        paths: Vec<PathBuf>,
        name: String,
        abbrev: String,
    },
    ImportBibleText {
        text: String,
        name: String,
        abbrev: String,
    },
    DeleteTranslation(i64),
    RenameTranslation {
        id: i64,
        name: String,
        abbrev: String,
    },
    Shutdown,
}

pub enum StoreEvent {
    TranslationLoaded(Arc<BibleTranslation>),
    TranslationImported {
        translation: Arc<BibleTranslation>,
        format: &'static str,
    },
    TranslationDeleted(i64),
    Saved,
    Error(String),
}

pub struct Store {
    tx: Sender<StoreCmd>,
    pub rx: Receiver<StoreEvent>,
    handle: Option<JoinHandle<()>>,
    pub path: PathBuf,
    /// Number of translations stored when the database was opened.
    pub initial_translations: i64,
}

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS presentations (id INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS presentations_name ON presentations(name);
CREATE TABLE IF NOT EXISTS playlists (id INTEGER PRIMARY KEY, position INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bible_translations (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, abbrev TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bible_books (translation_id INTEGER NOT NULL, book INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY(translation_id, book));
CREATE TABLE IF NOT EXISTS bible_verses (translation_id INTEGER NOT NULL, book INTEGER NOT NULL, chapter INTEGER NOT NULL, verse INTEGER NOT NULL, text TEXT NOT NULL, PRIMARY KEY(translation_id, book, chapter, verse)) WITHOUT ROWID;
";

/// Name of the folder that switches on portable mode when it sits next to the program.
pub const PORTABLE_DIR: &str = "Lumen Data";

/// Portable mode: a "Lumen Data" folder next to the program holds the library,
/// so the whole folder can be carried to another computer (e.g. on a USB stick).
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join(PORTABLE_DIR);
    dir.is_dir().then_some(dir)
}

/// Where the library lives: the portable folder, or the usual place on each platform.
pub fn default_db_path() -> PathBuf {
    if let Some(dir) = portable_dir() {
        return dir.join("library.db");
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir)
        .join("LumenPresenter")
        .join("library.db")
}

impl Store {
    /// Open (or create) the database, load the library synchronously and
    /// start the store thread, which then streams translations in.
    pub fn open(path: &Path) -> Result<(Store, Option<Library>), StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        let library = load_library(&conn)?;
        let initial_translations: i64 =
            conn.query_row("SELECT COUNT(*) FROM bible_translations", [], |r| r.get(0))?;

        let (tx, cmd_rx) = unbounded::<StoreCmd>();
        let (ev_tx, rx) = unbounded::<StoreEvent>();
        let handle = std::thread::Builder::new()
            .name("store".into())
            .spawn(move || store_thread(conn, cmd_rx, ev_tx))?;
        Ok((
            Store {
                tx,
                rx,
                handle: Some(handle),
                path: path.to_owned(),
                initial_translations,
            },
            library,
        ))
    }

    pub fn send(&self, cmd: StoreCmd) {
        // The thread only stops on Shutdown; a failed send means it crashed,
        // which we report through the event channel elsewhere.
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(StoreCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn load_library(conn: &Connection) -> Result<Option<Library>, StoreError> {
    let meta: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key='library'", [], |r| {
            r.get(0)
        })
        .ok();
    let Some(meta) = meta else { return Ok(None) };
    let mut lib: Library = serde_json::from_str(&meta)?;
    let mut stmt = conn.prepare("SELECT json FROM presentations ORDER BY name COLLATE NOCASE")?;
    lib.presentations = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(Result::ok)
        .filter_map(|j| serde_json::from_str(&j).ok())
        .collect();
    let mut stmt = conn.prepare("SELECT json FROM playlists ORDER BY position")?;
    lib.playlists = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(Result::ok)
        .filter_map(|j| serde_json::from_str(&j).ok())
        .collect();
    Ok(Some(lib))
}

fn save_library(conn: &mut Connection, lib: &Library) -> Result<(), StoreError> {
    let tx = conn.transaction()?;
    let mut meta = lib.clone();
    meta.presentations.clear();
    meta.playlists.clear();
    tx.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('library', ?1)",
        params![serde_json::to_string(&meta)?],
    )?;
    tx.execute("DELETE FROM presentations", [])?;
    {
        let mut ins =
            tx.prepare("INSERT INTO presentations(id, name, kind, json) VALUES(?1, ?2, ?3, ?4)")?;
        for p in &lib.presentations {
            ins.execute(params![
                p.id as i64,
                p.name,
                format!("{:?}", p.kind),
                serde_json::to_string(p)?
            ])?;
        }
    }
    tx.execute("DELETE FROM playlists", [])?;
    {
        let mut ins = tx.prepare("INSERT INTO playlists(id, position, json) VALUES(?1, ?2, ?3)")?;
        for (i, p) in lib.playlists.iter().enumerate() {
            ins.execute(params![p.id as i64, i as i64, serde_json::to_string(p)?])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn load_translations(conn: &Connection) -> Result<Vec<BibleTranslation>, StoreError> {
    let mut stmt = conn.prepare("SELECT id, name, abbrev FROM bible_translations ORDER BY id")?;
    let metas: Vec<(i64, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .filter_map(Result::ok)
        .collect();
    let mut out = Vec::new();
    for (id, name, abbrev) in metas {
        out.push(load_translation(conn, id, name, abbrev)?);
    }
    Ok(out)
}

/// Rows come back ordered by (book, chapter, verse), so the canonical model
/// is rebuilt by appending — no sorting or searching needed.
fn load_translation(
    conn: &Connection,
    id: i64,
    name: String,
    abbrev: String,
) -> Result<BibleTranslation, StoreError> {
    let mut names = std::collections::HashMap::new();
    let mut stmt = conn.prepare("SELECT book, name FROM bible_books WHERE translation_id=?1")?;
    for row in stmt.query_map(params![id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })? {
        let (number, name) = row?;
        names.insert(number as u16, name);
    }
    let mut stmt = conn.prepare(
        "SELECT book, chapter, verse, text FROM bible_verses WHERE translation_id=?1 ORDER BY book, chapter, verse",
    )?;
    let rows = stmt.query_map(params![id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut books: Vec<Book> = Vec::new();
    for row in rows {
        let (book, chapter, verse, text) = row?;
        let (book, chapter, verse) = (book as u16, chapter as u16, verse as u16);
        if books.last().map(|b| b.number) != Some(book) {
            books.push(Book {
                number: book,
                name: names
                    .get(&book)
                    .cloned()
                    .unwrap_or_else(|| bible::canonical_name(book).to_owned()),
                chapters: Vec::new(),
            });
        }
        let b = books.last_mut().expect("just pushed");
        if b.chapters.last().map(|c| c.number) != Some(chapter) {
            b.chapters.push(Chapter {
                number: chapter,
                verses: Vec::new(),
            });
        }
        let c = b.chapters.last_mut().expect("just pushed");
        c.verses.push(Verse {
            number: verse,
            text,
        });
    }
    Ok(BibleTranslation {
        id,
        name,
        abbrev,
        books,
    })
}

fn insert_translation(
    conn: &mut Connection,
    name: &str,
    abbrev: &str,
    t: &BibleTranslation,
) -> Result<i64, StoreError> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO bible_translations(name, abbrev) VALUES(?1, ?2)",
        params![name, abbrev],
    )?;
    let id = tx.last_insert_rowid();
    {
        let mut ib = tx.prepare(
            "INSERT OR REPLACE INTO bible_books(translation_id, book, name) VALUES(?1,?2,?3)",
        )?;
        let mut iv = tx.prepare(
            "INSERT OR REPLACE INTO bible_verses(translation_id, book, chapter, verse, text) VALUES(?1,?2,?3,?4,?5)",
        )?;
        for b in &t.books {
            ib.execute(params![id, b.number as i64, b.name])?;
            for c in &b.chapters {
                for v in &c.verses {
                    iv.execute(params![
                        id,
                        b.number as i64,
                        c.number as i64,
                        v.number as i64,
                        v.text
                    ])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(id)
}

fn import_text(
    conn: &mut Connection,
    text: &str,
    name: &str,
    abbrev: &str,
) -> Result<(Arc<BibleTranslation>, &'static str), StoreError> {
    let (t, format) = bible::import_any(text)?;
    let name = if name.trim().is_empty() && !t.name.is_empty() {
        t.name.clone()
    } else {
        name.to_owned()
    };
    let id = insert_translation(conn, &name, abbrev, &t)?;
    Ok((bible::into_arc(t, id, &name, abbrev), format))
}

fn store_thread(mut conn: Connection, rx: Receiver<StoreCmd>, ev: Sender<StoreEvent>) {
    match load_translations(&conn) {
        Ok(list) => {
            for t in list {
                let _ = ev.send(StoreEvent::TranslationLoaded(Arc::new(t)));
            }
        }
        Err(e) => {
            let _ = ev.send(StoreEvent::Error(format!("Loading Bibles failed: {e}")));
        }
    }
    while let Ok(cmd) = rx.recv() {
        let result: Result<Option<StoreEvent>, StoreError> = match cmd {
            StoreCmd::Shutdown => break,
            StoreCmd::SaveLibrary(mut lib) => {
                // Coalesce: only the newest pending snapshot matters.
                let mut later = Vec::new();
                while let Ok(next) = rx.try_recv() {
                    match next {
                        StoreCmd::SaveLibrary(l) => lib = l,
                        other => later.push(other),
                    }
                }
                let r = save_library(&mut conn, &lib).map(|_| Some(StoreEvent::Saved));
                // Re-queue anything else we drained (processed in order next).
                for c in later {
                    let shutting = matches!(c, StoreCmd::Shutdown);
                    handle_simple(&mut conn, c, &ev);
                    if shutting {
                        return;
                    }
                }
                r
            }
            other => {
                handle_simple(&mut conn, other, &ev);
                Ok(None)
            }
        };
        match result {
            Ok(Some(e)) => {
                let _ = ev.send(e);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = ev.send(StoreEvent::Error(e.to_string()));
            }
        }
    }
}

fn handle_simple(conn: &mut Connection, cmd: StoreCmd, ev: &Sender<StoreEvent>) {
    let result: Result<Option<StoreEvent>, StoreError> = (|| match cmd {
        StoreCmd::ImportBibleFiles {
            paths,
            name,
            abbrev,
        } => {
            let mut text = String::new();
            for p in &paths {
                text.push_str(&bible::decode_text(&std::fs::read(p)?));
                text.push('\n');
            }
            let (translation, format) = import_text(conn, &text, &name, &abbrev)?;
            Ok(Some(StoreEvent::TranslationImported {
                translation,
                format,
            }))
        }
        StoreCmd::ImportBibleText { text, name, abbrev } => {
            let (translation, format) = import_text(conn, &text, &name, &abbrev)?;
            Ok(Some(StoreEvent::TranslationImported {
                translation,
                format,
            }))
        }
        StoreCmd::DeleteTranslation(id) => {
            conn.execute(
                "DELETE FROM bible_verses WHERE translation_id=?1",
                params![id],
            )?;
            conn.execute(
                "DELETE FROM bible_books WHERE translation_id=?1",
                params![id],
            )?;
            conn.execute("DELETE FROM bible_translations WHERE id=?1", params![id])?;
            Ok(Some(StoreEvent::TranslationDeleted(id)))
        }
        StoreCmd::RenameTranslation { id, name, abbrev } => {
            conn.execute(
                "UPDATE bible_translations SET name=?2, abbrev=?3 WHERE id=?1",
                params![id, name, abbrev],
            )?;
            Ok(None)
        }
        StoreCmd::SaveLibrary(lib) => save_library(conn, &lib).map(|_| Some(StoreEvent::Saved)),
        StoreCmd::Shutdown => Ok(None),
    })();
    match result {
        Ok(Some(e)) => {
            let _ = ev.send(e);
        }
        Ok(None) => {}
        Err(e) => {
            let _ = ev.send(StoreEvent::Error(e.to_string()));
        }
    }
}
