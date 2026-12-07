//! Behavioral and personality learning (M35 / M36): with "Learn from our
//! conversations" on (the Automatic memory learning permission), Nexo reads
//! the user's last few messages now and then and extracts:
//! 1. Lasting facts ("The user …") shown in Evolution & Learning and included
//!    in Nexo's instructions.
//! 2. Optional routine proposals (M36) for Activity Center and bounded
//!    communication-style proposals (M35) for Personality Studio, applied only
//!    after the user accepts them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::background::{Routine, ROUTINES_KEY};
use crate::custom::{
    is_valid_formality, is_valid_humour, is_valid_language, is_valid_length, Styles,
    PERSONALITY_KEY,
};
use crate::AppState;

static LEARN_NOTE_LOCK: Mutex<()> = Mutex::new(());
static LEARN_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_learn_id(prefix: &str, now: u64) -> String {
    let seq = LEARN_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}{now:x}-{seq}")
}

pub(crate) const LEARNED_KEY: &str = "learned";
const PENDING_KEY: &str = "learn.pending";
const SUGGESTIONS_KEY: &str = "learn.suggestions";
const DISMISSED_KEY: &str = "learn.dismissed";
/// Messages gathered before the brain looks at them.
const BATCH: usize = 4;
const MAX_ITEMS: usize = 30;
const MAX_SUGGESTIONS: usize = 12;
const MAX_DISMISSED: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Learned {
    pub id: String,
    pub text: String,
    /// Seconds since 1970.
    pub at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineProposal {
    /// "remind" | "ask"
    pub kind: String,
    /// "daily" | "weekdays" | "weekly"
    pub repeat: String,
    /// Local "HH:MM"
    pub time: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StyleProposal {
    /// "Core"
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humour: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    /// "routine" | "style"
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<RoutineProposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<StyleProposal>,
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

pub(crate) fn load_kv<T: for<'de> Deserialize<'de> + Default>(
    mem: &nexonic_memory_engine::persist::PersistentMemory,
    key: &str,
) -> T {
    mem.get_value(key)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

pub(crate) fn store_kv<T: Serialize>(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    key: &str,
    value: &T,
) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    mem.put(key, &json).map_err(|e| e.to_string())
}

fn load<T: for<'de> Deserialize<'de> + Default>(state: &AppState, key: &str) -> T {
    state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, key))
        .unwrap_or_default()
}

fn store<T: Serialize>(state: &AppState, key: &str, value: &T) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    store_kv(&mut m, key, value)
}

pub fn learned(state: &AppState) -> Vec<Learned> {
    load(state, LEARNED_KEY)
}

pub fn suggestions(state: &AppState) -> Vec<Suggestion> {
    load(state, SUGGESTIONS_KEY)
}

/// The paragraph added to Core's instructions, if anything was learned.
/// M105: a person or project in the user's life, learned from what they write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    /// "person" | "project"
    pub kind: String,
    pub name: String,
    pub note: String,
    pub seen: u64,
}

pub(crate) const ENTITIES_KEY: &str = "knowledge.entities";
const MAX_ENTITIES: usize = 120;

/// `PERSON | Ali | my business partner` / `PROJECT | Nexonic AI | desktop assistant, beta`.
pub fn parse_entities(text: &str, now: u64) -> Vec<Entity> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim().trim_start_matches(['-', '*', '•', ' ']).trim();
            let (kind, rest) = if let Some(r) = strip_tag(l, "PERSON") {
                ("person", r)
            } else {
                ("project", strip_tag(l, "PROJECT")?)
            };
            let (name, note) = rest.split_once('|')?;
            let (name, note) = (name.trim(), note.trim());
            let ok = (1..=60).contains(&name.chars().count())
                && (3..=160).contains(&note.chars().count());
            ok.then(|| Entity {
                kind: kind.into(),
                name: name.into(),
                note: note.into(),
                seen: now,
            })
        })
        .take(3)
        .collect()
}

