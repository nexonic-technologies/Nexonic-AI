//! M109: the six faculties at work, fed into the core.
//!
//! Every real piece of work Nexo does is a *pulse* on one faculty:
//! Perception (it looked or read), Reasoning (it thought with a brain),
//! Planning (it laid out steps, a routine or a briefing), Action (it changed
//! something), Memory (it stored something) and Learning (it learned a fact,
//! a person, a skill or indexed documents). The faculty is chosen from what
//! actually ran, not guessed: a tool that only reads is Perception, one that
//! changes things is Action (the same Auto-review that guards every step).
//!
//! Each pulse is counted (for life, in the core store), sent to the interface
//! as a `cognition` event (the stream lights up and carries the pulse into the
//! core) and, for outcomes, written into the core memory as an experience,
//! so the core really holds what was seen, done and planned.

use std::collections::VecDeque;
use std::sync::Mutex;

use nexonic_memory_engine::{Domain, Kind, NewMemory};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

pub const FACULTIES: [&str; 6] = [
    "Perception",
    "Reasoning",
    "Planning",
    "Action",
    "Memory",
    "Learning",
];

const COUNTS_KEY: &str = "cognition.counts";
const RECENT_MAX: usize = 40;
/// The same outcome is written to the core at most once in this many seconds.
const JOURNAL_GAP_SECS: u64 = 600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pulse {
    pub faculty: String,
    pub label: String,
    pub at: u64,
    /// True when this pulse was written into the core memory.
    pub stored: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CognitionState {
    /// Lifetime pulses per faculty, in `FACULTIES` order.
    pub counts: [u64; 6],
    /// Newest first.
    pub recent: Vec<Pulse>,
    /// Records in the core memory the user can see.
    pub core_memories: usize,
}

static RECENT: Mutex<VecDeque<Pulse>> = Mutex::new(VecDeque::new());

pub fn index_of(faculty: &str) -> Option<usize> {
    FACULTIES
        .iter()
        .position(|f| f.eq_ignore_ascii_case(faculty))
}

/// Which faculty a tool step belongs to, from what it does.
pub fn faculty_for_tool(kind: &str, target: &str) -> &'static str {
    match kind.trim().to_ascii_lowercase().as_str() {
        "research" | "web_search" => "Reasoning",
        "undo" => "Action",
        _ => {
            if crate::rules::is_read_only(kind, target) {
                "Perception"
            } else {
                "Action"
            }
        }
    }
}

/// How many plan steps (TOOL: / ACTION: lines) a reply proposes.
pub fn plan_steps(reply: &str) -> usize {
    reply
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("TOOL:") || l.starts_with("ACTION:"))
        .count()
}

/// Whether a pulse is an outcome worth keeping in the core as an experience.
/// Memory and Learning pulses are already memory writes themselves.
pub fn journals(faculty: &str) -> bool {
    matches!(faculty, "Perception" | "Reasoning" | "Planning" | "Action")
}

fn short(label: &str) -> String {
    let one = label.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 140 {
        format!("{}…", one.chars().take(139).collect::<String>())
    } else {
        one
    }
}

/// True when `label` on `faculty` was already journaled within the gap.
pub fn recently_journaled(recent: &VecDeque<Pulse>, faculty: &str, label: &str, now: u64) -> bool {
    recent.iter().any(|p| {
        p.stored
            && p.faculty == faculty
            && p.label == label
            && now.saturating_sub(p.at) < JOURNAL_GAP_SECS
    })
}

fn experience_text(faculty: &str, label: &str) -> String {
    let verb = match faculty {
        "Perception" => "Saw",
        "Reasoning" => "Thought through",
        "Planning" => "Planned",
        _ => "Did",
    };
    format!("{verb}: {label}")
}

fn load_counts(state: &AppState) -> [u64; 6] {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(COUNTS_KEY).ok().flatten())
        .and_then(|s| serde_json::from_str::<Vec<u64>>(&s).ok())
        .map(|v| {
            let mut out = [0u64; 6];
            for (i, n) in v.into_iter().take(6).enumerate() {
                out[i] = n;
            }
            out
        })
        .unwrap_or_default()
}

