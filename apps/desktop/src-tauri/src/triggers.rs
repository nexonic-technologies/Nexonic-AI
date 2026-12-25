//! Watchers and the activity timeline (M70, M119).
//!
//! A watcher looks at one thing: a folder, a web page, new email, the calendar or the clock. When
//! something happened it says what, and, if the user wrote what to do then, Nexo does it: the event
//! goes to the goal that belongs to the watcher (goals.rs), with the same limits as every goal.
//! Looking changes nothing, stays inside the home folder and on public addresses, and follows the
//! user's rules and the emergency stop.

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
/// Pages and mail servers belong to others: look less often than at a folder.
const WEB_EVERY_SECS: u64 = 15 * 60;
const MAIL_EVERY_SECS: u64 = 3 * 60;
const CALENDAR_EVERY_SECS: u64 = 2 * 60;
/// Most of a folder list and of a page that is kept to tell what changed.
const MAX_LIST: usize = 100_000;
const MAX_PAGE: usize = 30_000;
/// Downloads that are not finished, and files an open document leaves next to it.
const UNFINISHED: &[&str] = &[
    ".crdownload",
    ".part",
    ".partial",
    ".download",
    ".tmp",
    ".opdownload",
];
/// Files the system writes on its own: not a change the user cares about.
const SYSTEM_FILES: &[&str] = &[".DS_Store", ".localized", "desktop.ini", "Thumbs.db"];

static LAST_WATCHER_TICK: AtomicU64 = AtomicU64::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EventTrigger {
    pub id: String,
    pub title: String,
    /// `"folder_watch"` | `"web_diff"` | `"new_mail"` | `"before_meeting"` | `"countdown"`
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
    /// Why the last look did not work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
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
        "new_mail" | "email" | "mail" | "inbox" => Ok("new_mail"),
        "before_meeting" | "meeting" | "meetings" | "calendar" => Ok("before_meeting"),
        _ => {
            Err("Nexo can watch: a folder, a web page, email, meetings, or a date and time.".into())
        }
    }
}

/// Checks what a watcher should look at.
pub fn validate_trigger_target(kind: &str, raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    match kind {
        // Every email, or only those from someone or with some words.
        "new_mail" => {
            let words: String = clean
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect();
            return Ok(match words.to_ascii_lowercase().as_str() {
                "" | "any" | "all" | "every" | "inbox" => "any".into(),
                _ => words,
            });
        }
        // How many minutes before.
        "before_meeting" => {
            let digits: String = clean.chars().filter(char::is_ascii_digit).take(4).collect();
            let minutes = digits.parse::<u32>().unwrap_or(15);
            return Ok(minutes.clamp(2, 120).to_string());
        }
        _ => {}
    }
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

/// What is in a folder, one line per item: `name\tsize\tchanged`. `None` while something in it is
/// still being written.
fn folder_rows(path: &Path, now: u64) -> Result<Option<Vec<String>>, String> {
    let rd =
        std::fs::read_dir(path).map_err(|e| format!("Could not watch {}: {e}", path.display()))?;
    let mut rows = Vec::new();
    for entry in rd.flatten().take(MAX_FOLDER_ITEMS) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if SYSTEM_FILES.contains(&name.as_str())
            || name.starts_with("~$")
            || UNFINISHED.iter().any(|e| lower.ends_with(e))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let changed = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        if meta.is_file() && changed <= now && now - changed < 5 {
            return Ok(None);
        }
        let size = if meta.is_dir() { 0 } else { meta.len() };
        rows.push(format!("{name}\t{size}\t{changed}"));
    }
    rows.sort();
    Ok(Some(rows))
}