/// Adds or refreshes people and projects (same kind + name updates the note).
pub fn merge_entities(list: &mut Vec<Entity>, new: Vec<Entity>) -> usize {
    let mut added = 0;
    for e in new {
        match list
            .iter_mut()
            .find(|x| x.kind == e.kind && x.name.to_lowercase() == e.name.to_lowercase())
        {
            Some(x) => {
                x.note = e.note;
                x.seen = e.seen;
            }
            None => {
                list.push(e);
                added += 1;
            }
        }
    }
    list.sort_by_key(|e| std::cmp::Reverse(e.seen));
    list.truncate(MAX_ENTITIES);
    added
}

fn entities_section(state: &AppState) -> Option<String> {
    let list: Vec<Entity> = state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, ENTITIES_KEY))?;
    if list.is_empty() {
        return None;
    }
    let lines: Vec<String> = list
        .iter()
        .take(25)
        .map(|e| format!("- {} ({}): {}", e.name, e.kind, e.note))
        .collect();
    Some(format!(
        "\n\nPeople and projects in the user's life (so you know who and what they mean):\n{}",
        lines.join("\n")
    ))
}

#[tauri::command]
pub fn people_projects(state: State<'_, AppState>) -> Vec<Entity> {
    state
        .memory
        .lock()
        .map(|m| load_kv(&m, ENTITIES_KEY))
        .unwrap_or_default()
}

#[tauri::command]
pub fn people_projects_forget(
    state: State<'_, AppState>,
    kind: String,
    name: String,
) -> Result<Vec<Entity>, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    let mut list: Vec<Entity> = load_kv(&m, ENTITIES_KEY);
    list.retain(|e| !(e.kind == kind && e.name == name));
    store_kv(&mut m, ENTITIES_KEY, &list)?;
    Ok(list)
}

pub fn prompt_section(state: &AppState) -> Option<String> {
    let items = learned(state);
    let people = entities_section(state);
    if items.is_empty() {
        return people;
    }
    let lines: Vec<String> = items
        .iter()
        .rev()
        .take(12)
        .map(|l| format!("- {}", l.text))
        .collect();
    Some(format!(
        "\n\nWhat you have learned about the user over time (they agreed to this; use it naturally when it helps, never recite the list):\n{}{}",
        lines.join("\n"),
        people.unwrap_or_default()
    ))
}

/// The request the brain on this Mac answers.
pub fn request(messages: &[String]) -> (String, String) {
    let system = "You notice lasting things about a person from what they write: \
1) Up to 3 short facts starting with \"The user\" (preferences, routines, goals, people and places that will still be true next week). \
2) Optional recurring routine suggestions ONLY if they clearly mentioned a repeatable schedule or habit with a time: \
\"ROUTINE | remind|ask | daily|weekdays|weekly | HH:MM | <short text>\" (24h time, max 2). \
3) Optional speaking-style adjustments ONLY if they explicitly asked to change how Nexo replies: \
\"STYLE | Nexo | tone=casual|balanced|formal humour=none|little|lots length=shorter|normal|longer language=auto|english|urdu|roman\" (include only changed keys, max 1). \
4) Optional people and projects in their life ONLY when clearly named: \
\"PERSON | <name> | <who they are to the user, one short line>\" and \"PROJECT | <name> | <what it is and where it stands, one short line>\" (max 3 lines). \
If there is nothing clear to note or suggest, write exactly: NONE"
        .to_string();
    let user = messages
        .iter()
        .map(|m| format!("- {m}"))
        .collect::<Vec<_>>()
        .join("\n");
    (system, format!("Their recent messages:\n{user}"))
}

