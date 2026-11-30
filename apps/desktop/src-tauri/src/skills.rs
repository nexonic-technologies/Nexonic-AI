//! M37: Automatic and manual skill acquisition.
//!
//! When `Capability::AutomaticSkillAcquisition` is granted in Privacy & Permissions,
//! the on-device brain extracts repeatable multi-step skills or workflow instructions
//! from recent conversation turns into a pending approval queue (`skills.pending`).
//! Nothing activates until the user explicitly approves it (or creates a skill manually),
//! keeping full user control over `skills.active`. Active skills whose trigger keywords
//! (or general availability) match the current turn are injected into the responding
//! companion's system instructions within a strict character budget.

use crate::learn::{load_kv, norm_words, store_kv, strip_tag};
use crate::AppState;
use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

pub const SKILLS_ACTIVE_KEY: &str = "skills.active";
pub const SKILLS_PENDING_KEY: &str = "skills.pending";
pub const SKILLS_DISMISSED_KEY: &str = "skills.dismissed";

const MAX_ACTIVE_SKILLS: usize = 24;
const MAX_PENDING_SKILLS: usize = 8;
const MAX_DISMISSED_SKILLS: usize = 64;
const MAX_PROMPT_SKILLS: usize = 4;
const MAX_PROMPT_CHARS: usize = 1000;

/// A reusable skill approved or created by the user for Sharee, Nexa, or both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub agent: String,
    pub triggers: Vec<String>,
    pub steps: String,
    pub source: String,
    pub enabled: bool,
    pub created_at: u64,
}

/// A candidate skill proposed by the on-device brain, awaiting user approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillProposal {
    pub id: String,
    pub name: String,
    pub agent: String,
    pub triggers: Vec<String>,
    pub steps: String,
    pub created_at: u64,
}

/// Combined active skills and pending skill proposals returned to the UI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsState {
    pub active: Vec<Skill>,
    pub pending: Vec<SkillProposal>,
}

/// Whether `Capability::AutomaticSkillAcquisition` is currently allowed.
pub fn acquisition_on(state: &AppState) -> bool {
    state.permissions.lock().is_ok_and(|mut p| {
        matches!(
            p.check(&Actor::User, Capability::AutomaticSkillAcquisition, None),
            Decision::Allowed
        )
    })
}

/// Extends the local extraction prompt so the on-device brain can propose up to one
/// reusable `SKILL | ...` line alongside facts, routines, and style proposals.
pub fn append_request_instruction((system, user): (String, String)) -> (String, String) {
    let addition = "4) Optional reusable workflow/skill suggestions ONLY if they clearly taught or asked for a repeatable multi-step approach, format, or specialized skill: \
\"SKILL | both|Sharee|Nexa | <short skill name> | <comma-separated trigger keywords or general> | <concise reusable steps>\" (max 1). ";
    let marker = "If there is nothing clear to note or suggest, write exactly: NONE";
    let next_sys = if let Some((head, tail)) = system.split_once(marker) {
        format!("{head}{addition}{marker}{tail}")
    } else {
        format!("{system} {addition}")
    };
    (next_sys, user)
}

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_agent(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "both" | "all" | "any" => Some("both"),
        "sharee" => Some("Sharee"),
        "nexa" => Some("Nexa"),
        _ => None,
    }
}

fn parse_triggers(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().to_lowercase();
    if matches!(trimmed.as_str(), "" | "general" | "always" | "any" | "*") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in raw.split([',', ';']) {
        let clean = clean_text(part).to_lowercase();
        if clean.chars().count() >= 2
            && !matches!(clean.as_str(), "general" | "always" | "any" | "*")
            && !out.iter().any(|existing| existing == &clean)
        {
            out.push(clean);
            if out.len() >= 6 {
                break;
            }
        }
    }
    out
}

