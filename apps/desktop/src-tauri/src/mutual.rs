//! M38: Mutual learning between Sharee and Nexa.
//!
//! When `Capability::InterAgentCommunication` is granted, Sharee and Nexa can
//! reflect on recent shared exchanges (strictly excluding confidential records
//! marked `never_share_with` or non-conversational private facts) using the
//! on-device brain (`brain::local_quiet`). Candidate takeaways wait in
//! `mutual.pending` until the user explicitly approves them into `mutual.active`,
//! after which approved lessons subtly shape how Sharee and Nexa reinforce each
//! other's strengths.

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_memory_engine::{Memory, Reader};
use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::learn::{load_kv, norm_words, store_kv, strip_tag};
use crate::AppState;

pub const MUTUAL_ACTIVE_KEY: &str = "mutual.active";
pub const MUTUAL_PENDING_KEY: &str = "mutual.pending";
pub const MUTUAL_DISMISSED_KEY: &str = "mutual.dismissed";

const MAX_ACTIVE: usize = 16;
const MAX_PENDING: usize = 6;
const MAX_DISMISSED: usize = 40;
const MAX_PROMPT_LESSONS: usize = 4;
const MAX_PROMPT_CHARS: usize = 700;

/// An approved mutual learning lesson guiding Sharee and/or Nexa.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutualLesson {
    pub id: String,
    pub from_agent: String,
    pub to_agent: String,
    pub insight: String,
    pub enabled: bool,
    pub created_at: u64,
}

/// A candidate mutual insight proposed by on-device reflection, awaiting approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutualProposal {
    pub id: String,
    pub from_agent: String,
    pub to_agent: String,
    pub insight: String,
    pub created_at: u64,
}

/// Combined mutual learning state returned to the UI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutualState {
    pub active: Vec<MutualLesson>,
    pub pending: Vec<MutualProposal>,
}

/// Outcome of an on-demand reflection request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutualReflectResult {
    pub status: String,
    pub added: usize,
    pub state: MutualState,
}

/// Whether `Capability::InterAgentCommunication` is granted.
pub fn mutual_on(state: &AppState) -> bool {
    state.permissions.lock().is_ok_and(|mut p| {
        matches!(
            p.check(&Actor::User, Capability::InterAgentCommunication, None),
            Decision::Allowed
        )
    })
}

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_single_agent(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sharee" => Some("Sharee"),
        "nexa" => Some("Nexa"),
        _ => None,
    }
}

fn normalize_target(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sharee" => Some("Sharee"),
        "nexa" => Some("Nexa"),
        "both" | "all" => Some("both"),
        _ => None,
    }
}

/// Returns strictly non-confidential conversational turns safe for cross-agent
/// mutual learning reflection. Records carrying `never_share_with` or explicit
/// private memory annotations never leave their owner boundary.
pub fn gather_shared_snippets(mem: &PersistentMemory, limit: usize) -> Vec<String> {
    mem.recent(Reader::User, 120)
        .into_iter()
        .filter(|m: &&Memory| {
            m.never_share_with.is_empty()
                && matches!(m.source.as_str(), "conversation" | "listening")
                && !m.text.trim().is_empty()
        })
        .take(limit)
        .map(|m| clean_text(&m.text))
        .collect()
}