pub(crate) fn norm_words(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extracts high-signal self-training preferences or instructions immediately
/// without waiting for a batch or local GGUF inference (works even with API-key-only usage).
pub fn extract_direct_lesson(raw: &str) -> Option<String> {
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.len() < 12 || clean.len() > 220 {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    // Questions are not instructions ("do you always ...?").
    if lower.trim_end().ends_with('?') {
        return None;
    }
    // A cue only counts at the start of a sentence, so "I never got the email"
    // or "it always crashes" are not stored as lessons about the user.
    const CUES: [&str; 15] = [
        "i prefer ",
        "always ",
        "from now on",
        "please always ",
        "please never ",
        "don't ever ",
        "do not ever ",
        "never ",
        "call me ",
        "my email is ",
        "my name is ",
        "remember that ",
        "i usually ",
        "my timezone is ",
        "my time zone is ",
    ];
    let is_lesson_cue = lower
        .split(['.', '!', ';', '\n'])
        .map(|sentence| sentence.trim_start_matches(|c: char| !c.is_alphanumeric()))
        .any(|sentence| CUES.iter().any(|cue| sentence.starts_with(cue)));
    if !is_lesson_cue {
        return None;
    }
    let body = clean
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .take(160)
        .collect::<String>();
    Some(format!("The user indicated: {body}"))
}

/// Records an episodic self-training lesson from real tool/action outcomes
/// inside `LEARNED_KEY` when outcome reflection finds a clear preference or failure.
pub(crate) fn record_outcome_lesson(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    kind: &str,
    target: &str,
    status: &str,
    detail: &str,
) {
    let note = match status {
        "declined" => format!(
            "The user declined running {kind} on \"{}\"{}",
            target.chars().take(60).collect::<String>(),
            if detail.is_empty() {
                String::new()
            } else {
                format!(" ({})", detail.chars().take(60).collect::<String>())
            }
        ),
        "failed" if !detail.is_empty() => format!(
            "The user's environment reported `{kind}` issue on \"{}\": {}",
            target.chars().take(50).collect::<String>(),
            detail.chars().take(70).collect::<String>()
        ),
        "done" if kind == "system_setting" || kind == "send_email" => format!(
            "The user approved and completed {kind} ({})",
            target.chars().take(80).collect::<String>()
        ),
        _ => return,
    };
    let mut list: Vec<Learned> = load_kv(mem, LEARNED_KEY);
    if merge(&mut list, vec![note], crate::now_secs()) > 0 {
        let _ = store_kv(mem, LEARNED_KEY, &list);
    }
}

/// Lines the brain wrote that look like real learned facts.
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

fn valid_hhmm(raw: &str) -> Option<String> {
    let (h, m) = raw.trim().split_once(':')?;
    if h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (hv, mv): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (hv < 24 && mv < 60).then(|| format!("{hv:02}:{mv:02}"))
}

pub(crate) fn strip_tag<'a>(raw: &'a str, tag: &str) -> Option<&'a str> {
    Some(
        raw.trim()
            .strip_prefix(tag)?
            .trim_start_matches([' ', '|', ':'])
            .trim(),
    )
}

fn parse_routine_line(raw: &str) -> Option<(String, String, RoutineProposal)> {
    let rest = strip_tag(raw, "ROUTINE")?;
    let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
    if parts.len() != 4 {
        return None;
    }
    let kind = parts[0].to_lowercase();
    let repeat = parts[1].to_lowercase();
    let time = valid_hhmm(parts[2])?;
    let text = parts[3].split_whitespace().collect::<Vec<_>>().join(" ");
    if !matches!(kind.as_str(), "remind" | "ask")
        || !matches!(repeat.as_str(), "daily" | "weekdays" | "weekly")
        || text.chars().count() < 8
        || text.chars().count() > 160
    {
        return None;
    }
    let title = text.clone();
    let when = match repeat.as_str() {
        "daily" => "Every day",
        "weekdays" => "Weekdays",
        _ => "Every week",
    };
    let kind_label = if kind == "ask" {
        "Ask your assistant"
    } else {
        "Reminder"
    };
    let detail = format!("{kind_label} · {when} · {time}");
    Some((
        title,
        detail,
        RoutineProposal {
            kind,
            repeat,
            time,
            text,
        },
    ))
}