/// Parses `SKILL | agent | name | triggers | steps` lines from the local brain response.
pub fn parse_proposals(answer: &str, now: u64) -> Vec<SkillProposal> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for line in answer.lines() {
        let Some(rest) = strip_tag(line, "SKILL") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        if parts.len() != 4 {
            continue;
        }
        let Some(agent) = normalize_agent(parts[0]) else {
            continue;
        };
        let name = clean_text(parts[1]);
        let steps = clean_text(parts[3]);
        let name_len = name.chars().count();
        let steps_len = steps.chars().count();
        if !(3..=60).contains(&name_len) || !(10..=320).contains(&steps_len) {
            continue;
        }
        let key = norm_words(&name);
        if key.is_empty() || seen.iter().any(|s| s == &key) {
            continue;
        }
        seen.push(key);
        let idx = out.len();
        out.push(SkillProposal {
            id: format!("skill_{now}_{idx}"),
            name,
            agent: agent.to_string(),
            triggers: parse_triggers(parts[2]),
            steps,
            created_at: now,
        });
        if out.len() >= MAX_PENDING_SKILLS {
            break;
        }
    }
    out
}

/// Merges newly extracted skill proposals, skipping duplicates and dismissed or active names.
pub fn merge_proposals(
    pending: &mut Vec<SkillProposal>,
    fresh: Vec<SkillProposal>,
    dismissed: &[String],
    active: &[Skill],
) -> usize {
    let mut added = 0;
    for item in fresh {
        let key = norm_words(&item.name);
        if key.is_empty()
            || pending.iter().any(|p| norm_words(&p.name) == key)
            || active.iter().any(|a| norm_words(&a.name) == key)
            || dismissed.iter().any(|d| d == &key)
        {
            continue;
        }
        pending.push(item);
        added += 1;
    }
    let overflow = pending.len().saturating_sub(MAX_PENDING_SKILLS);
    if overflow > 0 {
        pending.drain(..overflow);
    }
    added
}

fn state_from_mem(mem: &PersistentMemory) -> SkillsState {
    SkillsState {
        active: load_kv(mem, SKILLS_ACTIVE_KEY),
        pending: load_kv(mem, SKILLS_PENDING_KEY),
    }
}

/// Persists validated new proposals in memory, respecting active and dismissed skills.
pub fn record_proposals_in_mem(
    mem: &mut PersistentMemory,
    fresh: Vec<SkillProposal>,
) -> Result<usize, String> {
    if fresh.is_empty() {
        return Ok(0);
    }
    let mut pending: Vec<SkillProposal> = load_kv(mem, SKILLS_PENDING_KEY);
    let dismissed: Vec<String> = load_kv(mem, SKILLS_DISMISSED_KEY);
    let active: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    let added = merge_proposals(&mut pending, fresh, &dismissed, &active);
    if added > 0 {
        store_kv(mem, SKILLS_PENDING_KEY, &pending)?;
    }
    Ok(added)
}

fn push_active_skill(active: &mut Vec<Skill>, skill: Skill) {
    let key = norm_words(&skill.name);
    active.retain(|a| norm_words(&a.name) != key && a.id != skill.id);
    active.push(skill);
    let overflow = active.len().saturating_sub(MAX_ACTIVE_SKILLS);
    if overflow > 0 {
        active.drain(..overflow);
    }
}

/// Promotes a pending proposal to an enabled active skill.
pub fn approve_proposal_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
    now: u64,
) -> Result<SkillsState, String> {
    let mut pending: Vec<SkillProposal> = load_kv(mem, SKILLS_PENDING_KEY);
    let pos = pending
        .iter()
        .position(|p| p.id == id)
        .ok_or_else(|| "Skill proposal no longer pending.".to_string())?;
    let proposal = pending.remove(pos);
    let mut active: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    push_active_skill(
        &mut active,
        Skill {
            id: proposal.id,
            name: proposal.name,
            agent: proposal.agent,
            triggers: proposal.triggers,
            steps: proposal.steps,
            source: "learned".into(),
            enabled: true,
            created_at: now,
        },
    );
    store_kv(mem, SKILLS_PENDING_KEY, &pending)?;
    store_kv(mem, SKILLS_ACTIVE_KEY, &active)?;
    Ok(SkillsState { active, pending })
}

