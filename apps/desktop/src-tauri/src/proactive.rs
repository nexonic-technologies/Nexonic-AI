//! M34: Proactive advice (first step).
//!
//! When `Capability::BackgroundReasoning` is granted in Awareness & System, the
//! background thread (in `background.rs`, at most once per 30 minutes) or the
//! user ("Check in now" in Activity Center) asks the brain on this Mac to
//! review open Today's Focus tasks, today's routines, and recent learned facts.
//! Nothing ever leaves the Mac for background reasoning. At most one brief,
//! timely note is saved per check; when `Capability::ProactiveVoice` is also
//! granted, the interface reads it gently aloud.

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::background::{Now, Routine, ROUTINES_KEY};
use crate::learn::{load_kv, norm_words, store_kv, strip_tag, Learned, LEARNED_KEY};
use crate::AppState;

pub const FOCUS_KEY: &str = "focus";
pub const ADVICE_KEY: &str = "proactive.items";
pub const DISMISSED_KEY: &str = "proactive.dismissed";
pub const LAST_AT_KEY: &str = "proactive.last_at";

/// Minimum gap between automatic background check-ins (30 minutes).
pub const MIN_INTERVAL_SECS: u64 = 30 * 60;
const MAX_ITEMS: usize = 6;
const MAX_DISMISSED: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusTask {
    pub id: String,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveAdvice {
    pub id: String,
    pub agent: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub created_at: u64,
    pub seen: bool,
    /// What to do when the user says yes (ideas.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveState {
    pub items: Vec<ProactiveAdvice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveCheckResult {
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<ProactiveAdvice>,
    pub state: ProactiveState,
}

/// Whether `Capability::BackgroundReasoning` is currently allowed.
pub fn reasoning_on(state: &AppState) -> bool {
    state.permissions.lock().is_ok_and(|mut p| {
        matches!(
            p.check(&Actor::User, Capability::BackgroundReasoning, None),
            Decision::Allowed
        )
    })
}

/// True when there is at least one active task, enabled routine, or learned fact.
pub fn has_context(focus: &[FocusTask], routines: &[Routine], learned: &[Learned]) -> bool {
    focus.iter().any(|t| !t.done && !t.text.trim().is_empty())
        || routines.iter().any(|r| r.enabled)
        || !learned.is_empty()
}

/// True when enough time has passed since the last check (MSRV 1.80 compatible).
pub fn due_to_check(last_checked: Option<u64>, now_secs: u64) -> bool {
    match last_checked {
        Some(prev) => now_secs >= prev.saturating_add(MIN_INTERVAL_SECS),
        None => true,
    }
}

pub fn format_now(now: &Now) -> String {
    let day = match now.weekday {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Day",
    };
    let s = now.secs.max(0);
    let h = (s / 3600) % 24;
    let m = (s % 3600) / 60;
    format!("{} ({day}) {h:02}:{m:02}", now.day)
}

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Builds the on-device prompt for Nexo to consider one gentle proactive note.
pub fn build_request(
    now: &Now,
    focus: &[FocusTask],
    routines: &[Routine],
    learned: &[Learned],
    skip_titles: &[String],
) -> (String, String) {
    let system = "You are deciding whether Nexo should gently offer ONE brief, helpful proactive note right now based ONLY on the user's open Focus items, enabled routines, and learned facts. \
Write AT MOST one line in this exact format:\n\
ADVICE | Nexo | focus|routine|care | <short title 3-56 chars> | <1-2 warm, concrete sentences 12-240 chars>\n\
Never repeat anything in Already noted or dismissed. If nothing genuinely useful or timely stands out, write exactly: NONE"
        .to_string();

    let mut sections = vec![format!("Local time: {}", format_now(now))];

    let open_focus: Vec<String> = focus
        .iter()
        .filter(|t| !t.done && !t.text.trim().is_empty())
        .take(6)
        .map(|t| format!("- {}", clean_text(&t.text)))
        .collect();
    let done_count = focus.iter().filter(|t| t.done).count();
    if !open_focus.is_empty() || done_count > 0 {
        let mut block = format!("Today's Focus ({done_count} completed today):");
        if open_focus.is_empty() {
            block.push_str("\n- (all current tasks done)");
        } else {
            for line in open_focus {
                block.push('\n');
                block.push_str(&line);
            }
        }
        sections.push(block);
    }

    let enabled_routines: Vec<String> = routines
        .iter()
        .filter(|r| r.enabled)
        .take(6)
        .map(|r| {
            let done_today = if r.last_run.as_deref() == Some(now.day.as_str()) {
                " [done today]"
            } else {
                ""
            };
            format!(
                "- {} · {} ({}){}",
                r.time,
                clean_text(&r.text),
                r.repeat,
                done_today
            )
        })
        .collect();
    if !enabled_routines.is_empty() {
        sections.push(format!("Routines:\n{}", enabled_routines.join("\n")));
    }

    let facts: Vec<String> = learned
        .iter()
        .rev()
        .take(6)
        .map(|l| format!("- {}", clean_text(&l.text)))
        .collect();
    if !facts.is_empty() {
        sections.push(format!("Known about user:\n{}", facts.join("\n")));
    }

    if !skip_titles.is_empty() {
        let skipped: Vec<String> = skip_titles
            .iter()
            .rev()
            .take(8)
            .map(|t| format!("- {t}"))
            .collect();
        sections.push(format!(
            "Already noted or dismissed (do not repeat):\n{}",
            skipped.join("\n")
        ));
    }

    (system, sections.join("\n\n"))
}

fn normalize_agent(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "nexo" | "sharee" | "core" => Some("Nexo"),
        _ => None,
    }
}

fn normalize_kind(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "focus" => Some("focus"),
        "routine" => Some("routine"),
        "care" | "wellbeing" | "general" => Some("care"),
        _ => None,
    }
}