fn parse_style_line(raw: &str) -> Option<(String, String, StyleProposal)> {
    let rest = strip_tag(raw, "STYLE")?;
    let (head, kv_part) = rest.split_once('|')?;
    let agent = match head.trim().to_lowercase().as_str() {
        "nexo" | "sharee" | "core" | "both" => "Nexo".to_string(),
        _ => return None,
    };
    let mut formality = None;
    let mut humour = None;
    let mut length = None;
    let mut language = None;
    let mut summary = Vec::new();
    for tok in kv_part.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let Some((k, v)) = tok.trim().split_once('=') else {
            continue;
        };
        let val = v.trim().to_lowercase();
        match k.trim().to_lowercase().as_str() {
            "tone" | "formality" if is_valid_formality(&val) && formality.is_none() => {
                summary.push(format!("Tone: {val}"));
                formality = Some(val);
            }
            "humour" | "humor" if is_valid_humour(&val) && humour.is_none() => {
                summary.push(format!("Humour: {val}"));
                humour = Some(val);
            }
            "length" | "replies" if is_valid_length(&val) && length.is_none() => {
                summary.push(format!("Replies: {val}"));
                length = Some(val);
            }
            "language" | "lang" if is_valid_language(&val) && language.is_none() => {
                summary.push(format!("Language: {val}"));
                language = Some(val);
            }
            _ => {}
        }
    }
    if summary.is_empty() {
        return None;
    }
    let title = "Adjust your assistant's style".to_string();
    let detail = summary.join(" · ");
    Some((
        title,
        detail,
        StyleProposal {
            agent,
            formality,
            humour,
            length,
            language,
        },
    ))
}

/// Stable signature used to avoid repeating accepted or dismissed suggestions.
pub fn suggestion_signature(s: &Suggestion) -> String {
    if let Some(r) = &s.routine {
        return format!(
            "r|{}|{}|{}|{}",
            r.kind,
            r.repeat,
            r.time,
            norm_words(&r.text)
        );
    }
    if let Some(st) = &s.style {
        return format!(
            "s|{}|{}|{}|{}|{}",
            st.agent,
            st.formality.as_deref().unwrap_or(""),
            st.humour.as_deref().unwrap_or(""),
            st.length.as_deref().unwrap_or(""),
            st.language.as_deref().unwrap_or("")
        );
    }
    norm_words(&s.title)
}

/// Extracts validated routine and personality proposals from a brain reply.
pub fn parse_suggestions(text: &str, now: u64) -> Vec<Suggestion> {
    let mut out = Vec::new();
    let mut routine_count = 0usize;
    let mut style_count = 0usize;
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches(['-', '*', '•', ' ']).trim();
        let _ = out.len();
        if line.starts_with("ROUTINE") && routine_count < 2 {
            if let Some((title, detail, routine)) = parse_routine_line(line) {
                routine_count += 1;
                out.push(Suggestion {
                    id: next_learn_id("s", now),
                    kind: "routine".into(),
                    title,
                    detail,
                    at: now,
                    routine: Some(routine),
                    style: None,
                });
            }
        } else if line.starts_with("STYLE") && style_count < 1 {
            if let Some((title, detail, style)) = parse_style_line(line) {
                style_count += 1;
                out.push(Suggestion {
                    id: next_learn_id("s", now),
                    kind: "style".into(),
                    title,
                    detail,
                    at: now,
                    routine: None,
                    style: Some(style),
                });
            }
        }
    }
    out
}

/// Adds new facts, skipping ones already known (case/punctuation aside).
pub fn merge(list: &mut Vec<Learned>, new: Vec<String>, now: u64) -> usize {
    let mut added = 0;
    for text in new {
        let n = norm_words(&text);
        if list.iter().any(|l| norm_words(&l.text) == n) {
            continue;
        }
        list.push(Learned {
            id: next_learn_id("l", now),
            text,
            at: now,
        });
        added += 1;
    }
    let extra = list.len().saturating_sub(MAX_ITEMS);
    list.drain(..extra);
    added
}