/// Builds the on-device prompt comparing Sharee's and Nexa's complementary styles.
pub fn build_request(snippets: &[String], skip_insights: &[String]) -> (String, String) {
    let system = "Sharee (calm, structured, technical) and Nexa (warm, attentive, intuitive) work together. \
Review their recent shared turns and propose AT MOST ONE concise lesson where one companion learns a helpful habit or strength from the other without losing their own voice or touching private topics. \
Format:\nMUTUAL | <from: Sharee|Nexa> | <to: Sharee|Nexa|both> | <concise 10-220 char lesson>\n\
If nothing distinct stands out or only one agent has spoken meaningfully, write exactly: NONE"
        .to_string();
    let mut parts = vec![format!(
        "Shared conversation observations:\n{}",
        snippets
            .iter()
            .map(|s| format!("- {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    )];
    if !skip_insights.is_empty() {
        parts.push(format!(
            "Already active or dismissed (do not repeat):\n{}",
            skip_insights
                .iter()
                .rev()
                .take(8)
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    (system, parts.join("\n\n"))
}

/// Parses `MUTUAL | from | to | insight` proposals cleanly.
pub fn parse_proposals(answer: &str, now_secs: u64) -> Vec<MutualProposal> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for line in answer.lines() {
        let Some(rest) = strip_tag(line, "MUTUAL") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        if parts.len() != 3 {
            continue;
        }
        let Some(from_agent) = normalize_single_agent(parts[0]) else {
            continue;
        };
        let Some(to_agent) = normalize_target(parts[1]) else {
            continue;
        };
        let insight = clean_text(parts[2]);
        let len = insight.chars().count();
        if !(10..=220).contains(&len) {
            continue;
        }
        let key = norm_words(&insight);
        if key.is_empty() || seen.iter().any(|k| k == &key) {
            continue;
        }
        seen.push(key);
        let idx = out.len();
        out.push(MutualProposal {
            id: format!("mut_{now_secs}_{idx}"),
            from_agent: from_agent.to_string(),
            to_agent: to_agent.to_string(),
            insight,
            created_at: now_secs,
        });
        if out.len() >= 2 {
            break;
        }
    }
    out
}

pub fn merge_proposals(
    pending: &mut Vec<MutualProposal>,
    fresh: Vec<MutualProposal>,
    dismissed: &[String],
    active: &[MutualLesson],
) -> usize {
    let mut added = 0;
    for item in fresh {
        let key = norm_words(&item.insight);
        if key.is_empty()
            || pending.iter().any(|p| norm_words(&p.insight) == key)
            || active.iter().any(|a| norm_words(&a.insight) == key)
            || dismissed.iter().any(|d| d == &key)
        {
            continue;
        }
        pending.push(item);
        added += 1;
    }
    let overflow = pending.len().saturating_sub(MAX_PENDING);
    if overflow > 0 {
        pending.drain(..overflow);
    }
    added
}

fn state_from_mem(mem: &PersistentMemory) -> MutualState {
    MutualState {
        active: load_kv(mem, MUTUAL_ACTIVE_KEY),
        pending: load_kv(mem, MUTUAL_PENDING_KEY),
    }
}

pub fn record_proposals_in_mem(
    mem: &mut PersistentMemory,
    fresh: Vec<MutualProposal>,
) -> Result<usize, String> {
    if fresh.is_empty() {
        return Ok(0);
    }
    let mut pending: Vec<MutualProposal> = load_kv(mem, MUTUAL_PENDING_KEY);
    let dismissed: Vec<String> = load_kv(mem, MUTUAL_DISMISSED_KEY);
    let active: Vec<MutualLesson> = load_kv(mem, MUTUAL_ACTIVE_KEY);
    let added = merge_proposals(&mut pending, fresh, &dismissed, &active);
    if added > 0 {
        store_kv(mem, MUTUAL_PENDING_KEY, &pending)?;
    }
    Ok(added)
}

pub fn approve_proposal_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
    now_secs: u64,
) -> Result<MutualState, String> {
    let mut pending: Vec<MutualProposal> = load_kv(mem, MUTUAL_PENDING_KEY);
    let pos = pending
        .iter()
        .position(|p| p.id == id)
        .ok_or_else(|| "Mutual lesson proposal no longer pending.".to_string())?;
    let p = pending.remove(pos);
    let mut active: Vec<MutualLesson> = load_kv(mem, MUTUAL_ACTIVE_KEY);
    let key = norm_words(&p.insight);
    active.retain(|a| norm_words(&a.insight) != key && a.id != p.id);
    active.push(MutualLesson {
        id: p.id,
        from_agent: p.from_agent,
        to_agent: p.to_agent,
        insight: p.insight,
        enabled: true,
        created_at: now_secs,
    });
    let overflow = active.len().saturating_sub(MAX_ACTIVE);
    if overflow > 0 {
        active.drain(..overflow);
    }
    store_kv(mem, MUTUAL_PENDING_KEY, &pending)?;
    store_kv(mem, MUTUAL_ACTIVE_KEY, &active)?;
    Ok(MutualState { active, pending })
}

pub fn dismiss_proposal_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
) -> Result<MutualState, String> {
    let mut pending: Vec<MutualProposal> = load_kv(mem, MUTUAL_PENDING_KEY);
    let Some(pos) = pending.iter().position(|p| p.id == id) else {
        return Ok(state_from_mem(mem));
    };
    let removed = pending.remove(pos);
    let key = norm_words(&removed.insight);
    if !key.is_empty() {
        let mut dismissed: Vec<String> = load_kv(mem, MUTUAL_DISMISSED_KEY);
        if !dismissed.iter().any(|d| d == &key) {
            dismissed.push(key);
            let overflow = dismissed.len().saturating_sub(MAX_DISMISSED);
            if overflow > 0 {
                dismissed.drain(..overflow);
            }
            store_kv(mem, MUTUAL_DISMISSED_KEY, &dismissed)?;
        }
    }
    store_kv(mem, MUTUAL_PENDING_KEY, &pending)?;
    Ok(state_from_mem(mem))
}

pub fn toggle_lesson_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
    enabled: bool,
) -> Result<MutualState, String> {
    let mut active: Vec<MutualLesson> = load_kv(mem, MUTUAL_ACTIVE_KEY);
    let target = active
        .iter_mut()
        .find(|l| l.id == id)
        .ok_or_else(|| "Mutual lesson not found.".to_string())?;
    target.enabled = enabled;
    store_kv(mem, MUTUAL_ACTIVE_KEY, &active)?;
    Ok(state_from_mem(mem))
}

pub fn delete_lesson_in_mem(mem: &mut PersistentMemory, id: &str) -> Result<MutualState, String> {
    let mut active: Vec<MutualLesson> = load_kv(mem, MUTUAL_ACTIVE_KEY);
    active.retain(|l| l.id != id);
    store_kv(mem, MUTUAL_ACTIVE_KEY, &active)?;
    Ok(state_from_mem(mem))
}

/// Formats approved mutual lessons destined for `agent` within a tight prompt budget.
pub fn prompt_section_for(lessons: &[MutualLesson], agent: &str) -> Option<String> {
    let mut lines = Vec::new();
    let mut used = 0usize;
    for lesson in lessons
        .iter()
        .rev()
        .filter(|l| l.enabled && (l.to_agent == "both" || l.to_agent.eq_ignore_ascii_case(agent)))
        .take(MAX_PROMPT_LESSONS)
    {
        let line = format!("- Learned from {}: {}", lesson.from_agent, lesson.insight);
        let next = used + line.chars().count() + 1;
        if next > MAX_PROMPT_CHARS && !lines.is_empty() {
            break;
        }
        used = next;
        lines.push(line);
    }
    (!lines.is_empty()).then(|| {
        format!(
            "\n\nStrengths you and your partner learned from each other (user-approved):\n{}",
            lines.join("\n")
        )
    })
}

/// Returns the mutual-learning system prompt block for `agent`, when enabled.
pub fn prompt_section(state: &AppState, agent: &str) -> Option<String> {
    if !mutual_on(state) {
        return None;
    }
    let lessons: Vec<MutualLesson> = state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, MUTUAL_ACTIVE_KEY))
        .unwrap_or_default();
    prompt_section_for(&lessons, agent)
}

/// Background reflection triggered automatically after shared exchanges involving
/// both companions, running strictly on-device with no UI blocking.
pub fn spawn_exchange_reflection(app: AppHandle, user_text: String, pairs: Vec<(String, String)>) {
    if pairs.len() < 2 {
        return;
    }
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        if !mutual_on(&state) {
            return;
        }
        let mut snippets = vec![format!("User said: {}", clean_text(&user_text))];
        for (who, text) in &pairs {
            snippets.push(format!("{who} replied: {}", clean_text(text)));
        }
        let skip = {
            let Ok(mem) = state.memory.lock() else {
                return;
            };
            let st = state_from_mem(&mem);
            let mut s: Vec<String> = st.active.into_iter().map(|a| a.insight).collect();
            s.extend(st.pending.into_iter().map(|p| p.insight));
            s.extend(load_kv::<Vec<String>>(&mem, MUTUAL_DISMISSED_KEY));
            s
        };
        let Ok(Some(answer)) =
            crate::brain::local_quiet(&app, build_request(&snippets, &skip), 180)
        else {
            return;
        };
        let now = crate::now_secs();
        let added = {
            let Ok(mut mem) = state.memory.lock() else {
                return;
            };
            record_proposals_in_mem(&mut mem, parse_proposals(&answer, now)).unwrap_or(0)
        };
        if added > 0 {
            let _ = app.emit("mutual-changed", ());
        }
    });
}

