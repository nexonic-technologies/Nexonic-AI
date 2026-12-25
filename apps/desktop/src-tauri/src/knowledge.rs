//! Knows what's on your computer (M105): a private full-text index of your
//! documents, kept on this computer.
//!
//! Off by default. When turned on (Settings › Knowledge), the folders the user
//! picks (Documents, Desktop and Downloads to start) are read in the background:
//! text, Markdown, PDF, Word, OpenDocument, RTF and code files up to 15 MB. Their
//! text is split into passages and stored in a local SQLite FTS5 index
//! (`knowledge.sqlite` in the app's data folder, readable only by the user).
//! Hidden folders, app bundles, `node_modules`, build output and the Library are
//! skipped. Changed files are re-read, deleted ones dropped. Nexo searches it with
//! `TOOL: search my files <question>` and cites the file it used.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

const KEY: &str = "knowledge.prefs";
const MAX_FILE_BYTES: u64 = 15 * 1024 * 1024;
const MAX_FILES: usize = 30_000;
/// 2: whole documents (before, only the first pages were read).
const INDEX_VERSION: i64 = 2;
const CHUNK_CHARS: usize = 1_200;
const OVERLAP_CHARS: usize = 150;
/// Re-scan at most this often in the background.
const RESCAN_SECS: u64 = 30 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnowledgePrefs {
    pub enabled: bool,
    /// Folders to index, `~/…` or absolute, inside the home folder.
    pub folders: Vec<String>,
    pub last_scan: u64,
    pub files: u64,
    pub passages: u64,
    pub status: String,
}

impl Default for KnowledgePrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            folders: vec![
                "~/Documents".into(),
                "~/Desktop".into(),
                "~/Downloads".into(),
            ],
            last_scan: 0,
            files: 0,
            passages: 0,
            status: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub path: String,
    pub passage: String,
}

/// One scan at a time.
const BUSY: &str = "Already reading your files.";
const STOPPED: &str = "Stopped reading your files.";
static SCANNING: Mutex<bool> = Mutex::new(false);
static ABORT_SCAN: AtomicBool = AtomicBool::new(false);

fn remove_db_files(app: &AppHandle) {
    if let Ok(path) = db_path(app) {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }
}

fn load(state: &AppState) -> KnowledgePrefs {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn store(state: &AppState, p: &KnowledgePrefs) -> Result<(), String> {
    let json = serde_json::to_string(p).map_err(|e| e.to_string())?;
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(KEY, &json).map_err(|e| e.to_string())
}

fn db_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("knowledge.sqlite"))
}

pub fn open(path: &Path) -> Result<Connection, String> {
    let c = Connection::open(path).map_err(|e| format!("Could not open the file index: {e}"))?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, mtime INTEGER, size INTEGER);
         CREATE VIRTUAL TABLE IF NOT EXISTS passages USING fts5(path UNINDEXED, body, tokenize='unicode61 remove_diacritics 2');",
    )
    .map_err(|e| format!("Could not prepare the file index: {e}"))?;
    // Raised when files are read differently: everything is read again once.
    let version: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if version < INDEX_VERSION {
        c.execute_batch(&format!(
            "DELETE FROM files; DELETE FROM passages; PRAGMA user_version = {INDEX_VERSION};"
        ))
        .map_err(|e| format!("Could not prepare the file index: {e}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(c)
}

/// Splits text into overlapping passages on whitespace.
pub fn chunks(text: &str) -> Vec<String> {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = clean.chars().collect();
    if chars.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + CHUNK_CHARS).min(chars.len());
        if end < chars.len() {
            if let Some(sp) = chars[start + CHUNK_CHARS / 2..end]
                .iter()
                .rposition(|c| *c == ' ')
            {
                end = start + CHUNK_CHARS / 2 + sp;
            }
        }
        out.push(
            chars[start..end]
                .iter()
                .collect::<String>()
                .trim()
                .to_string(),
        );
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(OVERLAP_CHARS).max(start + 1);
    }
    out
}

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    ".git",
    "Library",
    "Applications",
    "venv",
    ".venv",
    "__pycache__",
    "Pods",
    "DerivedData",
    "vendor",
];

fn indexable(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    !name.starts_with('.') && crate::context::readable(name)
}

/// Every indexable file under the folders (no hidden folders, app bundles or build output).
pub fn walk(roots: &[PathBuf], limit: usize) -> Vec<(PathBuf, u64, u64)> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if !name.starts_with('.')
                    && !SKIP_DIRS.contains(&name.as_str())
                    && !name.ends_with(".app")
                    && !name.ends_with(".photoslibrary")
                {
                    stack.push(p);
                }
            } else if ft.is_file() && indexable(&p) {
                if let Ok(md) = e.metadata() {
                    if md.len() > 0 && md.len() <= MAX_FILE_BYTES {
                        let mtime = md
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs());
                        out.push((p, mtime, md.len()));
                        if out.len() >= limit {
                            return out;
                        }
                    }
                }
            }
        }
    }
    out
}