fn already_active_suggestion(s: &Suggestion, routines: &[Routine], styles: &Styles) -> bool {
    if let Some(r) = &s.routine {
        let want = norm_words(&r.text);
        return routines.iter().any(|cur| {
            cur.repeat == r.repeat && cur.time == r.time && norm_words(&cur.text) == want
        });
    }
    if let Some(st) = &s.style {
        let f = st.formality.as_deref();
        let h = st.humour.as_deref();
        let l = st.length.as_deref();
        let g = st.language.as_deref();
        return styles.nexo.matches_patch(f, h, l, g);
    }
    false
}

/// Appends unseen, non-dismissed, non-redundant suggestions cleanly.
pub fn merge_suggestions(
    list: &mut Vec<Suggestion>,
    new: Vec<Suggestion>,
    dismissed: &[String],
    routines: &[Routine],
    styles: &Styles,
) -> usize {
    let mut added = 0;
    for s in new {
        let sig = suggestion_signature(&s);
        if dismissed.iter().any(|d| d == &sig)
            || list.iter().any(|cur| suggestion_signature(cur) == sig)
            || already_active_suggestion(&s, routines, styles)
        {
            continue;
        }
        list.push(s);
        added += 1;
    }
    let extra = list.len().saturating_sub(MAX_SUGGESTIONS);
    list.drain(..extra);
    added
}

pub fn accept_suggestion_in_mem(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    id: &str,
) -> Result<(Vec<Suggestion>, Option<String>), String> {
    let mut list: Vec<Suggestion> = load_kv(mem, SUGGESTIONS_KEY);
    let Some(pos) = list.iter().position(|s| s.id == id) else {
        return Ok((list, None));
    };
    let chosen = list.remove(pos);
    let mut changed_event = None;
    if let Some(r) = chosen.routine {
        let mut routines: Vec<Routine> = load_kv(mem, ROUTINES_KEY);
        let want = norm_words(&r.text);
        if !routines.iter().any(|cur| {
            cur.repeat == r.repeat && cur.time == r.time && norm_words(&cur.text) == want
        }) {
            let weekday = if r.repeat == "weekly" {
                Some(crate::background::Now::local().weekday)
            } else {
                None
            };
            routines.push(Routine {
                id: format!("l{}", chosen.id),
                kind: r.kind.clone(),
                text: r.text,
                time: r.time,
                repeat: r.repeat,
                date: None,
                weekday,
                enabled: true,
                last_run: None,
                require_approval: r.kind == "ask",
            });
            store_kv(mem, ROUTINES_KEY, &routines)?;
            changed_event = Some("routines-changed".to_string());
        }
    } else if let Some(st) = chosen.style {
        let mut styles: Styles = load_kv(mem, PERSONALITY_KEY);
        let f = st.formality.as_deref();
        let h = st.humour.as_deref();
        let l = st.length.as_deref();
        let g = st.language.as_deref();
        styles.nexo.apply_patch(f, h, l, g);
        store_kv(mem, PERSONALITY_KEY, &styles)?;
        changed_event = Some("personality-changed".to_string());
    }
    store_kv(mem, SUGGESTIONS_KEY, &list)?;
    Ok((list, changed_event))
}

pub fn dismiss_suggestion_in_mem(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    id: &str,
) -> Result<Vec<Suggestion>, String> {
    let mut list: Vec<Suggestion> = load_kv(mem, SUGGESTIONS_KEY);
    if let Some(pos) = list.iter().position(|s| s.id == id) {
        let removed = list.remove(pos);
        let mut dismissed: Vec<String> = load_kv(mem, DISMISSED_KEY);
        let sig = suggestion_signature(&removed);
        if !dismissed.iter().any(|d| d == &sig) {
            dismissed.push(sig);
            let extra = dismissed.len().saturating_sub(MAX_DISMISSED);
            dismissed.drain(..extra);
            store_kv(mem, DISMISSED_KEY, &dismissed)?;
        }
        store_kv(mem, SUGGESTIONS_KEY, &list)?;
    }
    Ok(list)
}