/// "New: a.pdf, b.pdf. Changed: c.txt. Gone: d.txt." `None` when nothing happened.
fn folder_news(before: &str, rows: &[String]) -> Option<String> {
    let name = |row: &str| row.split('\t').next().unwrap_or("").to_string();
    let old: std::collections::HashMap<String, &str> =
        before.lines().map(|r| (name(r), r)).collect();
    let (mut new, mut changed) = (Vec::new(), Vec::new());
    let mut still = std::collections::HashSet::new();
    for r in rows {
        let n = name(r);
        match old.get(&n) {
            None => new.push(n.clone()),
            Some(o) if *o != r => changed.push(n.clone()),
            _ => {}
        }
        still.insert(n);
    }
    let mut gone: Vec<String> = old
        .keys()
        .filter(|n| !still.contains(*n))
        .cloned()
        .collect();
    gone.sort();
    let list = |what: &str, names: &[String]| {
        if names.is_empty() {
            return None;
        }
        let more = names.len().saturating_sub(10);
        let shown = names
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        Some(if more > 0 {
            format!("{what}: {shown} and {more} more.")
        } else {
            format!("{what}: {shown}.")
        })
    };
    let parts: Vec<String> = [
        list("New", &new),
        list("Changed", &changed),
        list("Gone", &gone),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// The lines that are new on a page (or, when there are none, those that went away).
fn page_news(before: &str, after: &str) -> Option<String> {
    let lines = |t: &str| -> Vec<String> {
        t.lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect()
    };
    let (old, new) = (lines(before), lines(after));
    let missing = |a: &[String], b: &[String]| -> Vec<String> {
        let b: std::collections::HashSet<&String> = b.iter().collect();
        let mut seen = std::collections::HashSet::new();
        a.iter()
            .filter(|l| !b.contains(*l) && seen.insert((*l).clone()))
            .take(12)
            .map(|l| l.chars().take(200).collect())
            .collect()
    };
    let added = missing(&new, &old);
    if !added.is_empty() {
        return Some(format!("New on the page:\n{}", added.join("\n")));
    }
    let gone = missing(&old, &new);
    (!gone.is_empty()).then(|| format!("No longer on the page:\n{}", gone.join("\n")))
}

fn seen_key(id: &str) -> String {
    format!("triggers.seen.{id}")
}

/// What a watcher saw this time.
struct Look {
    /// To recognise next time what was there.
    mark: String,
    /// The text behind `mark`, to tell what changed.
    seen: Option<String>,
    /// What happened, in words.
    news: Option<String>,
    note: String,
    /// It was for one time only.
    over: bool,
}

/// How long a watcher rests between two looks.
fn rest(kind: &str) -> u64 {
    match kind {
        "web_diff" => WEB_EVERY_SECS,
        "new_mail" => MAIL_EVERY_SECS,
        "before_meeting" => CALENDAR_EVERY_SECS,
        _ => 0,
    }
}

/// Looks once. `Ok(None)`: not now, ask again later. Blocking.
fn look(state: &AppState, tr: &EventTrigger, now: u64) -> Result<Option<Look>, String> {
    let quiet = |mark: String, note: String| Look {
        mark,
        seen: None,
        news: None,
        note,
        over: false,
    };
    let before = || {
        state
            .memory
            .lock()
            .ok()
            .and_then(|m| m.get_value(&seen_key(&tr.id)).ok().flatten())
    };
    match tr.kind.as_str() {
        "folder_watch" => {
            let home = crate::computer::home_dir()?;
            let dir = crate::computer::home_path(&tr.target, &home, Some(true))
                .map_err(|_| "This folder is gone or outside your home folder.".to_string())?;
            let Some(rows) = folder_rows(&dir, now)? else {
                return Ok(None);
            };
            let text = rows.join("\n");
            let mark = sha256_hex(text.as_bytes());
            let note = format!("{} item(s) in {}", rows.len(), dir.display());
            let mut out = quiet(mark, note);
            let same = tr.last_fingerprint.as_deref() == Some(out.mark.as_str());
            let known = before();
            if !same && tr.last_fingerprint.is_some() {
                out.news = match &known {
                    Some(old) => {
                        folder_news(old, &rows).map(|n| format!("{} · {n}", dir.display()))
                    }
                    // Watched since before the list was kept.
                    None => None,
                };
            }
            if !same || known.is_none() {
                out.seen = (text.len() <= MAX_LIST).then_some(text);
                if out.seen.is_none() && !same && tr.last_fingerprint.is_some() {
                    out.news = Some(format!("Something changed in {}.", dir.display()));
                }
            }
            Ok(Some(out))
        }
        "web_diff" => {
            let page = crate::context::fetch_website_text_sync(&tr.target)?;
            let text: String = page.text.chars().take(MAX_PAGE).collect();
            let mut out = quiet(sha256_hex(text.as_bytes()), page.label.clone());
            let same = tr.last_fingerprint.as_deref() == Some(out.mark.as_str());
            let known = before();
            if !same && tr.last_fingerprint.is_some() {
                out.news = known
                    .as_deref()
                    .and_then(|old| page_news(old, &text))
                    .map(|n| format!("{} ({})\n{n}", page.label, tr.target));
            }
            if !same || known.is_none() {
                out.seen = Some(text);
            }
            Ok(Some(out))
        }
        "new_mail" => {
            let last = tr.last_fingerprint.as_deref().and_then(|f| f.parse().ok());
            let (newest, mails) = crate::inbox::newer(state, last, &tr.target)?;
            let mut out = quiet(newest.to_string(), "Inbox checked".into());
            if !mails.is_empty() {
                out.news = Some(format!("New email:\n{}", mails.join("\n")));
            }
            Ok(Some(out))
        }
        "before_meeting" => {
            let clock = crate::background::Now::local();
            let minutes = tr.target.parse().unwrap_or(15);
            let cal = crate::calendars::read(state, "today")?;
            let mut told: Vec<String> = tr
                .last_fingerprint
                .as_deref()
                .unwrap_or("")
                .lines()
                .filter(|l| l.starts_with(&clock.day))
                .map(str::to_string)
                .collect();
            let mut news = Vec::new();
            for (title, at, left) in crate::briefing::upcoming(&cal.content, &clock, minutes) {
                let key = format!("{} {at} {title}", clock.day);
                if !told.contains(&key) {
                    told.push(key);
                    news.push(format!("“{title}” starts at {at}, in {left} minutes."));
                }
            }
            let mut out = quiet(told.join("\n"), "Calendar checked".into());
            if !news.is_empty() {
                out.news = Some(news.join("\n"));
            }
            Ok(Some(out))
        }
        "countdown" => {
            let at: u64 = tr
                .target
                .parse()
                .map_err(|_| "This time is not readable.")?;
            if now < at {
                return Ok(Some(quiet(
                    "waiting".into(),
                    format!("{} min remaining", (at - now).div_ceil(60)),
                )));
            }
            let mut out = quiet("fired".into(), "The time has come.".into());
            out.news = Some(out.note.clone());
            out.over = true;
            Ok(Some(out))
        }
        _ => Err("Unknown watcher.".into()),
    }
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
        "new_mail" => "email",
        "before_meeting" => "calendar",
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
    id: String,
    title: String,
    detail: String,
    /// What the user wants done when it happens.
    order: String,
    status: String,
}

/// Evaluates triggers using read-only probes outside locks, then returns events to record.
/// `all`: also those that still rest.
fn evaluate_once(state: &AppState, all: bool) -> Vec<FiredEvent> {
    let now = now_secs();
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
            let rested = tr
                .last_checked
                .map_or(true, |t| now.saturating_sub(t) >= rest(&tr.kind));
            if !(all || rested) {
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
                    id: tr.id.clone(),
                    order: String::new(),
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
                        id: tr.id.clone(),
                        order: String::new(),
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

    let looks: Vec<(String, Result<Option<Look>, String>)> = allowed_indices
        .into_iter()
        .map(|i| (list[i].id.clone(), look(state, &list[i], now)))
        .collect();

    let mut fired_events = blocked_events;
    if let Ok(mut mem) = state.memory.lock() {
        let mut latest = load_triggers(&mem);
        for (id, saw) in looks {
            // Deleted meanwhile.
            let Some(tr) = latest.iter_mut().find(|x| x.id == id) else {
                continue;
            };
            let saw = match saw {
                Ok(Some(l)) => l,
                Ok(None) => continue,
                Err(e) => {
                    tr.last_checked = Some(now);
                    // Said once, not at every look.
                    if tr.problem.as_deref() != Some(e.as_str()) {
                        tr.problem = Some(e.clone());
                        let title = format!("{} cannot look", tr.title);
                        record_timeline_in_mem(&mut mem, "trigger", &title, &e, "blocked", None);
                    }
                    continue;
                }
            };
            tr.problem = None;
            tr.last_checked = Some(now);
            tr.last_fingerprint = Some(saw.mark);
            if let Some(text) = saw.seen {
                let _ = mem.put(&seen_key(&id), &text);
            }
            let Some(news) = saw.news else {
                continue;
            };
            tr.last_triggered = Some(now);
            tr.fire_count = tr.fire_count.saturating_add(1);
            tr.enabled &= !saw.over;
            let (title, kind, order) =
                (tr.title.clone(), tr.kind.clone(), tr.action_prompt.clone());
            record_timeline_in_mem(
                &mut mem,
                "trigger",
                &format!("{title}: something happened"),
                &news,
                "done",
                None,
            );
            crate::spaces::add_stream_observation_in_mem(&mut mem, &title, &news, &kind);
            fired_events.push(FiredEvent {
                id,
                title,
                detail: news,
                order,
                status: "done".into(),
            });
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
    let fired = evaluate_once(&state, false);
    if !fired.is_empty() {
        act(app, &fired);
    }
}

/// Starts the work the user asked for, or just tells them.
fn act(app: &AppHandle, fired: &[FiredEvent]) {
    let state = app.state::<AppState>();
    for ev in fired {
        if ev.status != "done" {
            continue;
        }
        // With Background reasoning on, the result is the news; otherwise at least the event is.
        if !ev.order.is_empty()
            && crate::goals::event(app, &ev.id, &ev.title, &ev.order, &ev.detail)
        {
            continue;
        }
        {
            let _ = app
                .notification()
                .builder()
                .title(&ev.title)
                .body(&ev.detail)
                .show();
            crate::telegram::tell(app, &ev.title, &ev.detail);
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

/// Starts watching something. The first look, which only remembers how things are, follows within a
/// minute.
pub fn add(
    app: &AppHandle,
    title: &str,
    kind: &str,
    target: &str,
    order: &str,
) -> Result<EventTrigger, String> {
    let state = app.state::<AppState>();
    let stopped = state.permissions.lock().map_or(true, |p| p.is_stopped());
    if stopped {
        return Err("Emergency Stop is active. Resume permissions before adding triggers.".into());
    }
    let kind = normalize_trigger_kind(kind)?;
    let target = validate_trigger_target(kind, target)?;
    if kind == "new_mail" && crate::mail::reading_account(&state).is_none() {
        return Err(
            "Add your account in Settings › Email and turn on “Let Nexo read my inbox” first."
                .into(),
        );
    }
    let title: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(72)
        .collect();
    if title.is_empty() {
        return Err("Trigger title cannot be empty.".into());
    }
    let tr = EventTrigger {
        id: make_id("tr"),
        title: title.clone(),
        kind: kind.to_string(),
        target: target.clone(),
        action_prompt: order.trim().chars().take(1_000).collect(),
        enabled: true,
        paused: false,
        last_fingerprint: None,
        last_checked: None,
        last_triggered: None,
        fire_count: 0,
        problem: None,
    };
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_triggers(&mem);
        if list.len() >= MAX_TRIGGERS {
            return Err(format!("Maximum {MAX_TRIGGERS} triggers allowed."));
        }
        list.push(tr.clone());
        save_triggers(&mut mem, &list)?;
        record_timeline_in_mem(
            &mut mem,
            "trigger",
            &format!("Watching: {title}"),
            &target,
            "waiting",
            None,
        );
    }
    let _ = app.emit("triggers-changed", state_snapshot(&state));
    Ok(tr)
}

/// `TOOL: watch <email|folder|page|meeting> | <which> | <what to do then>` after the user's OK.
pub fn add_from_tool(app: &AppHandle, target: &str) -> Result<String, String> {
    let mut parts = target.splitn(3, '|').map(str::trim);
    let what = parts.next().unwrap_or("");
    let which = parts.next().unwrap_or("");
    let order = parts.next().unwrap_or("");
    let kind = normalize_trigger_kind(what)?;
    let title = match kind {
        "new_mail" if which.is_empty() || which.eq_ignore_ascii_case("any") => "New email".into(),
        "new_mail" => format!("Email {which}"),
        "folder_watch" => format!(
            "Folder {}",
            which
                .rsplit(['/', '\\'])
                .find(|p| !p.is_empty())
                .unwrap_or(which)
        ),
        "web_diff" => format!(
            "Page {}",
            which
                .split("://")
                .nth(1)
                .unwrap_or(which)
                .split('/')
                .next()
                .unwrap_or(which)
        ),
        "before_meeting" => "Before meetings".into(),
        _ => "Countdown".into(),
    };
    let tr = add(app, &title, kind, which, order)?;
    let off = !order.is_empty() && !crate::goals::switched_on(&app.state::<AppState>());
    Ok(format!(
        "Watching from now on: {}. It is in the Activity Center, where you can pause or remove it.{}",
        tr.title,
        if off {
            " Turn on Background reasoning in Privacy so I can do the task when it happens; until then I only tell you."
        } else {
            ""
        }
    ))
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
    add(&app, &title, &kind, &target, &action_prompt)?;
    Ok(state_snapshot(&state))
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
        let _ = mem.put(&seen_key(&id), "");
    }
    crate::goals::forget_watcher(&app, &id);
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
        let events = evaluate_once(&st, true);
        act(&handle, &events);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_tells_which_files_are_new_and_skips_unfinished_ones() {
        let dir = std::env::temp_dir().join(format!("nx-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..350 {
            std::fs::write(dir.join(format!("{i}.txt")), "x").unwrap();
        }
        let later = now_secs() + 60;
        let before = folder_rows(&dir, later).unwrap().unwrap().join("\n");
        for skipped in [".DS_Store", "film.mp4.crdownload", "~$letter.docx"] {
            std::fs::write(dir.join(skipped), "x").unwrap();
        }
        assert_eq!(
            folder_news(&before, &folder_rows(&dir, later).unwrap().unwrap()),
            None
        );
        std::fs::write(dir.join("invoice.pdf"), "new").unwrap();
        std::fs::write(dir.join("7.txt"), "longer").unwrap();
        std::fs::remove_file(dir.join("9.txt")).unwrap();
        assert_eq!(
            folder_rows(&dir, now_secs()).unwrap(),
            None,
            "still being written"
        );
        assert_eq!(
            folder_news(&before, &folder_rows(&dir, later).unwrap().unwrap()).as_deref(),
            Some("New: invoice.pdf. Changed: 7.txt. Gone: 9.txt.")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_tells_what_is_new_on_it() {
        let old = "Flat A 50,000\nFlat B  60,000\nCall us";
        assert_eq!(
            page_news(old, "Flat B 60,000\n\nFlat A 50,000\nCall us"),
            None
        );
        assert_eq!(
            page_news(old, "Flat A 45,000\nFlat B 60,000\nCall us").as_deref(),
            Some("New on the page:\nFlat A 45,000")
        );
        assert_eq!(
            page_news(old, "Flat A 50,000\nCall us").as_deref(),
            Some("No longer on the page:\nFlat B 60,000")
        );
    }

    #[test]
    fn email_and_meetings_take_loose_words() {
        let ok = |k: &str, t: &str| validate_trigger_target(k, t).unwrap();
        assert_eq!(ok("new_mail", ""), "any");
        assert_eq!(ok("new_mail", " Any "), "any");
        assert_eq!(
            ok("new_mail", "from ali@example.com\r\n"),
            "from ali@example.com"
        );
        assert_eq!(ok("before_meeting", "20 minutes"), "20");
        assert_eq!(ok("before_meeting", ""), "15");
        assert_eq!(normalize_trigger_kind("Email").unwrap(), "new_mail");
        assert_eq!(normalize_trigger_kind("meeting").unwrap(), "before_meeting");
        assert!(rest("web_diff") > rest("new_mail") && rest("folder_watch") == 0);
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
