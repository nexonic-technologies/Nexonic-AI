//! Phase J tool execution (`files`, `web`, `calendar`) & outcome memory.
//!
//! Every tool enforces its capability permission gate and strict path / SSRF
//! bounds. Action and tool outcomes are stored encrypted in `outcomes.log` so
//! Nexo adapts future suggestions from what succeeded, failed, or was declined.

use std::io::Read;
use std::path::Path;

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::Capability;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::computer::{home_dir, home_path};
use crate::context::fetch_website_text;
use crate::see::allowed;
use crate::AppState;

const OUTCOMES_KEY: &str = "outcomes.log";
const MAX_OUTCOMES: usize = 12;
const MAX_TOOL_BYTES: usize = 32 * 1024;
const MAX_TOOL_CHARS: usize = 6_000;
const MAX_LIST_ITEMS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOutput {
    pub kind: String,
    pub target: String,
    pub title: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeEntry {
    pub kind: String,
    pub target: String,
    pub status: String,
    pub detail: String,
    pub at: u64,
}

/// Reads up to `MAX_TOOL_BYTES` of a UTF-8 text file inside `home`.
pub fn read_home_file(raw: &str, home: &Path) -> Result<ToolOutput, String> {
    let real = home_path(raw, home, Some(false))?;
    if !real.is_file() {
        return Err("Only regular files inside your home folder can be read.".into());
    }
    let mut f = std::fs::File::open(&real).map_err(|e| format!("Could not read file: {e}"))?;
    let mut buf = Vec::new();
    f.by_ref()
        .take((MAX_TOOL_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Could not read file: {e}"))?;
    let over_bytes = buf.len() > MAX_TOOL_BYTES;
    if over_bytes {
        buf.truncate(MAX_TOOL_BYTES);
    }
    if buf.contains(&0) {
        return Err("Binary files cannot be read as text; use Context -> File instead.".into());
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let over_chars = text.chars().count() > MAX_TOOL_CHARS;
    let content: String = text.chars().take(MAX_TOOL_CHARS).collect();
    let name = real
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();
    Ok(ToolOutput {
        kind: "read_file".into(),
        target: raw.trim().to_string(),
        title: format!("File · {name}"),
        content,
        truncated: over_bytes || over_chars,
    })
}

/// Lists non-hidden files and folders inside a folder under `home`.
pub fn list_home_folder(raw: &str, home: &Path) -> Result<ToolOutput, String> {
    let target = if raw.trim().is_empty() {
        "~"
    } else {
        raw.trim()
    };
    let real = home_path(target, home, Some(true))?;
    let mut entries: Vec<String> = Vec::new();
    let rd = std::fs::read_dir(&real).map_err(|e| format!("Could not open folder: {e}"))?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            "/"
        } else {
            ""
        };
        entries.push(format!("{name}{suffix}"));
    }
    entries.sort_by_key(|a| a.to_ascii_lowercase());
    let truncated = entries.len() > MAX_LIST_ITEMS;
    entries.truncate(MAX_LIST_ITEMS);
    let label = real
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("~")
        .to_string();
    let content = if entries.is_empty() {
        "(empty folder)".into()
    } else {
        entries.join("\n")
    };
    Ok(ToolOutput {
        kind: "list_folder".into(),
        target: target.to_string(),
        title: format!("Folder · {label}"),
        content,
        truncated,
    })
}

fn read_calendar(scope: &str) -> Result<ToolOutput, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = scope;
        Err("Calendar inspection is available on macOS for now.".into())
    }
    #[cfg(target_os = "macos")]
    {
        let days = if scope.trim().eq_ignore_ascii_case("today") {
            1
        } else {
            7
        };
        let script = format!(
            "const app = Application('Calendar');\n\
             const now = new Date();\n\
             const end = new Date(now.getTime() + {days} * 86400000);\n\
             const out = [];\n\
             for (const cal of app.calendars()) {{\n\
               const name = cal.name();\n\
               for (const ev of cal.events.whose({{ _and: [{{ startDate: {{ _greaterThanEquals: now }} }}, {{ startDate: {{ _lessThanEquals: end }} }}] }})()) {{\n\
                 out.push(ev.startDate().toISOString().slice(0,16).replace('T',' ') + ' · ' + ev.summary() + ' (' + name + ')');\n\
                 if (out.length >= 20) break;\n\
               }}\n\
               if (out.length >= 20) break;\n\
             }}\n\
             out.join('\\n');"
        );
        let out = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
            .map_err(|e| format!("Could not read Calendar: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "macOS Calendar denied access or is not available.".into()
            } else {
                format!("Calendar error: {err}")
            });
        }
        let body = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let content = if body.is_empty() {
            format!("No calendar events scheduled in the next {days} day(s).")
        } else {
            body
        };
        Ok(ToolOutput {
            kind: "calendar".into(),
            target: if days == 1 {
                "today".into()
            } else {
                "upcoming".into()
            },
            title: if days == 1 {
                "Calendar · Today".into()
            } else {
                "Calendar · Next 7 days".into()
            },
            content,
            truncated: false,
        })
    }
}