fn reflect_blocking(app: &AppHandle) -> Result<MutualReflectResult, String> {
    let state = app.state::<AppState>();
    if !mutual_on(&state) {
        return Err(
            "Turn on Agent-to-agent talk (Inter-agent communication) so Sharee and Nexa can learn from each other.".into(),
        );
    }
    let (snippets, skip, cur) = {
        let mem = state.memory.lock().map_err(|e| e.to_string())?;
        let cur = state_from_mem(&mem);
        let sn = gather_shared_snippets(&mem, 10);
        let mut s: Vec<String> = cur.active.iter().map(|a| a.insight.clone()).collect();
        s.extend(cur.pending.iter().map(|p| p.insight.clone()));
        s.extend(load_kv::<Vec<String>>(&mem, MUTUAL_DISMISSED_KEY));
        (sn, s, cur)
    };
    if snippets.len() < 2 {
        return Ok(MutualReflectResult {
            status: "no_context".into(),
            added: 0,
            state: cur,
        });
    }
    let Some(answer) = crate::brain::local_quiet(app, build_request(&snippets, &skip), 180)? else {
        return Ok(MutualReflectResult {
            status: "no_brain".into(),
            added: 0,
            state: cur,
        });
    };
    let now = crate::now_secs();
    let (added, next) = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let added = record_proposals_in_mem(&mut mem, parse_proposals(&answer, now))?;
        (added, state_from_mem(&mem))
    };
    if added > 0 {
        let _ = app.emit("mutual-changed", ());
    }
    Ok(MutualReflectResult {
        status: if added > 0 { "added" } else { "none" }.into(),
        added,
        state: next,
    })
}