/// Parses an `ADVICE | agent | kind | title | body` line from the on-device brain.
pub fn parse_advice(answer: &str, now_secs: u64) -> Option<ProactiveAdvice> {
    for line in answer.lines() {
        let Some(rest) = strip_tag(line, "ADVICE") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        if parts.len() != 4 {
            continue;
        }
        let Some(agent) = normalize_agent(parts[0]) else {
            continue;
        };
        let Some(kind) = normalize_kind(parts[1]) else {
            continue;
        };
        let title = clean_text(parts[2]);
        let body = clean_text(parts[3]);
        let title_len = title.chars().count();
        let body_len = body.chars().count();
        if !(3..=56).contains(&title_len) || !(12..=240).contains(&body_len) {
            continue;
        }
        if norm_words(&title).is_empty() {
            continue;
        }
        return Some(ProactiveAdvice {
            id: format!("adv_{now_secs}"),
            agent: agent.to_string(),
            kind: kind.to_string(),
            title,
            body,
            created_at: now_secs,
            seen: false,
            task: None,
        });
    }
    None
}

/// Adds `candidate` into `items` unless its title duplicates an active or dismissed note.
pub fn merge_advice(
    items: &mut Vec<ProactiveAdvice>,
    candidate: ProactiveAdvice,
    dismissed: &[String],
) -> Option<ProactiveAdvice> {
    let key = norm_words(&candidate.title);
    if key.is_empty()
        || items
            .iter()
            .any(|existing| norm_words(&existing.title) == key)
        || dismissed.iter().any(|d| d == &key)
    {
        return None;
    }
    items.push(candidate.clone());
    let overflow = items.len().saturating_sub(MAX_ITEMS);
    if overflow > 0 {
        items.drain(..overflow);
    }
    Some(candidate)
}

fn state_from_mem(mem: &PersistentMemory) -> ProactiveState {
    let last_checked = mem
        .get_value(LAST_AT_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok());
    ProactiveState {
        items: load_kv(mem, ADVICE_KEY),
        last_checked,
    }
}

pub fn dismiss_advice_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
) -> Result<ProactiveState, String> {
    let mut items: Vec<ProactiveAdvice> = load_kv(mem, ADVICE_KEY);
    let Some(pos) = items.iter().position(|a| a.id == id) else {
        return Ok(state_from_mem(mem));
    };
    let removed = items.remove(pos);
    let key = norm_words(&removed.title);
    if !key.is_empty() {
        let mut dismissed: Vec<String> = load_kv(mem, DISMISSED_KEY);
        if !dismissed.iter().any(|d| d == &key) {
            dismissed.push(key);
            let overflow = dismissed.len().saturating_sub(MAX_DISMISSED);
            if overflow > 0 {
                dismissed.drain(..overflow);
            }
            store_kv(mem, DISMISSED_KEY, &dismissed)?;
        }
    }
    store_kv(mem, ADVICE_KEY, &items)?;
    Ok(state_from_mem(mem))
}