/// Record one pulse of real work (never fails the work it describes).
/// A pulse that is shown and counted but, with `keep` false, not journaled
/// (a chat turn is already saved as a conversation).
pub fn pulse_with(app: &AppHandle, faculty: &str, label: &str, keep: bool) {
    let Some(i) = index_of(faculty) else { return };
    let faculty = FACULTIES[i];
    let label = short(label);
    if label.is_empty() {
        return;
    }
    let now = crate::now_secs();
    let state = app.state::<AppState>();
    let journal = keep
        && journals(faculty)
        && RECENT
            .lock()
            .map(|r| !recently_journaled(&r, faculty, &label, now))
            .unwrap_or(false);
    let mut stored = false;
    let mut counts = load_counts(&state);
    counts[i] = counts[i].saturating_add(1);
    if let Ok(mut m) = state.memory.lock() {
        let _ = m.put(
            COUNTS_KEY,
            &serde_json::to_string(&counts.to_vec()).unwrap_or_default(),
        );
        if journal && crate::recall::consent(&m) {
            stored = m
                .remember(NewMemory {
                    domain: Domain::Collective,
                    kind: Kind::Episodic,
                    text: experience_text(faculty, &label),
                    source: format!("experience:{}", faculty.to_ascii_lowercase()),
                    confidence: 0.8,
                    never_share_with: Default::default(),
                })
                .is_ok();
        }
    }
    let p = Pulse {
        faculty: faculty.to_string(),
        label,
        at: now,
        stored,
    };
    if let Ok(mut r) = RECENT.lock() {
        r.push_front(p.clone());
        r.truncate(RECENT_MAX);
    }
    let _ = app.emit("cognition", &p);
    // A stored experience is also a memory write: the Memory stream carries it in.
    if stored {
        let m = Pulse {
            faculty: "Memory".into(),
            label: format!("Kept: {}", p.label),
            at: now,
            stored: true,
        };
        counts[4] = counts[4].saturating_add(1);
        if let Ok(mut mem) = state.memory.lock() {
            let _ = mem.put(
                COUNTS_KEY,
                &serde_json::to_string(&counts.to_vec()).unwrap_or_default(),
            );
        }
        if let Ok(mut r) = RECENT.lock() {
            r.push_front(m.clone());
            r.truncate(RECENT_MAX);
        }
        let _ = app.emit("cognition", &m);
    }
}

/// Pulse from a background thread without blocking the caller.
pub fn pulse_later(app: &AppHandle, faculty: &'static str, label: String, keep: bool) {
    let app = app.clone();
    std::thread::spawn(move || pulse_with(&app, faculty, &label, keep));
}

#[tauri::command]
pub fn cognition_state(state: State<'_, AppState>) -> CognitionState {
    let counts = load_counts(&state);
    let core_memories = state
        .memory
        .lock()
        .map(|m| m.context_for(nexonic_memory_engine::Reader::User).len())
        .unwrap_or(0);
    CognitionState {
        counts,
        recent: RECENT
            .lock()
            .map(|r| r.iter().cloned().collect())
            .unwrap_or_default(),
        core_memories,
    }
}

/// Pulses the interface itself witnesses (a voice heard, a plan chained).
#[tauri::command]
pub fn cognition_pulse(app: AppHandle, faculty: String, label: String) -> Result<(), String> {
    if index_of(&faculty).is_none() {
        return Err("Unknown faculty.".into());
    }
    // Shown and counted; what the interface witnesses is saved elsewhere (the chat).
    pulse_with(&app, &faculty, &label, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_go_to_the_faculty_that_matches_what_they_do() {
        assert_eq!(faculty_for_tool("see_screen", ""), "Perception");
        assert_eq!(faculty_for_tool("read_file", "~/notes.txt"), "Perception");
        assert_eq!(
            faculty_for_tool("search_files", "rent notice"),
            "Perception"
        );
        assert_eq!(faculty_for_tool("research", "best laptops"), "Reasoning");
        assert_eq!(faculty_for_tool("file_op", "move a b"), "Action");
        assert_eq!(faculty_for_tool("system_setting", "dark_mode on"), "Action");
        assert_eq!(faculty_for_tool("undo", "last"), "Action");
        assert_eq!(faculty_for_tool("document", "read"), "Perception");
        assert_eq!(faculty_for_tool("sheet", "set A1 | 4"), "Action");
    }

    #[test]
    fn plan_steps_count_tool_and_action_lines() {
        assert_eq!(
            plan_steps("Sure.\nTOOL: see screen\n  ACTION: open Safari\nDone"),
            2
        );
        assert_eq!(plan_steps("No tools here."), 0);
    }

    #[test]
    fn only_outcomes_are_journaled_and_not_twice_in_ten_minutes() {
        assert!(journals("Action") && journals("Perception"));
        assert!(!journals("Memory") && !journals("Learning"));
        let mut r = VecDeque::new();
        r.push_front(Pulse {
            faculty: "Action".into(),
            label: "Dark Mode on".into(),
            at: 1_000,
            stored: true,
        });
        assert!(recently_journaled(&r, "Action", "Dark Mode on", 1_300));
        assert!(!recently_journaled(&r, "Action", "Dark Mode on", 1_700));
        assert!(!recently_journaled(&r, "Action", "Volume 40", 1_300));
        assert_eq!(
            experience_text("Perception", "your screen"),
            "Saw: your screen"
        );
    }

    #[test]
    fn faculties_are_found_by_name() {
        assert_eq!(index_of("memory"), Some(4));
        assert_eq!(index_of("Dreaming"), None);
        assert_eq!(short(&"x ".repeat(200)).chars().count(), 140);
    }
}