#[tauri::command]
/// Lists approved and pending mutual learning insights between Sharee and Nexa.
pub fn mutual_state(state: State<'_, AppState>) -> MutualState {
    state
        .memory
        .lock()
        .map(|m| state_from_mem(&m))
        .unwrap_or_default()
}

#[tauri::command]
/// Runs an on-device mutual reflection pass over non-confidential shared conversation turns.
pub async fn mutual_reflect(app: AppHandle) -> Result<MutualReflectResult, String> {
    tauri::async_runtime::spawn_blocking(move || reflect_blocking(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
/// Approves a pending mutual lesson so it becomes active.
pub fn mutual_approve(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<MutualState, String> {
    let now = crate::now_secs();
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        approve_proposal_in_mem(&mut m, &id, now)?
    };
    let _ = app.emit("mutual-changed", ());
    Ok(next)
}

#[tauri::command]
/// Dismisses a pending mutual lesson without applying it.
pub fn mutual_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<MutualState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        dismiss_proposal_in_mem(&mut m, &id)?
    };
    let _ = app.emit("mutual-changed", ());
    Ok(next)
}

#[tauri::command]
/// Enables or pauses an active mutual lesson.
pub fn mutual_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<MutualState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        toggle_lesson_in_mem(&mut m, &id, enabled)?
    };
    let _ = app.emit("mutual-changed", ());
    Ok(next)
}