/// Runs a permission-gated tool (`read_file`, `list_folder`, `fetch_web`, `calendar`)
/// after checking Auto-review preflight against Custom Rules and capabilities.
#[tauri::command]
pub async fn tool_run(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    target: String,
    confirmed: Option<bool>,
) -> Result<ToolOutput, String> {
    {
        let st = {
            let mem = state.memory.lock().map_err(|e| e.to_string())?;
            crate::rules::load_rules(&mem)
        };
        let mut perms = state.permissions.lock().map_err(|e| e.to_string())?;
        let verdict = crate::rules::evaluate_preflight(
            &mut perms,
            &st,
            nexonic_permissions::ExecutionMode::Interactive,
            &kind,
            &target,
            "",
        );
        if verdict.verdict == "deny" {
            return Err(verdict.reason);
        }
        if verdict.verdict == "ask" && !confirmed.unwrap_or(false) {
            return Err(verdict.reason);
        }
    }
    match kind.as_str() {
        "read_file" => {
            allowed(&state, Capability::FilesAndFolders, "Files & Folders")?;
            let home = home_dir()?;
            tauri::async_runtime::spawn_blocking(move || read_home_file(&target, &home))
                .await
                .map_err(|e| e.to_string())?
        }
        "list_folder" => {
            allowed(&state, Capability::FilesAndFolders, "Files & Folders")?;
            let home = home_dir()?;
            tauri::async_runtime::spawn_blocking(move || list_home_folder(&target, &home))
                .await
                .map_err(|e| e.to_string())?
        }
        "fetch_web" => {
            allowed(&state, Capability::WebsiteContext, "Website context")?;
            let ctx = fetch_website_text(&target).await?;
            Ok(ToolOutput {
                kind,
                target,
                title: ctx.label,
                content: ctx.text,
                truncated: ctx.truncated,
            })
        }
        "calendar" => {
            allowed(&state, Capability::Applications, "Applications")?;
            tauri::async_runtime::spawn_blocking(move || read_calendar(&target))
                .await
                .map_err(|e| e.to_string())?
        }
        "see_screen" => {
            let seen = crate::see::see_screen(app, state).await?;
            let title = if seen.title.is_empty() {
                format!("Screen · {}", seen.app)
            } else {
                format!("Screen · {} — {}", seen.app, seen.title)
            };
            Ok(ToolOutput {
                kind,
                target,
                title,
                content: if seen.text.trim().is_empty() {
                    "(no readable text detected on screen)".into()
                } else {
                    seen.text
                },
                truncated: seen.truncated,
            })
        }
        "screen_ui" => {
            let ui = crate::sensors::see_screen_ui(app, state).await?;
            let title = if ui.title.is_empty() {
                format!("UI Tree · {}", ui.app)
            } else {
                format!("UI Tree · {} — {}", ui.app, ui.title)
            };
            Ok(ToolOutput {
                kind,
                target,
                title,
                content: if ui.summary.trim().is_empty() {
                    "(no accessible UI elements found)".into()
                } else {
                    ui.summary
                },
                truncated: ui.truncated,
            })
        }
        other => Err(format!("Unsupported tool: {other}")),
    }
}