fn resolve_folders(folders: &[String], home: &Path) -> Vec<PathBuf> {
    folders
        .iter()
        .filter_map(|f| crate::computer::home_path(f, home, Some(true)).ok())
        .collect()
}

#[cfg(test)]
fn sync(conn: &mut Connection, roots: &[PathBuf]) -> Result<(u64, u64, u64), String> {
    sync_until(conn, roots, &|| false)
}

/// Brings the index up to date with the folders. Returns (files, passages, changed).
/// `stop` ends it early; what was read so far stays in the index.
fn sync_until(
    conn: &mut Connection,
    roots: &[PathBuf],
    stop: &dyn Fn() -> bool,
) -> Result<(u64, u64, u64), String> {
    let found = walk(roots, MAX_FILES);
    let known: std::collections::HashMap<String, (i64, i64)> = {
        let mut st = conn
            .prepare("SELECT path, mtime, size FROM files")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?),
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.flatten().collect()
    };
    let present: std::collections::HashSet<String> = found
        .iter()
        .map(|(p, _, _)| p.to_string_lossy().to_string())
        .collect();
    let mut tx = conn.transaction().map_err(|e| e.to_string())?;
    for gone in known.keys().filter(|k| !present.contains(*k)) {
        tx.execute("DELETE FROM passages WHERE path = ?1", params![gone])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM files WHERE path = ?1", params![gone])
            .map_err(|e| e.to_string())?;
    }
    let mut changed = 0u64;
    for (path, mtime, size) in &found {
        if stop() {
            return Err(STOPPED.into());
        }
        let key = path.to_string_lossy().to_string();
        if known.get(&key) == Some(&(*mtime as i64, *size as i64)) {
            continue;
        }
        changed += 1;
        // Saved in steps, so a long first read is not lost when the app closes.
        if changed % 100 == 0 {
            tx.commit().map_err(|e| e.to_string())?;
            tx = conn.transaction().map_err(|e| e.to_string())?;
        }
        tx.execute("DELETE FROM passages WHERE path = ?1", params![key])
            .map_err(|e| e.to_string())?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let text = std::fs::read(path)
            .ok()
            .and_then(|b| crate::context::whole_document_text(name, &b).ok())
            .unwrap_or_default();
        // The file name is searchable too ("the contract", "invoice march").
        let title = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .replace(['_', '-', '.'], " ");
        let mut parts = chunks(&text);
        if parts.is_empty() {
            // A scan or an old .doc: at least its name can be found.
            parts.push(String::new());
        }
        for (i, c) in parts.into_iter().take(400).enumerate() {
            let body = if i == 0 { format!("{title}. {c}") } else { c };
            tx.execute(
                "INSERT INTO passages(path, body) VALUES (?1, ?2)",
                params![key, body],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO files(path, mtime, size) VALUES (?1, ?2, ?3)",
            params![key, *mtime as i64, *size as i64],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    let files: i64 = conn
        .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let passages: i64 = conn
        .query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok((files as u64, passages as u64, changed))
}

/// An FTS5 query from plain words: each meaningful word, any of them, best match first.
pub fn fts_query(question: &str) -> Option<String> {
    const STOP: &[&str] = &[
        "the",
        "a",
        "an",
        "and",
        "or",
        "of",
        "to",
        "in",
        "on",
        "for",
        "my",
        "me",
        "i",
        "is",
        "it",
        "what",
        "where",
        "when",
        "which",
        "who",
        "how",
        "find",
        "show",
        "tell",
        "about",
        "from",
        "with",
        "that",
        "this",
        "please",
        "file",
        "files",
        "document",
        "documents",
        "can",
        "you",
        "do",
        "did",
        "does",
        "was",
        "are",
        "be",
    ];
    let words: Vec<String> = question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1 && !STOP.contains(w))
        .take(12)
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!words.is_empty()).then(|| words.join(" OR "))
}

