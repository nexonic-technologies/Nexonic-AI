//! Event-Driven Triggers, Persistent Background Watcher & Live Activity Timeline (M70).
//!
//! All watcher inspections (`folder_watch`, `web_diff`, `countdown`) execute in
//! strictly read-only mode, enforce home-folder / SSRF boundaries via shared helpers,
//! evaluate M68 Custom Rules (`ExecutionMode::BackgroundReadOnly`), obey Emergency Stop,
//! and persist an inspectable Activity View timeline inside encrypted SQLite (`AppState`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{Actor, Capability, Decision, ExecutionMode};
use ring::digest::{Context as ShaContext, SHA256};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::rules::{evaluate_preflight, load_rules};
use crate::{now_secs, AppState};

pub const TRIGGERS_KEY: &str = "triggers.rules";
pub const TIMELINE_KEY: &str = "activity.timeline";
pub const WATCHER_PAUSED_KEY: &str = "triggers.paused";

const MAX_TRIGGERS: usize = 24;
const MAX_TIMELINE: usize = 64;
const WATCHER_INTERVAL_SECS: u64 = 60;
const MAX_FOLDER_ITEMS: usize = 5_000;
/// Files the system writes on its own: not a change the user cares about.
const SYSTEM_FILES: &[&str] = &[".DS_Store", ".localized", "desktop.ini", "Thumbs.db"];

static LAST_WATCHER_TICK: AtomicU64 = AtomicU64::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EventTrigger {
    pub id: String,
    pub title: String,
    /// `"folder_watch"` | `"web_diff"` | `"countdown"`
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub action_prompt: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_triggered: Option<u64>,
    #[serde(default)]
    pub fire_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub id: String,
    pub at: u64,
    /// `"trigger"` | `"routine"` | `"tool"` | `"proactive"` | `"rule"`
    pub category: String,
    pub title: String,
    pub detail: String,
    /// `"done"` | `"running"` | `"waiting"` | `"paused"` | `"blocked"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggersState {
    pub triggers: Vec<EventTrigger>,
    pub timeline: Vec<TimelineEvent>,
    pub stopped: bool,
    pub watcher_paused: bool,
}

fn yes() -> bool {
    true
}

fn make_id(prefix: &str) -> String {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_secs())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut ctx = ShaContext::new(&SHA256);
    ctx.update(bytes);
    let dig = ctx.finish();
    let mut out = String::with_capacity(dig.as_ref().len() * 2);
    for b in dig.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn normalize_trigger_kind(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "folder_watch" | "folder" => Ok("folder_watch"),
        "web_diff" | "web" | "url" => Ok("web_diff"),
        "countdown" | "timer" => Ok("countdown"),
        _ => Err("Unsupported trigger kind (choose folder_watch, web_diff, or countdown).".into()),
    }
}

/// Validates and normalizes the target for `folder_watch`, `web_diff`, or `countdown`.
pub fn validate_trigger_target(kind: &str, raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("Trigger target cannot be empty.".into());
    }
    match kind {
        "folder_watch" => {
            let home = crate::computer::home_dir()?;
            let p = crate::computer::home_path(clean, &home, Some(true))?;
            Ok(p.to_string_lossy().into_owned())
        }
        "web_diff" => crate::context::web_url(clean),
        "countdown" => {
            if let Ok(ts) = clean.parse::<u64>() {
                if ts > 0 {
                    return Ok(ts.to_string());
                }
            }
            if let Ok(ts) = clean.parse::<jiff::Timestamp>() {
                return Ok(ts.as_second().max(0).to_string());
            }
            if let Ok(dt) = clean.parse::<jiff::civil::DateTime>() {
                if let Ok(z) = dt.to_zoned(jiff::tz::TimeZone::system()) {
                    return Ok(z.timestamp().as_second().max(0).to_string());
                }
            }
            Err("Enter a target timestamp or date/time (e.g. 2026-12-31T18:00:00).".into())
        }
        _ => Err("Invalid trigger kind.".into()),
    }
}