#[tauri::command]
/// Deletes an active mutual lesson.
pub fn mutual_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<MutualState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        delete_lesson_in_mem(&mut m, &id)?
    };
    let _ = app.emit("mutual-changed", ());
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexonic_memory_engine::{AgentId, Domain, Kind, NewMemory};
    use std::collections::BTreeSet;

    #[test]
    fn parse_proposals_extracts_valid_mutual_line_and_ignores_noise() {
        let raw = "\
Random thoughts
MUTUAL | Sharee | Nexa | Open complex answers with one clear conclusion before adding warmth.
MUTUAL | Unknown | Nexa | Ignored bad sender.
MUTUAL | Nexa | Sharee | Short
NONE";
        let parsed = parse_proposals(raw, 200);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].from_agent, "Sharee");
        assert_eq!(parsed[0].to_agent, "Nexa");
        assert!(parsed[0].insight.contains("clear conclusion"));
    }

    #[test]
    fn gather_shared_snippets_excludes_confidential_and_private_explicit_facts() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();
        let mut secret_set = BTreeSet::new();
        secret_set.insert(AgentId::Sharee);
        mem.remember(NewMemory {
            domain: Domain::Private(AgentId::Nexa),
            kind: Kind::Semantic,
            text: "Top secret personal password hint".into(),
            source: "conversation".into(),
            confidence: 0.9,
            never_share_with: secret_set,
        })
        .unwrap();
        mem.remember(NewMemory {
            domain: Domain::Private(AgentId::Sharee),
            kind: Kind::Semantic,
            text: "Explicit private note for Sharee".into(),
            source: "explicit".into(),
            confidence: 0.9,
            never_share_with: BTreeSet::new(),
        })
        .unwrap();
        mem.remember(NewMemory {
            domain: Domain::Private(AgentId::Sharee),
            kind: Kind::Episodic,
            text: "I (Sharee) replied: Breaking it into 3 steps helps.".into(),
            source: "conversation".into(),
            confidence: 0.8,
            never_share_with: BTreeSet::new(),
        })
        .unwrap();

        let snippets = gather_shared_snippets(&mem, 10);
        assert_eq!(snippets.len(), 1);
        assert!(snippets[0].contains("Breaking it into 3 steps"));
    }

    #[test]
    fn approve_dismiss_toggle_delete_persist_and_filter_by_agent() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let proposals = parse_proposals(
            "MUTUAL | Nexa | Sharee | Check gently how the user is feeling before listing action steps.",
            300,
        );
        assert_eq!(record_proposals_in_mem(&mut m, proposals).unwrap(), 1);

        let st = approve_proposal_in_mem(&mut m, "mut_300_0", 310).unwrap();
        assert_eq!(st.active.len(), 1);
        assert!(st.pending.is_empty());
        assert!(prompt_section_for(&st.active, "Sharee").is_some());
        assert!(prompt_section_for(&st.active, "Nexa").is_none());

        let paused = toggle_lesson_in_mem(&mut m, "mut_300_0", false).unwrap();
        assert!(prompt_section_for(&paused.active, "Sharee").is_none());

        let deleted = delete_lesson_in_mem(&mut m, "mut_300_0").unwrap();
        assert!(deleted.active.is_empty());
    }

    #[test]
    fn dismissed_insight_is_never_re_proposed() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let raw =
            "MUTUAL | Sharee | both | Keep answers concise first and elaborate only if asked.";
        assert_eq!(
            record_proposals_in_mem(&mut m, parse_proposals(raw, 400)).unwrap(),
            1
        );
        let st = dismiss_proposal_in_mem(&mut m, "mut_400_0").unwrap();
        assert!(st.pending.is_empty());
        assert_eq!(
            record_proposals_in_mem(&mut m, parse_proposals(raw, 500)).unwrap(),
            0
        );
    }
}