pub fn append_outcome(mut list: Vec<OutcomeEntry>, mut entry: OutcomeEntry) -> Vec<OutcomeEntry> {
    entry.kind = entry.kind.trim().chars().take(32).collect();
    entry.target = entry
        .target
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect();
    entry.status = match entry.status.trim() {
        "done" | "declined" | "failed" => entry.status.trim().to_string(),
        _ => "done".to_string(),
    };
    entry.detail = entry
        .detail
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect();
    list.push(entry);
    if list.len() > MAX_OUTCOMES {
        let drop_n = list.len() - MAX_OUTCOMES;
        list.drain(..drop_n);
    }
    list
}

pub fn format_outcomes_note(list: &[OutcomeEntry]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let lines: Vec<String> = list
        .iter()
        .rev()
        .take(4)
        .map(|o| {
            if o.detail.is_empty() {
                format!("- [{}] {} {}", o.status, o.kind, o.target)
            } else {
                format!("- [{}] {} {}: {}", o.status, o.kind, o.target, o.detail)
            }
        })
        .collect();
    Some(format!(
        "\n\nRecent outcomes on this computer (use to avoid repeating rejected actions and build on what worked):\n{}",
        lines.join("\n")
    ))
}

fn load_outcomes(store: &PersistentMemory) -> Vec<OutcomeEntry> {
    store
        .get_value(OUTCOMES_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn outcomes_prompt(state: &AppState) -> Option<String> {
    let list = state
        .memory
        .lock()
        .ok()
        .map(|m| load_outcomes(&m))
        .unwrap_or_default();
    format_outcomes_note(&list)
}

#[tauri::command]
pub fn outcome_record(
    state: State<'_, AppState>,
    kind: String,
    target: String,
    status: String,
    detail: String,
) -> Result<(), String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let cur = load_outcomes(&mem);
    let next = append_outcome(
        cur,
        OutcomeEntry {
            kind,
            target,
            status,
            detail,
            at: crate::now_secs(),
        },
    );
    let latest = next.last().cloned();
    let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
    mem.put(OUTCOMES_KEY, &json).map_err(|e| e.to_string())?;
    if let Some(ev) = latest {
        let st = match ev.status.as_str() {
            "declined" | "failed" => "blocked",
            _ => "done",
        };
        crate::triggers::record_timeline_in_mem(
            &mut mem,
            "tool",
            &format!("{} · {}", ev.kind, ev.target),
            &ev.detail,
            st,
            None,
        );
    }
    Ok(())
}

#[tauri::command]
pub fn outcome_list(state: State<'_, AppState>) -> Vec<OutcomeEntry> {
    state
        .memory
        .lock()
        .ok()
        .map(|m| load_outcomes(&m))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_file_and_folder_tools_read_safely_and_block_binary() {
        let dir = std::env::temp_dir().join(format!("nx-tools-{}", std::process::id()));
        let sub = dir.join("notes");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("plan.txt"), "Step 1\nStep 2").unwrap();
        std::fs::write(sub.join(".secret"), "hidden").unwrap();
        std::fs::write(sub.join("bin.dat"), b"\x00\x01\x02").unwrap();

        let listed = list_home_folder("~/notes", &dir).unwrap();
        assert!(listed.content.contains("plan.txt"));
        assert!(!listed.content.contains(".secret"));

        let read = read_home_file("~/notes/plan.txt", &dir).unwrap();
        assert_eq!(read.content, "Step 1\nStep 2");
        assert!(!read.truncated);

        assert!(read_home_file("~/notes/bin.dat", &dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn outcome_log_stays_bounded_and_formats_recent_decisions() {
        let mut list = Vec::new();
        for i in 0..16 {
            list = append_outcome(
                list,
                OutcomeEntry {
                    kind: "fetch_web".into(),
                    target: format!("https://example.com/{i}"),
                    status: if i % 2 == 0 { "done" } else { "declined" }.into(),
                    detail: "checked".into(),
                    at: i as u64,
                },
            );
        }
        assert_eq!(list.len(), MAX_OUTCOMES);
        let note = format_outcomes_note(&list).unwrap();
        assert!(note.contains("https://example.com/15"));
        assert!(note.contains("[declined]"));
        assert!(!note.contains("https://example.com/1\n"));
        assert_eq!(format_outcomes_note(&[]), None);
    }
}