pub fn mark_seen_in_mem(mem: &mut PersistentMemory, id: &str) -> Result<ProactiveState, String> {
    let mut items: Vec<ProactiveAdvice> = load_kv(mem, ADVICE_KEY);
    if let Some(target) = items.iter_mut().find(|a| a.id == id) {
        target.seen = true;
        store_kv(mem, ADVICE_KEY, &items)?;
    }
    Ok(state_from_mem(mem))
}

pub fn clear_advice_in_mem(mem: &mut PersistentMemory) -> Result<ProactiveState, String> {
    store_kv(mem, ADVICE_KEY, &Vec::<ProactiveAdvice>::new())?;
    Ok(state_from_mem(mem))
}

struct Gathered {
    prompt: (String, String),
}

fn prepare_check(mem: &mut PersistentMemory, now_secs: u64, force: bool) -> Option<Gathered> {
    let state_now = state_from_mem(mem);
    if !force && !due_to_check(state_now.last_checked, now_secs) {
        return None;
    }
    let focus: Vec<FocusTask> = load_kv(mem, FOCUS_KEY);
    let routines: Vec<Routine> = load_kv(mem, ROUTINES_KEY);
    let learned: Vec<Learned> = load_kv(mem, LEARNED_KEY);
    if !has_context(&focus, &routines, &learned) {
        return None;
    }
    // Stamp `last_at` before inference so cooldown holds even if the model is busy.
    let _ = mem.put(LAST_AT_KEY, &now_secs.to_string());
    let dismissed: Vec<String> = load_kv(mem, DISMISSED_KEY);
    let mut skip_titles: Vec<String> = state_now.items.into_iter().map(|i| i.title).collect();
    skip_titles.extend(dismissed);
    Some(Gathered {
        prompt: build_request(&Now::local(), &focus, &routines, &learned, &skip_titles),
    })
}

fn store_generated(
    mem: &mut PersistentMemory,
    answer: &str,
    now_secs: u64,
) -> Result<Option<ProactiveAdvice>, String> {
    let Some(candidate) = parse_advice(answer, now_secs) else {
        return Ok(None);
    };
    let mut items: Vec<ProactiveAdvice> = load_kv(mem, ADVICE_KEY);
    let dismissed: Vec<String> = load_kv(mem, DISMISSED_KEY);
    let Some(saved) = merge_advice(&mut items, candidate, &dismissed) else {
        return Ok(None);
    };
    store_kv(mem, ADVICE_KEY, &items)?;
    Ok(Some(saved))
}

fn deliver_advice(app: &AppHandle, advice: &ProactiveAdvice, notify: bool) {
    if notify {
        let _ = app
            .notification()
            .builder()
            .title(&advice.agent)
            .body(format!("{} — {}", advice.title, advice.body))
            .show();
    }
    let _ = app.emit("proactive-advice", advice);
    let _ = app.emit("proactive-changed", ());
}

/// Periodic background hook called by `background::tick`. No-op unless
/// `BackgroundReasoning` is granted, cooldown has elapsed, context exists,
/// and the local on-device brain is free.
pub fn maybe_tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !reasoning_on(&state) {
        return;
    }
    let now_secs = crate::now_secs();
    let gathered = {
        let Ok(mut mem) = state.memory.lock() else {
            return;
        };
        prepare_check(&mut mem, now_secs, false)
    };
    let Some(gathered) = gathered else {
        return;
    };
    let Ok(Some(answer)) = crate::brain::local_quiet(app, gathered.prompt, 180) else {
        return;
    };
    let saved = {
        let Ok(mut mem) = state.memory.lock() else {
            return;
        };
        store_generated(&mut mem, &answer, now_secs).ok().flatten()
    };
    if let Some(advice) = saved {
        deliver_advice(app, &advice, true);
    }
}

