//! Undo list (M107): what Nexo changed, and how to put it back.
//!
//! When a tool changes something that can be reversed, the inverse step is kept
//! here (newest first, up to 30): files created, written, copied, moved or
//! renamed (put back or moved to the Trash — never deleted), text replaced in a
//! Word/Pages/TextEdit document, a spreadsheet cell, and macOS Dark Mode or
//! volume. Undo runs the inverse through the same checks as the original
//! (home-folder boundary, permissions, emergency stop). Trashing a file is not
//! listed: it is already recoverable from the Trash.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

const KEY: &str = "undo.log";
const MAX: usize = 30;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoEntry {
    pub id: String,
    pub at: u64,
    /// What was done, in words ("Moved report.pdf to Documents").
    pub title: String,
    /// The tool that reverses it, and its target.
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub undone: bool,
}

fn load(state: &AppState) -> Vec<UndoEntry> {
    state
        .memory
        .lock()
        .map(|m| crate::learn::load_kv(&m, KEY))
        .unwrap_or_default()
}

fn store(state: &AppState, list: &[UndoEntry]) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    crate::learn::store_kv(&mut m, KEY, &list.to_vec())
}

/// Keeps the inverse of a change.
pub fn record(app: &AppHandle, title: &str, kind: &str, target: &str) {
    let state = app.state::<AppState>();
    let mut list = load(&state);
    let at = crate::now_secs();
    list.insert(
        0,
        UndoEntry {
            id: format!("u{at}-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            at,
            title: title.chars().take(160).collect(),
            kind: kind.into(),
            target: target.into(),
            undone: false,
        },
    );
    list.truncate(MAX);
    let _ = store(&state, &list);
    let _ = app.emit("undo-changed", ());
}

/// Runs an inverse step.
fn run_inverse(app: &AppHandle, e: &UndoEntry) -> Result<String, String> {
    let state = app.state::<AppState>();
    let check =
        |cap: nexonic_permissions::Capability, what: &str| crate::see::allowed(&state, cap, what);
    match e.kind.as_str() {
        "file_op" => {
            check(
                nexonic_permissions::Capability::FilesAndFolders,
                "Files & Folders",
            )?;
            let op = crate::fileops::parse(&e.target)?;
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(std::path::PathBuf::from)
                .ok_or("No home folder.")?;
            crate::fileops::run(&op, &home)
        }
        "document" => {
            check(
                nexonic_permissions::Capability::ComputerAutomation,
                "Computer automation",
            )?;
            crate::appctl::document(&e.target).map(|(_, c)| c)
        }
        "sheet" => {
            check(
                nexonic_permissions::Capability::ComputerAutomation,
                "Computer automation",
            )?;
            crate::appctl::sheet(&e.target).map(|(_, c)| c)
        }
        "os_setting" => {
            check(
                nexonic_permissions::Capability::ComputerAutomation,
                "Computer automation",
            )?;
            let (k, v) = e.target.split_once('|').ok_or("bad undo step")?;
            crate::tools::apply_os_setting(k.trim(), v.trim())
        }
        other => Err(format!("Nexo cannot undo {other} steps.")),
    }
}

fn undo_by(app: &AppHandle, pick: impl Fn(&UndoEntry) -> bool) -> Result<String, String> {
    let state = app.state::<AppState>();
    let mut list = load(&state);
    let i = list
        .iter()
        .position(|e| !e.undone && pick(e))
        .ok_or("Nothing to undo.")?;
    let did = run_inverse(app, &list[i])?;
    list[i].undone = true;
    store(&state, &list)?;
    let _ = app.emit("undo-changed", ());
    Ok(format!("Undid “{}”. {did}", list[i].title))
}

/// `TOOL: undo last` (Nexo, after you say "undo that").
pub fn undo_last(app: &AppHandle) -> Result<String, String> {
    undo_by(app, |_| true)
}

#[tauri::command]
pub fn undo_list(state: State<'_, AppState>) -> Vec<UndoEntry> {
    load(&state)
}

#[tauri::command]
pub async fn undo_run(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || undo_by(&app, |e| e.id == id))
        .await
        .map_err(|e| e.to_string())?
}
