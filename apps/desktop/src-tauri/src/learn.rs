//! Learning about the user, first step (M36): with "Learn from our
//! conversations" on (the Automatic memory learning permission), the brain on
//! this Mac reads the user's last few messages now and then and writes down
//! lasting things about them (preferences, routines, goals). Nothing leaves
//! the Mac for this; the user sees every item in Evolution & Learning and can
//! delete any of them. Sharee and Nexa get the list in their instructions.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

const LEARNED_KEY: &str = "learned";
const PENDING_KEY: &str = "learn.pending";
/// Messages gathered before the brain looks at them.
const BATCH: usize = 4;
const MAX_ITEMS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Learned {
    pub id: String,
    pub text: String,
    /// Seconds since 1970.
    pub at: u64,
}

pub(crate) fn learning_on(state: &AppState) -> bool {
    use nexonic_permissions::{Actor, Capability, Decision};
    state.permissions.lock().is_ok_and(|mut p| {
        matches!(
            p.check(&Actor::User, Capability::AutomaticMemoryLearning, None),
            Decision::Allowed
        )
    })
}

fn load<T: for<'de> Deserialize<'de> + Default>(state: &AppState, key: &str) -> T {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(key).ok().flatten())
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn store<T: Serialize>(state: &AppState, key: &str, value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(key, &json).map_err(|e| e.to_string())
}

pub fn learned(state: &AppState) -> Vec<Learned> {
    load(state, LEARNED_KEY)
}

/// The paragraph added to Sharee's and Nexa's instructions, if anything was learned.
pub fn prompt_section(state: &AppState) -> Option<String> {
    let items = learned(state);
    if items.is_empty() {
        return None;
    }
    let lines: Vec<String> = items
        .iter()
        .rev()
        .take(12)
        .map(|l| format!("- {}", l.text))
        .collect();
    Some(format!(
        "\n\nWhat you have learned about the user over time (they agreed to this; use it naturally when it helps, never recite the list):\n{}",
        lines.join("\n")
    ))
}

/// The request the brain on this Mac answers.
pub fn request(messages: &[String]) -> (String, String) {
    let system = "You notice lasting things about a person from what they write: their preferences, routines, goals, \
people and places that matter to them. Only things they said about themselves that will still be true next week. \
Write each as one short sentence starting with \"The user\". At most 3 lines. If there is nothing like that, write exactly: NONE"
        .to_string();
    let user = messages
        .iter()
        .map(|m| format!("- {m}"))
        .collect::<Vec<_>>()
        .join("\n");
    (system, format!("Their recent messages:\n{user}"))
}

/// Lines the brain wrote that look like real items.
pub fn parse(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['-', '*', '•', ' '])
                .trim()
                .to_string()
        })
        .filter(|l| l.to_lowercase().starts_with("the user") && l.len() >= 14 && l.len() <= 180)
        .take(3)
        .collect()
}

/// Adds new items, skipping ones already known (same words, case aside).
pub fn merge(list: &mut Vec<Learned>, new: Vec<String>, now: u64) -> usize {
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut added = 0;
    for (i, text) in new.into_iter().enumerate() {
        let n = norm(&text);
        if list.iter().any(|l| norm(&l.text) == n) {
            continue;
        }
        list.push(Learned {
            id: format!("{now:x}{i}"),
            text,
            at: now,
        });
        added += 1;
    }
    let extra = list.len().saturating_sub(MAX_ITEMS);
    list.drain(..extra);
    added
}

/// Called after each message the user sends. Returns how many things were learned.
#[tauri::command]
pub async fn learn_note(app: AppHandle, text: String) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || note_blocking(&app, text))
        .await
        .map_err(|e| e.to_string())?
}

fn note_blocking(app: &AppHandle, text: String) -> Result<usize, String> {
    let state = app.state::<AppState>();
    if !learning_on(&state) {
        return Ok(0);
    }
    let text: String = text.trim().chars().take(500).collect();
    if text.is_empty() {
        return Ok(0);
    }
    let mut pending: Vec<String> = load(&state, PENDING_KEY);
    pending.push(text);
    let start = pending.len().saturating_sub(8);
    pending.drain(..start);
    store(&state, PENDING_KEY, &pending)?;
    if pending.len() < BATCH {
        return Ok(0);
    }
    let Some(answer) = crate::brain::local_quiet(app, request(&pending), 160)? else {
        return Ok(0); // the brain on this Mac is missing or busy: try next time
    };
    let mut list = learned(&state);
    let added = merge(&mut list, parse(&answer), crate::now_secs());
    store(&state, LEARNED_KEY, &list)?;
    store(&state, PENDING_KEY, &Vec::<String>::new())?;
    Ok(added)
}

#[tauri::command]
pub fn learned_list(state: State<'_, AppState>) -> Vec<Learned> {
    learned(&state)
}

/// Forgets one item, or everything (and the gathered messages) with `id` None.
#[tauri::command]
pub fn learned_forget(
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<Vec<Learned>, String> {
    let mut list = learned(&state);
    match id {
        Some(id) => list.retain(|l| l.id != id),
        None => {
            list.clear();
            store(&state, PENDING_KEY, &Vec::<String>::new())?;
        }
    }
    store(&state, LEARNED_KEY, &list)?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_real_items() {
        let out = parse("- The user prefers short answers.\n* The user works on Nexonic AI every morning.\nSure! Here you go\nNONE\nThe user");
        assert_eq!(
            out,
            vec![
                "The user prefers short answers.",
                "The user works on Nexonic AI every morning."
            ]
        );
        assert!(parse("NONE").is_empty());
    }

    #[test]
    fn merge_skips_what_is_known_and_stays_bounded() {
        let mut list = Vec::new();
        assert_eq!(merge(&mut list, vec!["The user likes chai.".into()], 1), 1);
        assert_eq!(
            merge(
                &mut list,
                vec![
                    "the user likes CHAI".into(),
                    "The user lives in Islamabad.".into()
                ],
                2
            ),
            1
        );
        assert_eq!(list.len(), 2);
        for i in 0..40 {
            merge(&mut list, vec![format!("The user fact number {i}.")], 3 + i);
        }
        assert_eq!(list.len(), MAX_ITEMS);
        assert!(list.iter().all(|l| l.text != "The user likes chai."));
    }

    #[test]
    fn request_lists_the_messages() {
        let (sys, user) = request(&["I wake up at 6".into(), "I love cricket".into()]);
        assert!(sys.contains("NONE"));
        assert!(user.contains("- I wake up at 6\n- I love cricket"));
    }
}