fn run_check_blocking(app: &AppHandle) -> Result<ProactiveCheckResult, String> {
    let state = app.state::<AppState>();
    if !reasoning_on(&state) {
        return Err("Turn on Background reasoning first so Nexo can check in proactively.".into());
    }
    {
        let st = {
            let mem = state.memory.lock().map_err(|e| e.to_string())?;
            crate::rules::load_rules(&mem)
        };
        let mut perms = state.permissions.lock().map_err(|e| e.to_string())?;
        let verdict = crate::rules::evaluate_preflight(
            &mut perms,
            &st,
            nexonic_permissions::ExecutionMode::BackgroundReadOnly,
            "background",
            "proactive_check",
            "",
        );
        if verdict.verdict != "allow" {
            return Err(verdict.reason);
        }
    }
    let now_secs = crate::now_secs();
    let (gathered, cur_state) = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let g = prepare_check(&mut mem, now_secs, true);
        let st = state_from_mem(&mem);
        (g, st)
    };
    let Some(gathered) = gathered else {
        return Ok(ProactiveCheckResult {
            status: "no_context".into(),
            advice: None,
            state: cur_state,
        });
    };
    let Some(answer) = crate::brain::local_quiet(app, gathered.prompt, 180)? else {
        return Ok(ProactiveCheckResult {
            status: "no_brain".into(),
            advice: None,
            state: cur_state,
        });
    };
    let (saved, next_state) = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let s = store_generated(&mut mem, &answer, now_secs)?;
        (s, state_from_mem(&mem))
    };
    if let Some(ref advice) = saved {
        deliver_advice(app, advice, false);
        return Ok(ProactiveCheckResult {
            status: "added".into(),
            advice: Some(advice.clone()),
            state: next_state,
        });
    }
    Ok(ProactiveCheckResult {
        status: "none".into(),
        advice: None,
        state: next_state,
    })
}

#[tauri::command]
/// Returns saved proactive advice notes and the last background check timestamp.
pub fn proactive_list(state: State<'_, AppState>) -> ProactiveState {
    state
        .memory
        .lock()
        .map(|m| state_from_mem(&m))
        .unwrap_or_default()
}

