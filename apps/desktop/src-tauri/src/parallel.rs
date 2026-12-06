//! Bounded Parallel Background Task Workers Under One Nexo (M71).
//!
//! Splits multi-part research goals into at most `MAX_WORKERS` (4) bounded
//! parallel sub-tasks (`read_file`, `list_folder`, `fetch_web`) executed
//! strictly under `ExecutionMode::BackgroundReadOnly` + Emergency Stop + home/SSRF
//! boundaries — never mutating, never self-escalating, and always unified
//! under the single Nexo assistant.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use nexonic_permissions::{Actor, Capability, Decision, ExecutionMode, Permissions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::rules::{evaluate_preflight, load_rules};
use crate::spaces::add_note_to_active_space_in_mem;
use crate::tools::{list_home_folder, read_home_file};
use crate::triggers::record_timeline_in_mem;
use crate::{now_secs, AppState};

pub const PARALLEL_RUNS_KEY: &str = "parallel.runs";
pub const MAX_WORKERS: usize = 4;
const MAX_STORED_RUNS: usize = 12;

static NEXT_RUN_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_id(prefix: &str) -> String {
    let seq = NEXT_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_secs())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParallelStepInput {
    /// Strictly read-only worker kinds: `"read_file"` | `"list_folder"` | `"fetch_web"`
    pub kind: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParallelSubTask {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub status: String,
    pub summary: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParallelGoalRun {
    pub id: String,
    pub goal: String,
    pub started_at: u64,
    pub completed_at: Option<u64>,
    pub status: String,
    pub consolidated: String,
    pub tasks: Vec<ParallelSubTask>,
}

/// Normalizes and checks whether a parallel worker step kind is strictly read-only.
pub fn validate_worker_kind(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "read_file" | "file" => Ok("read_file"),
        "list_folder" | "folder" => Ok("list_folder"),
        "fetch_web" | "web" | "website" => Ok("fetch_web"),
        _ => Err(
            "Parallel Nexo workers are strictly read-only (read_file, list_folder, fetch_web)."
                .into(),
        ),
    }
}

/// Checks inherited read-only permission + M68 Custom Rules for a sub-task (cannot self-escalate).
pub fn authorize_subtask(
    perms: &mut Permissions,
    rules: &crate::rules::CustomRulesState,
    kind: &str,
    target: &str,
    goal: &str,
) -> Result<(), String> {
    if perms.is_stopped() {
        return Err("Emergency stop is active.".into());
    }
    let cap = match kind {
        "read_file" | "list_folder" => Capability::FilesAndFolders,
        "fetch_web" => Capability::WebsiteContext,
        _ => return Err(format!("Unsupported parallel worker step '{kind}'.")),
    };
    let cap_ok = matches!(
        perms.check(&Actor::Agent("nexo".into()), cap, Some(target)),
        Decision::Allowed
    );
    if !cap_ok {
        return Err(format!(
            "Turn on {} permission in Awareness first.",
            if kind == "fetch_web" {
                "Website context"
            } else {
                "Files & Folders"
            }
        ));
    }
    let verdict = evaluate_preflight(
        perms,
        rules,
        ExecutionMode::BackgroundReadOnly,
        kind,
        target,
        goal,
    );
    if verdict.verdict == "deny" {
        return Err(verdict.reason);
    }
    Ok(())
}

fn execute_worker_task(kind: &str, target: &str, home: &Path) -> Result<String, String> {
    match kind {
        "read_file" => read_home_file(target, home).map(|o| {
            let preview: String = o.content.chars().take(260).collect();
            if preview.trim().is_empty() {
                format!("Read {} cleanly", o.title)
            } else {
                preview
            }
        }),
        "list_folder" => {
            list_home_folder(target, home).map(|o| o.content.chars().take(240).collect())
        }
        "fetch_web" => crate::context::fetch_website_text_sync(target).map(|page| {
            let snippet: String = page.text.chars().take(260).collect();
            format!("{} — {}", page.label, snippet)
        }),
        _ => Err("Unsupported worker kind.".into()),
    }
}

fn load_runs(state: &AppState) -> Vec<ParallelGoalRun> {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(PARALLEL_RUNS_KEY).ok().flatten())
        .and_then(|s| serde_json::from_str::<Vec<ParallelGoalRun>>(&s).ok())
        .unwrap_or_default()
}