/// Dismisses a pending proposal and remembers its normalized name so it isn't re-suggested.
pub fn dismiss_proposal_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
) -> Result<SkillsState, String> {
    let mut pending: Vec<SkillProposal> = load_kv(mem, SKILLS_PENDING_KEY);
    let Some(pos) = pending.iter().position(|p| p.id == id) else {
        return Ok(state_from_mem(mem));
    };
    let removed = pending.remove(pos);
    let key = norm_words(&removed.name);
    if !key.is_empty() {
        let mut dismissed: Vec<String> = load_kv(mem, SKILLS_DISMISSED_KEY);
        if !dismissed.iter().any(|d| d == &key) {
            dismissed.push(key);
            let overflow = dismissed.len().saturating_sub(MAX_DISMISSED_SKILLS);
            if overflow > 0 {
                dismissed.drain(..overflow);
            }
            store_kv(mem, SKILLS_DISMISSED_KEY, &dismissed)?;
        }
    }
    store_kv(mem, SKILLS_PENDING_KEY, &pending)?;
    Ok(SkillsState {
        active: load_kv(mem, SKILLS_ACTIVE_KEY),
        pending,
    })
}

/// Validates and saves a user-created skill directly into `skills.active`.
pub fn create_skill_in_mem(
    mem: &mut PersistentMemory,
    agent: &str,
    name: &str,
    triggers_raw: &str,
    steps: &str,
    now: u64,
) -> Result<SkillsState, String> {
    let agent = normalize_agent(agent)
        .ok_or_else(|| "Choose Sharee, Nexa, or both for this skill.".to_string())?;
    let name = clean_text(name);
    let steps = clean_text(steps);
    if !(3..=60).contains(&name.chars().count()) {
        return Err("Skill name should be between 3 and 60 characters.".into());
    }
    if !(10..=320).contains(&steps.chars().count()) {
        return Err("Skill steps should be between 10 and 320 characters.".into());
    }
    let mut active: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    let key = norm_words(&name);
    if key.is_empty() || active.iter().any(|a| norm_words(&a.name) == key) {
        return Err("A skill with that name already exists.".into());
    }
    let id = format!("skill_manual_{now}_{}", active.len());
    push_active_skill(
        &mut active,
        Skill {
            id,
            name,
            agent: agent.to_string(),
            triggers: parse_triggers(triggers_raw),
            steps,
            source: "manual".into(),
            enabled: true,
            created_at: now,
        },
    );
    store_kv(mem, SKILLS_ACTIVE_KEY, &active)?;
    Ok(SkillsState {
        active,
        pending: load_kv(mem, SKILLS_PENDING_KEY),
    })
}

/// Enables or pauses an active skill by id.
pub fn toggle_skill_in_mem(
    mem: &mut PersistentMemory,
    id: &str,
    enabled: bool,
) -> Result<SkillsState, String> {
    let mut active: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    let target = active
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| "Skill not found.".to_string())?;
    target.enabled = enabled;
    store_kv(mem, SKILLS_ACTIVE_KEY, &active)?;
    Ok(SkillsState {
        active,
        pending: load_kv(mem, SKILLS_PENDING_KEY),
    })
}

/// Deletes an active skill permanently.
pub fn delete_skill_in_mem(mem: &mut PersistentMemory, id: &str) -> Result<SkillsState, String> {
    let mut active: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    active.retain(|s| s.id != id);
    store_kv(mem, SKILLS_ACTIVE_KEY, &active)?;
    Ok(SkillsState {
        active,
        pending: load_kv(mem, SKILLS_PENDING_KEY),
    })
}

fn padded_contains(haystack: &str, needle: &str) -> bool {
    if haystack.is_empty() || needle.is_empty() {
        return false;
    }
    let hay = format!(" {haystack} ");
    let ned = format!(" {needle} ");
    hay.contains(&ned)
}

/// Formats matching enabled skills for the current companion turn within a character budget.
pub fn prompt_section_for(skills: &[Skill], agent: &str, user_text: &str) -> Option<String> {
    let user_norm = norm_words(user_text);
    let mut scored: Vec<(usize, u64, &Skill)> = skills
        .iter()
        .filter(|s| s.enabled && (s.agent == "both" || s.agent.eq_ignore_ascii_case(agent)))
        .filter_map(|s| {
            if s.triggers.is_empty() {
                return Some((1, s.created_at, s));
            }
            let hits = s
                .triggers
                .iter()
                .filter(|t| {
                    let tn = norm_words(t);
                    !tn.is_empty() && padded_contains(&user_norm, &tn)
                })
                .count();
            (hits > 0).then_some((10 + hits, s.created_at, s))
        })
        .collect();
    if scored.is_empty() {
        return None;
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let mut lines = Vec::new();
    let mut used_chars = 0usize;
    for (_, _, skill) in scored.into_iter().take(MAX_PROMPT_SKILLS) {
        let line = format!("- {}: {}", skill.name, skill.steps);
        let next_chars = used_chars + line.chars().count() + 1;
        if next_chars > MAX_PROMPT_CHARS && !lines.is_empty() {
            break;
        }
        used_chars = next_chars;
        lines.push(line);
    }
    (!lines.is_empty()).then(|| {
        format!(
            "\n\nAcquired skills you have (user-approved; apply silently whenever relevant):\n{}",
            lines.join("\n")
        )
    })
}

/// Returns the acquired-skills prompt section for the responding companion turn.
pub fn prompt_section(state: &AppState, agent: &str, user_text: &str) -> Option<String> {
    let skills: Vec<Skill> = state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, SKILLS_ACTIVE_KEY))
        .unwrap_or_default();
    prompt_section_for(&skills, agent, user_text)
}