pub fn search_conn(conn: &Connection, question: &str, limit: usize) -> Result<Vec<Hit>, String> {
    let Some(q) = fts_query(question) else {
        return Ok(vec![]);
    };
    let mut st = conn
        .prepare("SELECT path, body FROM passages WHERE passages MATCH ?1 ORDER BY bm25(passages) LIMIT ?2")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map(params![q, limit as i64], |r| {
            Ok(Hit {
                path: r.get(0)?,
                passage: r.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

/// `TOOL: search my files <question>`: the best passages with their files.
pub fn search(app: &AppHandle, question: &str) -> Result<(String, String), String> {
    let state = app.state::<AppState>();
    let p = load(&state);
    if !p.enabled {
        return Err("The file index is off. Turn it on in Settings › Knowledge.".into());
    }
    let conn = open(&db_path(app)?)?;
    let hits = search_conn(&conn, question, 6)?;
    let home = dirs_home();
    if hits.is_empty() {
        return Ok((
            format!("Files · {}", question.trim()),
            "Nothing in your indexed files matches that.".into(),
        ));
    }
    let body = hits
        .iter()
        .map(|h| {
            let shown = home
                .as_ref()
                .and_then(|hm| {
                    Path::new(&h.path)
                        .strip_prefix(hm)
                        .ok()
                        .map(|r| format!("~/{}", r.display()))
                })
                .unwrap_or_else(|| h.path.clone());
            format!("[{shown}]\n{}", h.passage)
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok((format!("Files · {}", question.trim()), body))
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Frees the "reading" mark however the scan ends.
struct Scanning;

impl Scanning {
    fn begin() -> Result<Self, String> {
        let mut s = SCANNING.lock().unwrap_or_else(|e| e.into_inner());
        if *s {
            return Err(BUSY.into());
        }
        *s = true;
        ABORT_SCAN.store(false, Ordering::Release);
        Ok(Self)
    }
}

impl Drop for Scanning {
    fn drop(&mut self) {
        *SCANNING.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

fn run_scan(app: &AppHandle) -> Result<KnowledgePrefs, String> {
    let _reading = Scanning::begin()?;
    let state = app.state::<AppState>();
    let stopped = || ABORT_SCAN.load(Ordering::Acquire);
    let result = (|| -> Result<KnowledgePrefs, String> {
        let mut p = load(&state);
        if !p.enabled {
            return Ok(p);
        }
        let home = dirs_home().ok_or("No home folder.")?;
        let roots = resolve_folders(&p.folders, &home);
        p.status = "Reading your files…".into();
        let _ = store(&state, &p);
        let _ = app.emit("knowledge-changed", &p);
        let (files, passages, changed) = {
            let mut conn = open(&db_path(app)?)?;
            sync_until(&mut conn, &roots, &stopped)?
        };
        // The settings may have changed while the files were read: keep the newest.
        let mut p = load(&state);
        if !p.enabled {
            return Ok(p);
        }
        if stopped() {
            return Err(STOPPED.into());
        }
        p.files = files;
        p.passages = passages;
        p.last_scan = crate::now_secs();
        p.status = format!("{files} files indexed ({changed} new or changed)");
        if changed > 0 {
            crate::cognition::pulse_later(
                app,
                "Learning",
                format!("Read {changed} new or changed documents"),
                true,
            );
        }
        store(&state, &p)?;
        let _ = app.emit("knowledge-changed", &p);
        Ok(p)
    })();
    let mut p = load(&state);
    if !p.enabled {
        // Turned off meanwhile: nothing of the index stays.
        remove_db_files(app);
    } else if let Err(e) = &result {
        if !stopped() {
            p.status = e.clone();
            let _ = store(&state, &p);
        }
    }
    result
}

/// Starts the background re-scan (at launch, then every 30 minutes while on).
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(90));
        let p = load(&app.state::<AppState>());
        if p.enabled && crate::now_secs().saturating_sub(p.last_scan) >= RESCAN_SECS {
            let _ = run_scan(&app);
        }
        std::thread::sleep(Duration::from_secs(5 * 60));
    });
}

#[tauri::command]
pub fn knowledge_get(state: State<'_, AppState>) -> KnowledgePrefs {
    load(&state)
}

#[tauri::command]
pub async fn knowledge_set(
    app: AppHandle,
    enabled: bool,
    folders: Vec<String>,
) -> Result<KnowledgePrefs, String> {
    let state = app.state::<AppState>();
    let home = dirs_home().ok_or("No home folder.")?;
    let clean: Vec<String> = folders
        .iter()
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty())
        .take(12)
        .collect();
    for f in clean.iter().filter(|_| enabled) {
        if resolve_folders(std::slice::from_ref(f), &home).is_empty() {
            return Err(format!("“{f}” is not a folder inside your home folder."));
        }
    }
    let mut p = load(&state);
    p.enabled = enabled;
    p.folders = clean;
    if !enabled {
        p.files = 0;
        p.passages = 0;
        p.last_scan = 0;
        p.status = "Off · index deleted".into();
    } else {
        p.last_scan = 0;
    }
    store(&state, &p)?;
    // A scan that is still running used the old settings: end it.
    ABORT_SCAN.store(true, Ordering::Release);
    if !enabled {
        // Turning it off removes the index from this computer.
        remove_db_files(&app);
    }
    let _ = app.emit("knowledge-changed", &p);
    if enabled {
        let app2 = app.clone();
        std::thread::spawn(move || {
            for _ in 0..240 {
                match run_scan(&app2) {
                    Err(e) if e == BUSY => std::thread::sleep(Duration::from_millis(250)),
                    _ => break,
                }
            }
        });
    }
    Ok(p)
}

#[tauri::command]
pub async fn knowledge_scan(app: AppHandle) -> Result<KnowledgePrefs, String> {
    tauri::async_runtime::spawn_blocking(move || run_scan(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_long_text_with_overlap() {
        let text = "word ".repeat(1000);
        let c = chunks(&text);
        assert!(c.len() >= 4);
        assert!(c.iter().all(|p| p.chars().count() <= CHUNK_CHARS));
        assert!(chunks("   ").is_empty());
    }

    #[test]
    fn builds_queries_from_plain_questions() {
        assert_eq!(
            fts_query("find the contract I signed in March").as_deref(),
            Some("\"contract\"* OR \"signed\"* OR \"march\"*")
        );
        assert_eq!(fts_query("what is it"), None);
    }

    #[test]
    fn the_end_of_a_long_document_is_found_and_scans_by_name() {
        let dir = std::env::temp_dir().join(format!("nx-know-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = "Ordinary words about the project. ".repeat(3_000);
        text.push_str("The zanzibar clause is on the last page.");
        std::fs::write(dir.join("long.txt"), text).unwrap();
        std::fs::write(dir.join("Passport_scan.pdf"), b"%PDF-1.4 only a picture").unwrap();
        let db = dir.join("index.sqlite");
        let mut conn = open(&db).unwrap();
        sync(&mut conn, std::slice::from_ref(&dir)).unwrap();
        let hits = search_conn(&conn, "zanzibar clause", 3).unwrap();
        assert!(hits[0].passage.contains("zanzibar"));
        assert!(search_conn(&conn, "passport", 3).unwrap()[0]
            .path
            .ends_with("Passport_scan.pdf"));
        // An index made by an older version is read again.
        conn.execute_batch("PRAGMA user_version = 1;").unwrap();
        drop(conn);
        let mut conn = open(&db).unwrap();
        assert!(sync(&mut conn, std::slice::from_ref(&dir)).unwrap().2 >= 2);
        // Stopping keeps the error apart from a finished scan.
        conn.execute_batch("DELETE FROM files;").unwrap();
        assert!(sync_until(&mut conn, std::slice::from_ref(&dir), &|| true).is_err());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn indexes_and_finds_documents() {
        let dir = std::env::temp_dir().join(format!("nx-know-{}", std::process::id()));
        let docs = dir.join("docs");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(docs.join("node_modules")).unwrap();
        std::fs::create_dir_all(docs.join(".hidden")).unwrap();
        std::fs::write(
            docs.join("Rental_contract.txt"),
            "This tenancy agreement starts in March. The notice period is two months, in writing.",
        )
        .unwrap();
        std::fs::write(
            docs.join("notes.md"),
            "Pricing meeting: we decided on 49 dollars per seat.",
        )
        .unwrap();
        std::fs::write(
            docs.join("node_modules").join("x.txt"),
            "notice period hidden",
        )
        .unwrap();
        std::fs::write(docs.join(".hidden").join("y.txt"), "notice period hidden").unwrap();
        let mut conn = open(&dir.join("k.sqlite")).unwrap();
        let (files, _, changed) = sync(&mut conn, std::slice::from_ref(&docs)).unwrap();
        assert_eq!((files, changed), (2, 2));
        let hits =
            search_conn(&conn, "what's the notice period in my rental contract?", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path.ends_with("Rental_contract.txt"));
        assert!(hits[0].passage.contains("two months"));
        assert!(search_conn(&conn, "pricing decision", 5).unwrap()[0]
            .passage
            .contains("49 dollars"));
        // unchanged files are not re-read; deleted files leave the index
        assert_eq!(sync(&mut conn, std::slice::from_ref(&docs)).unwrap().2, 0);
        std::fs::remove_file(docs.join("notes.md")).unwrap();
        assert_eq!(sync(&mut conn, std::slice::from_ref(&docs)).unwrap().0, 1);
        assert!(search_conn(&conn, "pricing", 5).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