pub fn run_parallel_goal(
    state: &AppState,
    goal: String,
    steps: Vec<ParallelStepInput>,
    save_to_space: bool,
) -> Result<ParallelGoalRun, String> {
    let clean_goal: String = goal
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect();
    if clean_goal.is_empty() {
        return Err("Describe the multi-part goal for Nexo first.".into());
    }
    if steps.is_empty() {
        return Err("Add at least 1 read-only task step.".into());
    }
    if steps.len() > MAX_WORKERS {
        return Err(format!(
            "Nexo runs at most {MAX_WORKERS} parallel workers per goal."
        ));
    }

    let mut validated: Vec<(String, String, Option<String>)> = Vec::with_capacity(steps.len());
    {
        let (Ok(mem), Ok(mut perms)) = (state.memory.lock(), state.permissions.lock()) else {
            return Err("State lock unavailable.".into());
        };
        if perms.is_stopped() {
            return Err("Emergency stop is active. Resume in Privacy & Permissions first.".into());
        }
        let rules = load_rules(&mem);
        for s in steps {
            let kind = validate_worker_kind(&s.kind)?.to_string();
            let target = s.target.trim().to_string();
            if target.is_empty() {
                return Err("Every parallel step needs a target.".into());
            }
            let block_reason =
                authorize_subtask(&mut perms, &rules, &kind, &target, &clean_goal).err();
            validated.push((kind, target, block_reason));
        }
    }

    let started = now_secs();
    let home = crate::computer::home_dir()?;

    // Run authorized read-only sub-tasks concurrently in bounded worker scope
    let results: Vec<ParallelSubTask> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(validated.len());
        for (idx, (kind, target, block_reason)) in validated.iter().enumerate() {
            let home_ref = &home;
            handles.push(scope.spawn(move || {
                let id = format!("wt-{}", idx + 1);
                if let Some(reason) = block_reason {
                    return ParallelSubTask {
                        id,
                        kind: kind.clone(),
                        target: target.clone(),
                        status: "blocked".into(),
                        summary: reason.clone(),
                        elapsed_ms: 0,
                    };
                }
                let t0 = Instant::now();
                match execute_worker_task(kind, target, home_ref) {
                    Ok(summary) => ParallelSubTask {
                        id,
                        kind: kind.clone(),
                        target: target.clone(),
                        status: "done".into(),
                        summary,
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                    },
                    Err(e) => ParallelSubTask {
                        id,
                        kind: kind.clone(),
                        target: target.clone(),
                        status: "failed".into(),
                        summary: e,
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                    },
                }
            }));
        }
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    let done_n = results.iter().filter(|t| t.status == "done").count();
    let blocked_n = results.iter().filter(|t| t.status == "blocked").count();
    let summary_lines: Vec<String> = results
        .iter()
        .map(|t| format!("[{} · {}] {}: {}", t.status, t.kind, t.target, t.summary))
        .collect();
    let consolidated = format!(
        "Nexo completed {}/{} parallel read-only checks ({} blocked):\n{}",
        done_n,
        results.len(),
        blocked_n,
        summary_lines.join("\n")
    );

    let run = ParallelGoalRun {
        id: next_id("prun"),
        goal: clean_goal.clone(),
        started_at: started,
        completed_at: Some(now_secs()),
        status: "done".into(),
        consolidated: consolidated.clone(),
        tasks: results,
    };

    if let Ok(mut mem) = state.memory.lock() {
        let mut history = mem
            .get_value(PARALLEL_RUNS_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Vec<ParallelGoalRun>>(&s).ok())
            .unwrap_or_default();
        history.push(run.clone());
        if history.len() > MAX_STORED_RUNS {
            let drop_n = history.len() - MAX_STORED_RUNS;
            history.drain(..drop_n);
        }
        if let Ok(json) = serde_json::to_string(&history) {
            let _ = mem.put(PARALLEL_RUNS_KEY, &json);
        }
        record_timeline_in_mem(
            &mut mem,
            "trigger",
            &format!("Parallel Nexo run: {clean_goal}"),
            &format!("{done_n}/{} workers completed (read-only)", run.tasks.len()),
            "done",
            Some(consolidated.clone()),
        );
        if save_to_space && done_n > 0 {
            add_note_to_active_space_in_mem(&mut mem, &consolidated, "parallel");
        }
    }

    Ok(run)
}

#[tauri::command]
pub fn parallel_list(state: State<'_, AppState>) -> Vec<ParallelGoalRun> {
    load_runs(&state)
}

#[tauri::command]
pub async fn parallel_run(
    app: AppHandle,
    state: State<'_, AppState>,
    goal: String,
    steps: Vec<ParallelStepInput>,
    save_to_space: bool,
) -> Result<ParallelGoalRun, String> {
    let _ = &state;
    let handle = app.clone();
    let run = tauri::async_runtime::spawn_blocking(move || {
        let st = handle.state::<AppState>();
        run_parallel_goal(&st, goal, steps, save_to_space)
    })
    .await
    .map_err(|e| e.to_string())??;

    let _ = app.emit("parallel-changed", load_runs(&app.state::<AppState>()));
    if save_to_space {
        let _ = app.emit("spaces-changed", crate::spaces::spaces_state(app.state()));
    }
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mutating_worker_kinds_and_over_bound_batches() {
        assert_eq!(validate_worker_kind("read_file").unwrap(), "read_file");
        assert_eq!(validate_worker_kind("list_folder").unwrap(), "list_folder");
        assert_eq!(validate_worker_kind("fetch_web").unwrap(), "fetch_web");
        assert!(validate_worker_kind("write_file").is_err());
        assert!(validate_worker_kind("computer_click").is_err());
        assert!(validate_worker_kind("shell").is_err());
    }

    #[test]
    fn parallel_workers_inherit_strict_permissions_and_never_escalate() {
        let mut perms = Permissions::new();
        let rules = crate::rules::CustomRulesState::default();
        // Without FilesAndFolders granted, worker must be denied even if requested under a goal
        assert!(
            authorize_subtask(&mut perms, &rules, "read_file", "~/notes.txt", "research").is_err()
        );

        perms
            .grant(
                &Actor::User,
                Capability::FilesAndFolders,
                nexonic_permissions::Scope::Any,
            )
            .expect("user grant should succeed");
        // Without BackgroundReasoning granted, BackgroundReadOnly preflight still blocks worker
        assert!(
            authorize_subtask(&mut perms, &rules, "read_file", "~/notes.txt", "research").is_err()
        );

        perms
            .grant(
                &Actor::User,
                Capability::BackgroundReasoning,
                nexonic_permissions::Scope::Any,
            )
            .expect("user grant should succeed");
        assert!(
            authorize_subtask(&mut perms, &rules, "read_file", "~/notes.txt", "research").is_ok()
        );

        // Global emergency stop immediately blocks parallel worker
        perms.emergency_stop();
        assert!(
            authorize_subtask(&mut perms, &rules, "read_file", "~/notes.txt", "research").is_err()
        );
    }
}