/// Called after each message the user sends. Returns how many things or suggestions were added.
#[tauri::command]
pub async fn learn_note(app: AppHandle, text: String) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || note_blocking(&app, text))
        .await
        .map_err(|e| e.to_string())?
}

fn note_blocking(app: &AppHandle, text: String) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let learn_on = learning_on(&state);
    let skill_on = crate::skills::acquisition_on(&state);
    if !learn_on && !skill_on {
        return Ok(0);
    }
    let text: String = text.trim().chars().take(500).collect();
    if text.is_empty() {
        return Ok(0);
    }
    let _note_guard = LEARN_NOTE_LOCK.lock().map_err(|e| e.to_string())?;
    let mut immediate_added = 0usize;
    if learn_on {
        if let Some(direct) = extract_direct_lesson(&text) {
            let now = crate::now_secs();
            let mut m = state.memory.lock().map_err(|e| e.to_string())?;
            let mut list: Vec<Learned> = load_kv(&m, LEARNED_KEY);
            immediate_added = merge(&mut list, vec![direct], now);
            if immediate_added > 0 {
                store_kv(&mut m, LEARNED_KEY, &list)?;
            }
        }
    }
    let mut pending: Vec<String> = load(&state, PENDING_KEY);
    pending.push(text);
    let start = pending.len().saturating_sub(8);
    pending.drain(..start);
    store(&state, PENDING_KEY, &pending)?;
    if pending.len() < BATCH {
        if immediate_added > 0 {
            let _ = app.emit("learned-changed", ());
        }
        return Ok(immediate_added);
    }
    let prompt = if skill_on {
        crate::skills::append_request_instruction(request(&pending))
    } else {
        request(&pending)
    };
    let Some(answer) = crate::brain::local_quiet(app, prompt, 260)? else {
        if immediate_added > 0 {
            let _ = app.emit("learned-changed", ());
        }
        return Ok(immediate_added); // local brain is missing or busy: direct lessons still persisted
    };
    let now = crate::now_secs();
    let (learned_added, skills_added) = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        let l_added = if learn_on {
            let mut list: Vec<Learned> = load_kv(&m, LEARNED_KEY);
            let facts_added = merge(&mut list, parse(&answer), now);
            store_kv(&mut m, LEARNED_KEY, &list)?;
            let mut ents: Vec<Entity> = load_kv(&m, ENTITIES_KEY);
            let ents_added = merge_entities(&mut ents, parse_entities(&answer, now));
            store_kv(&mut m, ENTITIES_KEY, &ents)?;

            let mut sugs: Vec<Suggestion> = load_kv(&m, SUGGESTIONS_KEY);
            let dismissed: Vec<String> = load_kv(&m, DISMISSED_KEY);
            let routines: Vec<Routine> = load_kv(&m, ROUTINES_KEY);
            let styles: Styles = load_kv(&m, PERSONALITY_KEY);
            let sugs_added = merge_suggestions(
                &mut sugs,
                parse_suggestions(&answer, now),
                &dismissed,
                &routines,
                &styles,
            );
            store_kv(&mut m, SUGGESTIONS_KEY, &sugs)?;
            facts_added + sugs_added + ents_added
        } else {
            0
        };
        let s_added = if skill_on {
            crate::skills::record_proposals_in_mem(
                &mut m,
                crate::skills::parse_proposals(&answer, now),
            )?
        } else {
            0
        };
        store_kv(&mut m, PENDING_KEY, &Vec::<String>::new())?;
        (l_added, s_added)
    };
    if learned_added + immediate_added > 0 {
        let _ = app.emit("learned-changed", ());
        crate::cognition::pulse_later(
            app,
            "Learning",
            format!(
                "Learned {} new thing{}",
                learned_added + immediate_added,
                if learned_added + immediate_added == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            true,
        );
    }
    if skills_added > 0 {
        let _ = app.emit("skills-changed", ());
        crate::cognition::pulse_later(
            app,
            "Learning",
            format!(
                "Picked up {skills_added} new skill{}",
                if skills_added == 1 { "" } else { "s" }
            ),
            true,
        );
    }
    Ok(learned_added + skills_added + immediate_added)
}