#[tauri::command]
/// Lists active acquired skills and pending skill proposals.
pub fn skills_state(state: State<'_, AppState>) -> SkillsState {
    state
        .memory
        .lock()
        .map(|m| state_from_mem(&m))
        .unwrap_or_default()
}

#[tauri::command]
/// Creates a user-authored active skill immediately.
pub fn skills_create(
    app: AppHandle,
    state: State<'_, AppState>,
    agent: String,
    name: String,
    triggers: String,
    steps: String,
) -> Result<SkillsState, String> {
    let now = crate::now_secs();
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        create_skill_in_mem(&mut m, &agent, &name, &triggers, &steps, now)?
    };
    let _ = app.emit("skills-changed", ());
    Ok(next)
}

#[tauri::command]
/// Approves a pending skill proposal and activates it.
pub fn skills_approve(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SkillsState, String> {
    let now = crate::now_secs();
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        approve_proposal_in_mem(&mut m, &id, now)?
    };
    let _ = app.emit("skills-changed", ());
    Ok(next)
}

#[tauri::command]
/// Dismisses a pending skill proposal without activating it.
pub fn skills_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SkillsState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        dismiss_proposal_in_mem(&mut m, &id)?
    };
    let _ = app.emit("skills-changed", ());
    Ok(next)
}

#[tauri::command]
/// Enables or pauses an active skill.
pub fn skills_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<SkillsState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        toggle_skill_in_mem(&mut m, &id, enabled)?
    };
    let _ = app.emit("skills-changed", ());
    Ok(next)
}