#[tauri::command]
/// Runs an immediate on-device proactive check-in when `BackgroundReasoning` is allowed.
pub async fn proactive_check(app: AppHandle) -> Result<ProactiveCheckResult, String> {
    tauri::async_runtime::spawn_blocking(move || run_check_blocking(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
/// Dismisses one proactive note so its title isn't repeated.
pub fn proactive_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ProactiveState, String> {
    let next = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        dismiss_advice_in_mem(&mut mem, &id)?
    };
    let _ = app.emit("proactive-changed", ());
    Ok(next)
}

#[tauri::command]
/// Marks one proactive note as seen.
pub fn proactive_mark_seen(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ProactiveState, String> {
    let next = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        mark_seen_in_mem(&mut mem, &id)?
    };
    let _ = app.emit("proactive-changed", ());
    Ok(next)
}

#[tauri::command]
/// Clears all visible proactive notes.
pub fn proactive_clear(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ProactiveState, String> {
    let next = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        clear_advice_in_mem(&mut mem)?
    };
    let _ = app.emit("proactive-changed", ());
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_now() -> Now {
        Now {
            day: "2026-11-30".into(),
            weekday: 1,
            secs: 9 * 3600 + 15 * 60,
        }
    }

    #[test]
    fn has_context_and_due_check_respect_interval() {
        let done_only = vec![FocusTask {
            id: "1".into(),
            text: "Done".into(),
            done: true,
        }];
        assert!(!has_context(&done_only, &[], &[]));

        let open = vec![FocusTask {
            id: "2".into(),
            text: "Ship M34".into(),
            done: false,
        }];
        assert!(has_context(&open, &[], &[]));

        assert!(due_to_check(None, 100));
        assert!(!due_to_check(Some(1000), 1000 + MIN_INTERVAL_SECS - 1));
        assert!(due_to_check(Some(1000), 1000 + MIN_INTERVAL_SECS));
    }

    #[test]
    fn build_request_lists_open_focus_routines_and_skips_dismissed() {
        let focus = vec![
            FocusTask {
                id: "1".into(),
                text: "Finish PR review".into(),
                done: false,
            },
            FocusTask {
                id: "2".into(),
                text: "Already shipped".into(),
                done: true,
            },
        ];
        let routines = vec![Routine {
            id: "r1".into(),
            kind: "ask".into(),
            text: "Plan afternoon block".into(),
            time: "13:00".into(),
            repeat: "weekdays".into(),
            date: None,
            weekday: None,
            enabled: true,
            last_run: None,
            require_approval: false,
        }];
        let learned = vec![Learned {
            id: "l1".into(),
            text: "The user prefers concise morning checklists.".into(),
            at: 50,
        }];
        let (sys, user) = build_request(
            &sample_now(),
            &focus,
            &routines,
            &learned,
            &["Evening stretch".into()],
        );
        assert!(sys.contains("ADVICE"));
        assert!(sys.contains("NONE"));
        assert!(user.contains("2026-11-30 (Monday) 09:15"));
        assert!(user.contains("Finish PR review"));
        assert!(!user.contains("Already shipped"));
        assert!(user.contains("Plan afternoon block"));
        assert!(user.contains("Evening stretch"));
    }

    #[test]
    fn parse_advice_extracts_valid_entry_and_rejects_bad_rows() {
        let raw = "\
Some thinking preamble
ADVICE | unknown | focus | Bad agent | Should be ignored completely.
ADVICE | Nexo | bogus_kind | Bad kind | Should also be ignored completely.
ADVICE | Nexo | care | Take a short breather | You cleared two heavy tasks already; stretch your shoulders before starting the next PR.";
        let parsed = parse_advice(raw, 1234).unwrap();
        assert_eq!(parsed.agent, "Nexo");
        assert_eq!(parsed.kind, "care");
        assert_eq!(parsed.title, "Take a short breather");
        assert!(!parsed.seen);

        assert!(parse_advice("NONE", 1235).is_none());
    }

    #[test]
    fn merge_advice_deduplicates_existing_and_dismissed_titles() {
        let dismissed = vec!["morning review".to_string()];
        let mut items = vec![ProactiveAdvice {
            id: "adv_1".into(),
            agent: "Nexo".into(),
            kind: "focus".into(),
            title: "Focus block ready".into(),
            body: "Start with your open PR review while morning quiet holds.".into(),
            created_at: 10,
            seen: false,
            task: None,
        }];
        let dup_dismissed = parse_advice(
            "ADVICE | Nexo | routine | Morning review! | Time to check open routines.",
            20,
        )
        .unwrap();
        assert!(merge_advice(&mut items, dup_dismissed, &dismissed).is_none());

        let dup_existing = parse_advice(
            "ADVICE | Nexo | focus | Focus block ready | Another phrasing.",
            30,
        )
        .unwrap();
        assert!(merge_advice(&mut items, dup_existing, &dismissed).is_none());

        let fresh = parse_advice(
            "ADVICE | Nexo | care | Screen break soon | Step away from the screen for five minutes after this commit.",
            40,
        )
        .unwrap();
        assert!(merge_advice(&mut items, fresh, &dismissed).is_some());
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn dismiss_mark_seen_and_clear_persist_in_memory() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let a1 = store_generated(
            &mut m,
            "ADVICE | Nexo | focus | Review Focus list | You still have two open items before lunch.",
            500,
        )
        .unwrap()
        .unwrap();
        let st1 = mark_seen_in_mem(&mut m, &a1.id).unwrap();
        assert!(st1.items[0].seen);

        let st2 = dismiss_advice_in_mem(&mut m, &a1.id).unwrap();
        assert!(st2.items.is_empty());

        // Same title is skipped after dismiss.
        let retry = store_generated(
            &mut m,
            "ADVICE | Nexo | focus | Review Focus list | Repeating after dismissal.",
            600,
        )
        .unwrap();
        assert!(retry.is_none());

        let _ = store_generated(
            &mut m,
            "ADVICE | Nexo | routine | Evening walk ahead | Your 18:00 routine comes up in half an hour.",
            700,
        )
        .unwrap();
        let cleared = clear_advice_in_mem(&mut m).unwrap();
        assert!(cleared.items.is_empty());
    }
}
