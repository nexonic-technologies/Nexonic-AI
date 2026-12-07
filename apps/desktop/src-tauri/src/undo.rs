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

/// The file operation that reverses `op`, given what `run` reported.
#[cfg(test)]
pub fn file_inverse(op: &crate::fileops::FileOp, summary: &str) -> Option<String> {
    use crate::fileops::FileOp;
    // `run` reports the final paths: "Moved A to B." / "Copied A to B." / "Renamed to B." …
    let after = |word: &str| {
        summary
            .split_once(word)
            .map(|(_, r)| r.trim_end_matches('.').trim().to_string())
    };
    match op {
        FileOp::CreateFolder(_) => after("Created folder ").map(|p| format!("trash | {p}")),
        FileOp::WriteFile(..) => {
            let p = after("Wrote ")?;
            let p = p
                .rsplit_once(" (")
                .map_or(p.clone(), |(a, _)| a.to_string());
            Some(format!("trash | {p}"))
        }
        FileOp::Copy(..) => summary
            .rsplit_once(" to ")
            .map(|(_, r)| format!("trash | {}", r.trim_end_matches('.').trim())),
        FileOp::Move(..) => {
            let rest = summary.strip_prefix("Moved ")?.trim_end_matches('.');
            let (from, to) = rest.rsplit_once(" to ")?;
            Some(format!("move | {to} | {from}"))
        }
        FileOp::Rename(src, _) => {
            let to = after("Renamed to ")?;
            let old_name = std::path::Path::new(src)
                .file_name()?
                .to_string_lossy()
                .to_string();
            Some(format!("rename | {to} | {old_name}"))
        }
        FileOp::AppendFile(..) | FileOp::Trash(_) => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fileops::FileOp;

    #[test]
    fn inverses_of_file_changes() {
        assert_eq!(
            file_inverse(
                &FileOp::Move("a".into(), "b".into()),
                "Moved /Users/me/Downloads/a.pdf to /Users/me/Documents/a.pdf."
            ),
            Some("move | /Users/me/Documents/a.pdf | /Users/me/Downloads/a.pdf".into())
        );
        assert_eq!(
            file_inverse(
                &FileOp::Copy("a".into(), "b".into()),
                "Copied /h/a.txt to /h/b/a.txt."
            ),
            Some("trash | /h/b/a.txt".into())
        );
        assert_eq!(
            file_inverse(
                &FileOp::WriteFile("x".into(), "t".into()),
                "Wrote /h/notes.md (12 characters)."
            ),
            Some("trash | /h/notes.md".into())
        );
        assert_eq!(
            file_inverse(
                &FileOp::CreateFolder("x".into()),
                "Created folder /h/Projects."
            ),
            Some("trash | /h/Projects".into())
        );
        assert_eq!(
            file_inverse(
                &FileOp::Rename("~/Docs/old.txt".into(), "new.txt".into()),
                "Renamed to /h/Docs/new.txt."
            ),
            Some("rename | /h/Docs/new.txt | old.txt".into())
        );
        assert_eq!(
            file_inverse(&FileOp::Trash("x".into()), "Moved x to the Trash"),
            None
        );
        assert_eq!(
            file_inverse(
                &FileOp::Move("a".into(), "b".into()),
                "Moved /h/note to self.txt to /h/Archive/note.txt."
            ),
            Some("move | /h/Archive/note.txt | /h/note to self.txt".into())
        );
    }
}