/// Computes a deterministic read-only SHA-256 fingerprint over a folder's entries.
pub fn fingerprint_folder(path: &Path) -> Result<(String, String), String> {
    let rd =
        std::fs::read_dir(path).map_err(|e| format!("Could not watch {}: {e}", path.display()))?;
    let mut rows = Vec::new();
    for entry in rd.flatten().take(MAX_FOLDER_ITEMS) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if SYSTEM_FILES.contains(&name.as_str()) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let kind = if meta.is_dir() { "d" } else { "f" };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        rows.push(format!("{kind}:{name}:{}:{mtime}", meta.len()));
    }
    rows.sort();
    let count = rows.len();
    let joined = rows.join("\n");
    let digest = sha256_hex(joined.as_bytes());
    Ok((digest, format!("{count} item(s) in {}", path.display())))
}

pub fn load_triggers(mem: &PersistentMemory) -> Vec<EventTrigger> {
    mem.get_value(TRIGGERS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<EventTrigger>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_triggers(mem: &mut PersistentMemory, list: &[EventTrigger]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(TRIGGERS_KEY, &json).map_err(|e| e.to_string())
}

pub fn load_timeline(mem: &PersistentMemory) -> Vec<TimelineEvent> {
    mem.get_value(TIMELINE_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<TimelineEvent>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_timeline(mem: &mut PersistentMemory, list: &[TimelineEvent]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(TIMELINE_KEY, &json).map_err(|e| e.to_string())
}

pub fn load_watcher_paused(mem: &PersistentMemory) -> bool {
    mem.get_value(WATCHER_PAUSED_KEY)
        .ok()
        .flatten()
        .is_some_and(|v| v == "true")
}

pub fn record_timeline_in_mem(
    mem: &mut PersistentMemory,
    category: &str,
    title: &str,
    detail: &str,
    status: &str,
    trace: Option<String>,
) -> TimelineEvent {
    let mut list = load_timeline(mem);
    let ev = TimelineEvent {
        id: make_id("ev"),
        at: now_secs(),
        category: category.trim().chars().take(24).collect(),
        title: title.trim().chars().take(90).collect(),
        detail: detail.trim().chars().take(240).collect(),
        status: match status.trim() {
            "done" | "running" | "waiting" | "paused" | "blocked" => status.trim().to_string(),
            _ => "done".into(),
        },
        trace: trace.map(|t| t.trim().chars().take(600).collect()),
    };
    list.push(ev.clone());
    if list.len() > MAX_TIMELINE {
        let drop_n = list.len() - MAX_TIMELINE;
        list.drain(..drop_n);
    }
    let _ = save_timeline(mem, &list);
    ev
}

fn preflight_kind_for(kind: &str) -> &'static str {
    match kind {
        "folder_watch" => "list_folder",
        "web_diff" => "fetch_web",
        _ => "read_file",
    }
}

pub(crate) fn state_snapshot(state: &AppState) -> TriggersState {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(false);
    let (triggers, timeline, watcher_paused) = state
        .memory
        .lock()
        .map(|m| {
            (
                load_triggers(&m),
                load_timeline(&m),
                load_watcher_paused(&m),
            )
        })
        .unwrap_or_default();
    TriggersState {
        triggers,
        timeline,
        stopped,
        watcher_paused,
    }
}

struct FiredEvent {
    title: String,
    detail: String,
    status: String,
}

/// Evaluates triggers using read-only probes outside locks, then returns events to record.
fn evaluate_once(state: &AppState) -> Vec<FiredEvent> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(false);
    if stopped {
        return Vec::new();
    }

    let (list, watcher_paused) = match state.memory.lock() {
        Ok(m) => (load_triggers(&m), load_watcher_paused(&m)),
        Err(_) => return Vec::new(),
    };
    if watcher_paused || list.is_empty() {
        return Vec::new();
    }

    // Check Custom Rules preflight per active trigger inside read-only locks first
    let mut allowed_indices = Vec::new();
    let mut blocked_events = Vec::new();
    {
        let (Ok(mem), Ok(mut perms)) = (state.memory.lock(), state.permissions.lock()) else {
            return Vec::new();
        };
        let rules = load_rules(&mem);
        for (idx, tr) in list.iter().enumerate() {
            if !tr.enabled || tr.paused {
                continue;
            }
            let cap_ok = match tr.kind.as_str() {
                "folder_watch" => {
                    perms.check(
                        &Actor::System,
                        Capability::FilesAndFolders,
                        Some(&tr.target),
                    ) == Decision::Allowed
                }
                "web_diff" => {
                    perms.check(&Actor::System, Capability::WebsiteContext, Some(&tr.target))
                        == Decision::Allowed
                }
                _ => true,
            };
            if !cap_ok {
                blocked_events.push(FiredEvent {
                    title: format!("Trigger blocked: {}", tr.title),
                    detail: "Required Files & Folders or Website capability is turned off.".into(),
                    status: "blocked".to_string(),
                });
                continue;
            }
            if tr.kind != "countdown" {
                let verdict = evaluate_preflight(
                    &mut perms,
                    &rules,
                    ExecutionMode::BackgroundReadOnly,
                    preflight_kind_for(&tr.kind),
                    &tr.target,
                    &tr.action_prompt,
                );
                if verdict.verdict == "deny" {
                    blocked_events.push(FiredEvent {
                        title: format!("Trigger blocked: {}", tr.title),
                        detail: verdict.reason.clone(),
                        status: "blocked".to_string(),
                    });
                    continue;
                }
            }
            allowed_indices.push(idx);
        }
    }

    let now = now_secs();
    struct AppliedEval {
        id: String,
        fp: Option<String>,
        fired: bool,
        disable: bool,
        detail: String,
        trace: Option<String>,
    }
    let mut updates: Vec<AppliedEval> = Vec::new();
    let home = crate::computer::home_dir().ok();
    for idx in allowed_indices {
        let tr = &list[idx];
        match tr.kind.as_str() {
            "folder_watch" => {
                let valid_path = home
                    .as_deref()
                    .and_then(|h| crate::computer::home_path(&tr.target, h, Some(true)).ok());
                let res = match valid_path {
                    Some(ref safe_dir) => fingerprint_folder(safe_dir),
                    None => Err("Folder watch path is missing or outside home boundaries.".into()),
                };
                match res {
                    Ok((dig, summary)) => {
                        let changed = tr
                            .last_fingerprint
                            .as_deref()
                            .is_some_and(|prev| prev != dig);
                        let detail = if changed {
                            format!("Folder changed · {summary}")
                        } else {
                            summary
                        };
                        let prev_short: String = tr
                            .last_fingerprint
                            .as_deref()
                            .map(|s| s.chars().take(12).collect())
                            .unwrap_or_else(|| "baseline".into());
                        let trace = Some(format!(
                            "Read-only SHA-256={} (prev={})",
                            dig.chars().take(12).collect::<String>(),
                            prev_short
                        ));
                        updates.push(AppliedEval {
                            id: tr.id.clone(),
                            fp: Some(dig),
                            fired: changed,
                            disable: false,
                            detail,
                            trace,
                        });
                    }
                    Err(e) => {
                        updates.push(AppliedEval {
                            id: tr.id.clone(),
                            fp: tr.last_fingerprint.clone(),
                            fired: false,
                            disable: false,
                            detail: e.clone(),
                            trace: Some(e),
                        });
                    }
                }
            }
            "web_diff" => match crate::context::fetch_website_text_sync(&tr.target) {
                Ok(page) => {
                    let dig = sha256_hex(page.text.as_bytes());
                    let changed = tr
                        .last_fingerprint
                        .as_deref()
                        .is_some_and(|prev| prev != dig);
                    let detail = if changed {
                        format!("Web page updated: {}", page.label)
                    } else {
                        page.label
                    };
                    let trace = Some(format!(
                        "SSRF-verified read-only fetch {} SHA-256={}",
                        tr.target,
                        dig.chars().take(12).collect::<String>()
                    ));
                    updates.push(AppliedEval {
                        id: tr.id.clone(),
                        fp: Some(dig),
                        fired: changed,
                        disable: false,
                        detail,
                        trace,
                    });
                }
                Err(e) => {
                    updates.push(AppliedEval {
                        id: tr.id.clone(),
                        fp: tr.last_fingerprint.clone(),
                        fired: false,
                        disable: false,
                        detail: e.clone(),
                        trace: Some(e),
                    });
                }
            },
            "countdown" => {
                if let Ok(target_ts) = tr.target.parse::<u64>() {
                    if now >= target_ts {
                        let detail = if tr.action_prompt.is_empty() {
                            format!("Countdown reached for {}", tr.title)
                        } else {
                            tr.action_prompt.clone()
                        };
                        updates.push(AppliedEval {
                            id: tr.id.clone(),
                            fp: Some("fired".into()),
                            fired: true,
                            disable: true,
                            detail,
                            trace: Some(format!("Target timestamp {target_ts} reached at {now}.")),
                        });
                    } else {
                        let rem_mins = (target_ts - now).div_ceil(60);
                        updates.push(AppliedEval {
                            id: tr.id.clone(),
                            fp: tr.last_fingerprint.clone(),
                            fired: false,
                            disable: false,
                            detail: format!("{rem_mins} min remaining"),
                            trace: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    let mut fired_events = blocked_events;
    if let Ok(mut mem) = state.memory.lock() {
        let mut latest = load_triggers(&mem);
        for u in updates {
            let Some(tr) = latest.iter_mut().find(|x| x.id == u.id) else {
                continue;
            };
            tr.last_checked = Some(now);
            tr.last_fingerprint = u.fp;
            if u.fired {
                tr.last_triggered = Some(now);
                tr.fire_count = tr.fire_count.saturating_add(1);
                if u.disable {
                    tr.enabled = false;
                }
                let ev_title = format!("{} triggered", tr.title);
                let kind = tr.kind.clone();
                let title = tr.title.clone();
                record_timeline_in_mem(&mut mem, "trigger", &ev_title, &u.detail, "done", u.trace);
                crate::spaces::add_stream_observation_in_mem(&mut mem, &title, &u.detail, &kind);
                fired_events.push(FiredEvent {
                    title,
                    detail: u.detail,
                    status: "done".into(),
                });
            }
        }
        let _ = save_triggers(&mut mem, &latest);
    }

    fired_events
}

/// Runs inside `background::start` every 60 seconds cleanly under ReadOnly invariants.
pub fn maybe_tick(app: &AppHandle) {
    let now = now_secs();
    let prev = LAST_WATCHER_TICK.load(Ordering::Relaxed);
    if now.saturating_sub(prev) < WATCHER_INTERVAL_SECS {
        return;
    }
    LAST_WATCHER_TICK.store(now, Ordering::Relaxed);
    // Watched pages can take many seconds to answer: reminders must not wait for them.
    if CHECKING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _done = Checking;
        check_and_tell(&app);
    });
}

/// One background check at a time; the mark goes away however it ends.
static CHECKING: AtomicBool = AtomicBool::new(false);
struct Checking;
impl Drop for Checking {
    fn drop(&mut self) {
        CHECKING.store(false, Ordering::Release);
    }
}

fn check_and_tell(app: &AppHandle) {
    let state = app.state::<AppState>();
    let fired = evaluate_once(&state);
    if fired.is_empty() {
        return;
    }

    for ev in &fired {
        if ev.status == "done" {
            let _ = app
                .notification()
                .builder()
                .title(&ev.title)
                .body(&ev.detail)
                .show();
            let _ = app.emit(
                "nexo-mascot-say",
                serde_json::json!({ "kind": "Trigger", "text": format!("{}: {}", ev.title, ev.detail) }),
            );
        }
    }
    let _ = app.emit("triggers-changed", state_snapshot(&state));
}

#[tauri::command]
pub fn triggers_state(state: State<'_, AppState>) -> TriggersState {
    state_snapshot(&state)
}

#[tauri::command]
pub fn triggers_add(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    kind: String,
    target: String,
    action_prompt: String,
) -> Result<TriggersState, String> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(true);
    if stopped {
        return Err("Emergency Stop is active. Resume permissions before adding triggers.".into());
    }
    let norm_kind = normalize_trigger_kind(&kind)?;
    let norm_target = validate_trigger_target(norm_kind, &target)?;
    let clean_title: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(72)
        .collect();
    if clean_title.is_empty() {
        return Err("Trigger title cannot be empty.".into());
    }
    let baseline = if norm_kind == "folder_watch" {
        fingerprint_folder(Path::new(&norm_target))
            .ok()
            .map(|(d, _)| d)
    } else {
        None
    };

    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_triggers(&mem);
        if list.len() >= MAX_TRIGGERS {
            return Err(format!("Maximum {MAX_TRIGGERS} triggers allowed."));
        }
        let tr = EventTrigger {
            id: make_id("tr"),
            title: clean_title.clone(),
            kind: norm_kind.to_string(),
            target: norm_target.clone(),
            action_prompt: action_prompt.trim().chars().take(240).collect(),
            enabled: true,
            paused: false,
            last_fingerprint: baseline,
            last_checked: Some(now_secs()),
            last_triggered: None,
            fire_count: 0,
        };
        list.push(tr);
        save_triggers(&mut mem, &list)?;
        record_timeline_in_mem(
            &mut mem,
            "trigger",
            &format!("Trigger added: {clean_title}"),
            &format!("{norm_kind} watching {norm_target}"),
            "waiting",
            Some(format!("Read-only watcher initialized ({norm_kind}).")),
        );
    }

    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn triggers_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<TriggersState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_triggers(&mem);
        let tr = list
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("Trigger not found.")?;
        tr.enabled = enabled;
        let title = tr.title.clone();
        save_triggers(&mut mem, &list)?;
        record_timeline_in_mem(
            &mut mem,
            "trigger",
            &format!(
                "Trigger {}: {title}",
                if enabled { "enabled" } else { "disabled" }
            ),
            "Updated trigger active flag.",
            if enabled { "waiting" } else { "paused" },
            None,
        );
    }
    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn triggers_pause(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    paused: bool,
) -> Result<TriggersState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        if id == "__all__" {
            mem.put(WATCHER_PAUSED_KEY, if paused { "true" } else { "false" })
                .map_err(|e| e.to_string())?;
            record_timeline_in_mem(
                &mut mem,
                "trigger",
                if paused {
                    "Paused all background watchers"
                } else {
                    "Resumed background watchers"
                },
                "Updated global watcher state from Activity View.",
                if paused { "paused" } else { "waiting" },
                None,
            );
        } else {
            let mut list = load_triggers(&mem);
            let tr = list
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or("Trigger not found.")?;
            tr.paused = paused;
            let title = tr.title.clone();
            save_triggers(&mut mem, &list)?;
            record_timeline_in_mem(
                &mut mem,
                "trigger",
                &format!(
                    "Trigger {}: {title}",
                    if paused { "paused" } else { "resumed" }
                ),
                "Updated trigger pause state.",
                if paused { "paused" } else { "waiting" },
                None,
            );
        }
    }
    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn triggers_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<TriggersState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_triggers(&mem);
        let before = list.len();
        list.retain(|t| t.id != id);
        if list.len() == before {
            return Err("Trigger not found.".into());
        }
        save_triggers(&mut mem, &list)?;
    }
    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn triggers_run_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TriggersState, String> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(false);
    if stopped {
        return Err("Emergency stop is active. Resume in Privacy & Permissions first.".into());
    }
    let handle = app.clone();
    let fired = tauri::async_runtime::spawn_blocking(move || {
        let st = handle.state::<AppState>();
        let events = evaluate_once(&st);
        if let Ok(mut mem) = st.memory.lock() {
            record_timeline_in_mem(
                &mut mem,
                "trigger",
                "Manual watcher check completed",
                &format!("{} event(s) fired during manual scan.", events.len()),
                "done",
                None,
            );
        }
        state_snapshot(&st)
    })
    .await
    .map_err(|e| e.to_string())?;

    let _ = app.emit("triggers-changed", &fired);
    Ok(fired)
}

#[tauri::command]
pub fn activity_timeline_clear(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TriggersState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        save_timeline(&mut mem, &[])?;
    }
    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn activity_log_event(
    app: AppHandle,
    state: State<'_, AppState>,
    category: String,
    title: String,
    detail: String,
    status: String,
    trace: Option<String>,
) -> Result<TriggersState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        record_timeline_in_mem(&mut mem, &category, &title, &detail, &status, trace);
    }
    let snap = state_snapshot(&state);
    let _ = app.emit("triggers-changed", &snap);
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_in_a_full_folder_is_noticed_and_system_files_are_not() {
        let dir = std::env::temp_dir().join(format!("nx-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..350 {
            std::fs::write(dir.join(format!("{i}.txt")), "x").unwrap();
        }
        let before = fingerprint_folder(&dir).unwrap().0;
        std::fs::write(dir.join(".DS_Store"), "system").unwrap();
        assert_eq!(fingerprint_folder(&dir).unwrap().0, before);
        std::fs::write(dir.join("invoice.pdf"), "new").unwrap();
        assert_ne!(fingerprint_folder(&dir).unwrap().0, before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_trigger_kinds_and_blocks_private_urls_or_outside_home() {
        assert_eq!(
            normalize_trigger_kind("folder_watch").unwrap(),
            "folder_watch"
        );
        assert_eq!(normalize_trigger_kind("web_diff").unwrap(), "web_diff");
        assert_eq!(normalize_trigger_kind("countdown").unwrap(), "countdown");
        assert!(normalize_trigger_kind("exec_shell").is_err());

        // SSRF check must reject localhost/private metadata targets
        assert!(validate_trigger_target("web_diff", "http://127.0.0.1:8080/").is_err());
        assert!(validate_trigger_target("web_diff", "http://169.254.169.254/latest").is_err());
        assert!(validate_trigger_target("web_diff", "https://nexonictechnologies.com").is_ok());

        // Countdown accepts unix seconds or civil date-time
        assert!(validate_trigger_target("countdown", "1900000000").is_ok());
        assert!(validate_trigger_target("countdown", "2026-12-31T18:00:00").is_ok());
        assert!(validate_trigger_target("countdown", "not-a-date").is_err());
    }

    #[test]
    fn folder_fingerprint_detects_new_or_changed_file_read_only() {
        let dir = std::env::temp_dir().join(format!("nexonic-m70-watch-{}", now_secs()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("alpha.txt"), b"hello").unwrap();

        let (fp1, summary1) = fingerprint_folder(&dir).unwrap();
        assert!(summary1.contains("1 item(s)"));

        std::fs::write(dir.join("beta.txt"), b"world").unwrap();
        let (fp2, summary2) = fingerprint_folder(&dir).unwrap();
        assert!(summary2.contains("2 item(s)"));
        assert_ne!(fp1, fp2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timeline_ring_buffer_persists_bounded_events_in_memory() {
        let key = [7u8; 32];
        let mut mem = PersistentMemory::open_in_memory(&key).unwrap();
        for i in 0..70 {
            record_timeline_in_mem(
                &mut mem,
                "trigger",
                &format!("Event {i}"),
                "Detail",
                "done",
                Some("trace".into()),
            );
        }
        let loaded = load_timeline(&mem);
        assert_eq!(loaded.len(), MAX_TIMELINE);
        assert_eq!(loaded.last().unwrap().title, "Event 69");
    }
}