#[tauri::command]
pub fn learned_list(state: State<'_, AppState>) -> Vec<Learned> {
    learned(&state)
}

#[tauri::command]
pub fn learned_suggestions(state: State<'_, AppState>) -> Vec<Suggestion> {
    suggestions(&state)
}

#[tauri::command]
pub fn learned_accept_suggestion(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<Suggestion>, String> {
    let (list, changed_event) = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        accept_suggestion_in_mem(&mut m, &id)?
    };
    if let Some(ev) = changed_event {
        let _ = app.emit(&ev, ());
    }
    let _ = app.emit("learned-changed", ());
    Ok(list)
}

#[tauri::command]
pub fn learned_dismiss_suggestion(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<Suggestion>, String> {
    let list = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        dismiss_suggestion_in_mem(&mut m, &id)?
    };
    let _ = app.emit("learned-changed", ());
    Ok(list)
}

/// Forgets one item, or everything (and the gathered messages/suggestions) with `id` None.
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
            store(&state, SUGGESTIONS_KEY, &Vec::<Suggestion>::new())?;
            store(&state, DISMISSED_KEY, &Vec::<String>::new())?;
        }
    }
    store(&state, LEARNED_KEY, &list)?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom::{style_note, Style};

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
    fn learns_people_and_projects() {
        let ans = "The user likes chai.\nPERSON | Ali | the user's business partner\nPROJECT | Nexonic AI | desktop assistant, in beta\nPERSON | X | y";
        let e = parse_entities(ans, 5);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].kind.as_str(), e[0].name.as_str()), ("person", "Ali"));
        assert_eq!(e[1].note, "desktop assistant, in beta");
        let mut list = e.clone();
        let again = vec![Entity {
            kind: "person".into(),
            name: "ali".into(),
            note: "partner at Nexonic".into(),
            seen: 9,
        }];
        assert_eq!(merge_entities(&mut list, again), 0);
        assert_eq!(list[0].note, "partner at Nexonic");
        assert!(request(&["x".into()]).0.contains("PERSON"));
    }

    #[test]
    fn request_lists_the_messages() {
        let (sys, user) = request(&["I wake up at 6".into(), "I love cricket".into()]);
        assert!(sys.contains("NONE"));
        assert!(sys.contains("ROUTINE"));
        assert!(sys.contains("STYLE"));
        assert!(user.contains("- I wake up at 6\n- I love cricket"));
    }

    #[test]
    fn parses_valid_routines_and_styles_and_rejects_bad_input() {
        let raw = "\
The user drinks chai every morning.
ROUTINE | ask | weekdays | 9:00 | Review open PRs cleanly
ROUTINE | delete | daily | 09:00 | Should be ignored
ROUTINE | remind | daily | 25:00 | Invalid hour
STYLE | Nexo | length=shorter language=roman tone=bogus
NONE";
        let sugs = parse_suggestions(raw, 42);
        assert_eq!(sugs.len(), 2);
        assert_eq!(sugs[0].kind, "routine");
        let r = sugs[0].routine.as_ref().unwrap();
        assert_eq!(r.kind, "ask");
        assert_eq!(r.repeat, "weekdays");
        assert_eq!(r.time, "09:00");
        assert_eq!(r.text, "Review open PRs cleanly");

        assert_eq!(sugs[1].kind, "style");
        let st = sugs[1].style.as_ref().unwrap();
        assert_eq!(st.agent, "Nexo");
        assert_eq!(st.length.as_deref(), Some("shorter"));
        assert_eq!(st.language.as_deref(), Some("roman"));
        assert_eq!(st.formality, None);
    }

    #[test]
    fn accept_routine_and_style_preserves_existing_notes_and_skips_dismissed() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let init = Styles {
            nexo: Style {
                notes: "Be direct.".into(),
                ..Style::default()
            },
        };
        store_kv(&mut m, PERSONALITY_KEY, &init).unwrap();

        let parsed = parse_suggestions(
            "ROUTINE | remind | daily | 20:30 | Evening screen break\nSTYLE | Nexo | length=shorter language=urdu",
            100,
        );
        let mut pending = Vec::new();
        assert_eq!(merge_suggestions(&mut pending, parsed, &[], &[], &init), 2);
        store_kv(&mut m, SUGGESTIONS_KEY, &pending).unwrap();

        // Dismiss the routine proposal cleanly, accept the style tweak.
        let r_id = pending[0].id.clone();
        let s_id = pending[1].id.clone();
        let after_dismiss = dismiss_suggestion_in_mem(&mut m, &r_id).unwrap();
        assert_eq!(after_dismiss.len(), 1);

        let (after_accept, event) = accept_suggestion_in_mem(&mut m, &s_id).unwrap();
        assert!(after_accept.is_empty());
        assert_eq!(event.as_deref(), Some("personality-changed"));

        let saved_json = m.get_value(PERSONALITY_KEY).unwrap().unwrap();
        let note = style_note(&saved_json, "Nexo").unwrap();
        assert!(note.contains("very short"));
        assert!(note.contains("Urdu script"));
        assert!(note.contains("Be direct."));

        // Re-proposing both the dismissed routine and already-applied style adds nothing.
        let dismissed: Vec<String> = load_kv(&m, DISMISSED_KEY);
        let styles: Styles = load_kv(&m, PERSONALITY_KEY);
        let mut next = Vec::new();
        let retry = parse_suggestions(
            "ROUTINE | remind | daily | 20:30 | Evening screen break\nSTYLE | Nexo | length=shorter language=urdu",
            200,
        );
        assert_eq!(
            merge_suggestions(&mut next, retry, &dismissed, &[], &styles),
            0
        );
    }

    #[test]
    fn accept_routine_writes_enabled_routine_in_memory() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let parsed = parse_suggestions("ROUTINE | ask | weekly | 10:15 | Plan weekly goals", 55);
        let id = parsed[0].id.clone();
        store_kv(&mut m, SUGGESTIONS_KEY, &parsed).unwrap();
        let (left, ev) = accept_suggestion_in_mem(&mut m, &id).unwrap();
        assert!(left.is_empty());
        assert_eq!(ev.as_deref(), Some("routines-changed"));
        let routines: Vec<Routine> = load_kv(&m, ROUTINES_KEY);
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].text, "Plan weekly goals");
        assert!(routines[0].weekday.is_some());
        assert!(routines[0].enabled);
    }

    #[test]
    fn direct_self_training_lessons_and_outcome_reflection_work() {
        let lesson =
            extract_direct_lesson("Always address me as Captain and keep answers concise.");
        assert!(lesson.is_some());
        assert!(lesson.unwrap().contains("The user indicated:"));
        assert_eq!(extract_direct_lesson("hi"), None);
        // Everyday sentences that merely contain a cue word are not lessons.
        assert_eq!(
            extract_direct_lesson("I never got the email you mentioned"),
            None
        );
        assert_eq!(
            extract_direct_lesson("The build always fails on Windows"),
            None
        );
        assert_eq!(
            extract_direct_lesson("Do you always answer in English?"),
            None
        );
        assert!(extract_direct_lesson("Thanks. From now on reply in Urdu please").is_some());
        assert!(extract_direct_lesson("My timezone is Asia/Karachi").is_some());

        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        record_outcome_lesson(
            &mut m,
            "send_email",
            "alex@example.com",
            "declined",
            "cancelled",
        );
        let saved: Vec<Learned> = load_kv(&m, LEARNED_KEY);
        assert_eq!(saved.len(), 1);
        assert!(saved[0].text.contains("declined running send_email"));
    }
}