#[tauri::command]
/// Deletes an active skill.
pub fn skills_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SkillsState, String> {
    let next = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        delete_skill_in_mem(&mut m, &id)?
    };
    let _ = app.emit("skills-changed", ());
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proposals_extracts_valid_skill_and_ignores_garbage() {
        let raw = "\
The user reviews Rust PRs every day.
SKILL | Sharee | Rust PR Checklist | pr, clippy, rust | Check MSRV 1.80, run clippy -D warnings, and inspect diff cleanliness.
SKILL | unknown | Bad Agent | rust | Should be ignored
SKILL | Nexa | No | rust | Too short name
SKILL | both | Concise Summaries | general | Give the verdict in 2 lines first, then numbered supporting bullets.
NONE";
        let parsed = parse_proposals(raw, 500);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].agent, "Sharee");
        assert_eq!(parsed[0].name, "Rust PR Checklist");
        assert_eq!(parsed[0].triggers, vec!["pr", "clippy", "rust"]);
        assert_eq!(parsed[1].agent, "both");
        assert!(parsed[1].triggers.is_empty());
    }

    #[test]
    fn merge_proposals_respects_dismissed_pending_and_active() {
        let active = vec![Skill {
            id: "a1".into(),
            name: "Active Skill".into(),
            agent: "both".into(),
            triggers: vec![],
            steps: "Already active and running cleanly.".into(),
            source: "manual".into(),
            enabled: true,
            created_at: 10,
        }];
        let mut pending = vec![SkillProposal {
            id: "p1".into(),
            name: "Pending Skill".into(),
            agent: "Nexa".into(),
            triggers: vec!["ui".into()],
            steps: "Check four viewports before finishing.".into(),
            created_at: 20,
        }];
        let dismissed = vec!["dismissed skill".to_string()];
        let fresh = parse_proposals(
            "\
SKILL | both | Active Skill | general | Duplicate of active skill name.
SKILL | Nexa | Pending Skill | ui | Duplicate of pending skill name.
SKILL | Sharee | Dismissed Skill | rust | Was previously rejected by user.
SKILL | both | Fresh Debug Method | bug, error | Reproduce first, inspect failing assertion, then patch.",
            30,
        );
        let added = merge_proposals(&mut pending, fresh, &dismissed, &active);
        assert_eq!(added, 1);
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[1].name, "Fresh Debug Method");
    }

    #[test]
    fn approve_and_dismiss_proposal_update_memory_cleanly() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let proposals = parse_proposals(
            "\
SKILL | Sharee | Morning Briefing | briefing, morning | Summarize blockers first, then calendar highlights.
SKILL | Nexa | Gentle Checkin | general | Keep check-ins warm and under three sentences.",
            100,
        );
        assert_eq!(record_proposals_in_mem(&mut m, proposals).unwrap(), 2);

        let st1 = approve_proposal_in_mem(&mut m, "skill_100_0", 110).unwrap();
        assert_eq!(st1.active.len(), 1);
        assert_eq!(st1.active[0].source, "learned");
        assert!(st1.active[0].enabled);
        assert_eq!(st1.pending.len(), 1);

        let st2 = dismiss_proposal_in_mem(&mut m, "skill_100_1").unwrap();
        assert!(st2.pending.is_empty());
        assert_eq!(st2.active.len(), 1);

        let retry = parse_proposals(
            "SKILL | Nexa | Gentle Checkin | general | Keep check-ins warm and under three sentences.",
            200,
        );
        assert_eq!(record_proposals_in_mem(&mut m, retry).unwrap(), 0);
    }

    #[test]
    fn create_toggle_and_delete_skill_validate_and_persist() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        assert!(create_skill_in_mem(&mut m, "both", "x", "", "Steps are long enough", 1).is_err());
        let st = create_skill_in_mem(
            &mut m,
            "Sharee",
            "Urdu Code Replies",
            "urdu, code",
            "Explain architecture in simple Pakistani Urdu while keeping symbol names in English.",
            50,
        )
        .unwrap();
        assert_eq!(st.active.len(), 1);
        assert_eq!(st.active[0].source, "manual");
        let id = st.active[0].id.clone();

        let paused = toggle_skill_in_mem(&mut m, &id, false).unwrap();
        assert!(!paused.active[0].enabled);
        assert!(prompt_section_for(&paused.active, "Sharee", "Explain in urdu please").is_none());

        let deleted = delete_skill_in_mem(&mut m, &id).unwrap();
        assert!(deleted.active.is_empty());
    }

    #[test]
    fn prompt_section_matches_agent_triggers_and_budget() {
        let skills = vec![
            Skill {
                id: "s1".into(),
                name: "Rust Triage".into(),
                agent: "Sharee".into(),
                triggers: vec!["rust".into(), "cargo".into()],
                steps: "Run cargo test and clippy before quoting pass status.".into(),
                source: "learned".into(),
                enabled: true,
                created_at: 10,
            },
            Skill {
                id: "s2".into(),
                name: "UI Empathy".into(),
                agent: "Nexa".into(),
                triggers: vec!["ui".into()],
                steps: "Ask how the layout feels visually.".into(),
                source: "manual".into(),
                enabled: true,
                created_at: 20,
            },
            Skill {
                id: "s3".into(),
                name: "Brief Closing".into(),
                agent: "both".into(),
                triggers: vec![],
                steps: "End with one clear next action.".into(),
                source: "manual".into(),
                enabled: true,
                created_at: 30,
            },
        ];

        let sharee_rust =
            prompt_section_for(&skills, "Sharee", "Can we fix this cargo build error?").unwrap();
        assert!(sharee_rust.contains("Rust Triage"));
        assert!(sharee_rust.contains("Brief Closing"));
        assert!(!sharee_rust.contains("UI Empathy"));
        // Triggered skill outranks general skill and comes first.
        assert!(
            sharee_rust.find("Rust Triage").unwrap() < sharee_rust.find("Brief Closing").unwrap()
        );

        // Word-boundary check keeps unrelated short tokens from misfiring.
        let unrelated = prompt_section_for(&skills, "Sharee", "Let us eat custard").unwrap();
        assert!(!unrelated.contains("Rust Triage"));
        assert!(unrelated.contains("Brief Closing"));
    }
}
