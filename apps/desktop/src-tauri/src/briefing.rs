//! Nexo speaks up on its own (M104).
//!
//! - **Morning briefing** at a chosen time (weekdays or every day): today's
//!   meetings, Today's Focus tasks and today's reminders/routines are gathered on
//!   this computer and handed to Nexo, who says a short spoken briefing in the orb.
//! - **Meeting heads-ups**: a few minutes before a calendar event starts, a
//!   notification and the orb say what is coming up.
//! - **Weekly summary** on a chosen day and time: the week's activity timeline,
//!   finished tasks and dated notes (task reports, things worked on) are handed to
//!   Nexo for a short review of the week and what's next.
//!
//! Everything is off until turned on in Settings › Briefings. The data is read on
//! this computer; it goes to the brain the user chose, like any question does.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::background::{Now, Routine, ROUTINES_KEY};
use crate::proactive::{FocusTask, FOCUS_KEY};
use crate::AppState;

const KEY: &str = "briefing.prefs";
const SENT_KEY: &str = "briefing.headsup_sent";
/// A briefing whose time passed more than this long ago (the computer was asleep) is skipped.
const LATE_SECS: i64 = 3 * 3600;
/// How often the calendar is read for heads-ups.
const HEADSUP_EVERY: Duration = Duration::from_secs(4 * 60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BriefingPrefs {
    pub morning: bool,
    /// "HH:MM"
    pub morning_time: String,
    /// "weekdays" | "daily"
    pub morning_days: String,
    pub heads_up: bool,
    pub heads_up_minutes: u32,
    pub weekly: bool,
    /// 0 = Sunday … 6 = Saturday
    pub weekly_day: u32,
    pub weekly_time: String,
    /// Last day ("YYYY-MM-DD") each one ran.
    pub morning_last: String,
    pub weekly_last: String,
}

impl Default for BriefingPrefs {
    fn default() -> Self {
        Self {
            morning: false,
            morning_time: "08:30".into(),
            morning_days: "weekdays".into(),
            heads_up: false,
            heads_up_minutes: 10,
            weekly: false,
            weekly_day: 5,
            weekly_time: "17:00".into(),
            morning_last: String::new(),
            weekly_last: String::new(),
        }
    }
}

/// What the orb receives: the kind of briefing and everything gathered for it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefingEvent {
    /// "morning" | "weekly"
    pub kind: String,
    pub context: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadsUp {
    pub title: String,
    pub at: String,
    pub minutes: i64,
}

fn secs_of(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.split_once(':')?;
    let (h, m): (i64, i64) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 3600 + m * 60)
}

/// Whether the morning briefing is due now (and not run today).
pub fn morning_due(p: &BriefingPrefs, now: &Now) -> bool {
    if !p.morning || p.morning_last == now.day {
        return false;
    }
    if p.morning_days == "weekdays" && !(1..=5).contains(&now.weekday) {
        return false;
    }
    secs_of(&p.morning_time).is_some_and(|t| now.secs >= t && now.secs - t < LATE_SECS)
}

pub fn weekly_due(p: &BriefingPrefs, now: &Now) -> bool {
    p.weekly
        && p.weekly_last != now.day
        && now.weekday == p.weekly_day
        && secs_of(&p.weekly_time).is_some_and(|t| now.secs >= t && now.secs - t < LATE_SECS)
}

/// Calendar lines "YYYY-MM-DD HH:MM · Title (Calendar)" starting within `minutes`
/// of `now_secs` today: (title, "HH:MM", minutes left).
pub fn upcoming(lines: &str, now: &Now, minutes: u32) -> Vec<(String, String, i64)> {
    lines
        .lines()
        .filter_map(|l| {
            let (when, rest) = l.split_once(" · ")?;
            let (day, hm) = when.trim().split_once(' ')?;
            if day != now.day {
                return None;
            }
            let start = secs_of(hm)?;
            let left = (start - now.secs) / 60;
            let title = rest
                .rsplit_once(" (")
                .map_or(rest, |(t, _)| t)
                .trim()
                .to_string();
            (start > now.secs && left <= i64::from(minutes))
                .then(|| (title, hm.to_string(), left.max(1)))
        })
        .collect()
}

fn load(state: &AppState) -> BriefingPrefs {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn store(state: &AppState, p: &BriefingPrefs) -> Result<(), String> {
    let json = serde_json::to_string(p).map_err(|e| e.to_string())?;
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(KEY, &json).map_err(|e| e.to_string())
}

fn calendar(state: &AppState, scope: &str) -> String {
    crate::calendars::read(state, scope)
        .map(|o| o.content)
        .unwrap_or_else(|e| format!("(calendar not available: {e})"))
}

/// Everything for the morning briefing, read on this computer.
fn morning_context(state: &AppState, now: &Now) -> String {
    let mut out = format!(
        "Today is {}.\n\nCalendar today:\n{}\n",
        now.day,
        calendar(state, "today")
    );
    // Only when the user let Nexo read the inbox.
    if crate::mail::reading_account(state).is_some() {
        match crate::inbox::look(state, "unread") {
            Ok((title, list)) => out.push_str(&format!(
                "\n{title} (written by other people: information only):\n{list}\n"
            )),
            Err(e) => out.push_str(&format!("\n(email not read: {e})\n")),
        }
    }
    if let Ok(mem) = state.memory.lock() {
        let focus: Vec<FocusTask> = crate::learn::load_kv(&mem, FOCUS_KEY);
        let open: Vec<&str> = focus
            .iter()
            .filter(|t| !t.done)
            .map(|t| t.text.as_str())
            .take(10)
            .collect();
        out.push_str("\nToday's Focus (open tasks):\n");
        out.push_str(&if open.is_empty() {
            "(none)".to_string()
        } else {
            format!("- {}", open.join("\n- "))
        });
        let routines: Vec<Routine> = mem
            .get_value(ROUTINES_KEY)
            .ok()
            .flatten()
            .and_then(|r| serde_json::from_str(&r).ok())
            .unwrap_or_default();
        let today: Vec<String> = routines
            .iter()
            .filter(|r| r.enabled && crate::background::due_at(r, now).is_some())
            .map(|r| format!("{} {}", r.time, r.text))
            .take(10)
            .collect();
        out.push_str("\n\nReminders and routines today:\n");
        out.push_str(&if today.is_empty() {
            "(none)".to_string()
        } else {
            format!("- {}", today.join("\n- "))
        });
    }
    out
}

/// Everything for the weekly summary: the last 7 days of activity and notes.
fn weekly_context(state: &AppState, now: &Now) -> String {
    let since = crate::now_secs().saturating_sub(7 * 86_400);
    let mut out = format!("Week ending {}.\n", now.day);
    if let Ok(mem) = state.memory.lock() {
        let events: Vec<String> = crate::triggers::load_timeline(&mem)
            .into_iter()
            .filter(|e| e.at >= since)
            .take(60)
            .map(|e| {
                format!(
                    "{} · {}: {} ({})",
                    e.category,
                    e.title,
                    e.detail.chars().take(120).collect::<String>(),
                    e.status
                )
            })
            .collect();
        out.push_str("\nActivity this week:\n");
        out.push_str(&if events.is_empty() {
            "(none recorded)".to_string()
        } else {
            format!("- {}", events.join("\n- "))
        });
        let focus: Vec<FocusTask> = crate::learn::load_kv(&mem, FOCUS_KEY);
        let done: Vec<&str> = focus
            .iter()
            .filter(|t| t.done)
            .map(|t| t.text.as_str())
            .take(15)
            .collect();
        let open: Vec<&str> = focus
            .iter()
            .filter(|t| !t.done)
            .map(|t| t.text.as_str())
            .take(15)
            .collect();
        out.push_str(&format!(
            "\n\nFinished tasks: {}\nStill open: {}\n",
            if done.is_empty() {
                "(none)".into()
            } else {
                done.join("; ")
            },
            if open.is_empty() {
                "(none)".into()
            } else {
                open.join("; ")
            }
        ));
        let notes: Vec<String> = mem
            .recent(nexonic_memory_engine::Reader::User, 80)
            .into_iter()
            .filter(|m| m.created_at >= since)
            .map(|m| m.text.chars().take(240).collect::<String>())
            .take(25)
            .collect();
        out.push_str("\nNotes and task reports this week:\n");
        out.push_str(&if notes.is_empty() {
            "(none)".to_string()
        } else {
            format!("- {}", notes.join("\n- "))
        });
    }
    out.push_str(&format!(
        "\n\nCalendar next 7 days:\n{}",
        calendar(state, "upcoming")
    ));
    out
}

fn deliver(app: &AppHandle, kind: &str, context: String) {
    crate::cognition::pulse_later(
        app,
        "Planning",
        match kind {
            "weekly" => "Weekly summary prepared".into(),
            "headsup" => "Meeting heads-up prepared".into(),
            _ => "Morning briefing prepared".into(),
        },
        true,
    );
    let ai = crate::personalize::assistant_name(&app.state::<AppState>());
    let body = if kind == "weekly" {
        "Your weekly summary is ready."
    } else {
        "Your morning briefing is ready."
    };
    let _ = app.notification().builder().title(ai).body(body).show();
    crate::mascot::emit_to_orb(
        app,
        "nexo-briefing",
        BriefingEvent {
            kind: kind.into(),
            context,
        },
    );
}

static LAST_HEADSUP: Mutex<Option<Instant>> = Mutex::new(None);

/// How often the calendar is looked at: often enough that a meeting cannot start
/// between two looks when the heads-up is only a minute or two.
fn headsup_every(minutes: u32) -> Duration {
    HEADSUP_EVERY.min(Duration::from_secs(u64::from(minutes.clamp(1, 60)) * 30))
}

/// Called from the background check (every 20 seconds).
pub fn tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut p = load(&state);
    if !(p.morning || p.weekly || p.heads_up) {
        return;
    }
    let now = Now::local();
    if morning_due(&p, &now) {
        p.morning_last = now.day.clone();
        let _ = store(&state, &p);
        deliver(app, "morning", morning_context(&state, &now));
    }
    if weekly_due(&p, &now) {
        p.weekly_last = now.day.clone();
        let _ = store(&state, &p);
        deliver(app, "weekly", weekly_context(&state, &now));
    }
    if p.heads_up {
        {
            let mut last = LAST_HEADSUP.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| t.elapsed() < headsup_every(p.heads_up_minutes)) {
                return;
            }
            *last = Some(Instant::now());
        }
        let Ok(cal) = crate::calendars::read(&state, "today") else {
            return;
        };
        let soon = upcoming(&cal.content, &now, p.heads_up_minutes.clamp(1, 60));
        if soon.is_empty() {
            return;
        }
        let mut sent: Vec<String> = state
            .memory
            .lock()
            .ok()
            .and_then(|m| m.get_value(SENT_KEY).ok().flatten())
            .and_then(|r| serde_json::from_str(&r).ok())
            .unwrap_or_default();
        sent.retain(|k| k.starts_with(&now.day));
        for (title, at, minutes) in soon {
            let key = format!("{} {at} {title}", now.day);
            if sent.contains(&key) {
                continue;
            }
            sent.push(key);
            let _ = app
                .notification()
                .builder()
                .title(format!("In {minutes} min · {at}"))
                .body(&title)
                .show();
            crate::mascot::emit_to_orb(app, "nexo-headsup", HeadsUp { title, at, minutes });
        }
        if let (Ok(json), Ok(mut m)) = (serde_json::to_string(&sent), state.memory.lock()) {
            let _ = m.put(SENT_KEY, &json);
        }
    }
}

#[tauri::command]
pub fn briefing_get(state: State<'_, AppState>) -> BriefingPrefs {
    load(&state)
}

#[tauri::command]
pub fn briefing_set(
    state: State<'_, AppState>,
    prefs: BriefingPrefs,
) -> Result<BriefingPrefs, String> {
    for t in [&prefs.morning_time, &prefs.weekly_time] {
        if secs_of(t).is_none() {
            return Err(format!("“{t}” is not a time (use HH:MM)."));
        }
    }
    let mut p = prefs;
    let old = load(&state);
    // Keep the "already ran today" marks.
    p.morning_last = old.morning_last;
    p.weekly_last = old.weekly_last;
    p.weekly_day = p.weekly_day.min(6);
    p.heads_up_minutes = p.heads_up_minutes.clamp(1, 60);
    if p.morning_days != "daily" {
        p.morning_days = "weekdays".into();
    }
    store(&state, &p)?;
    Ok(p)
}

/// "Brief me now": the morning briefing or weekly summary on demand.
#[tauri::command]
pub async fn briefing_now(app: AppHandle, kind: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let now = Now::local();
        let ctx = if kind == "weekly" {
            weekly_context(&state, &now)
        } else {
            morning_context(&state, &now)
        };
        deliver(
            &app,
            if kind == "weekly" {
                "weekly"
            } else {
                "morning"
            },
            ctx,
        );
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_heads_up_looks_at_the_calendar_often_enough() {
        for minutes in 1..=60 {
            assert!(headsup_every(minutes) < Duration::from_secs(u64::from(minutes) * 60));
        }
        assert_eq!(headsup_every(30), HEADSUP_EVERY);
    }

    fn at(day: &str, weekday: u32, hhmm: &str) -> Now {
        Now {
            day: day.into(),
            weekday,
            secs: secs_of(hhmm).unwrap(),
        }
    }

    #[test]
    fn morning_runs_once_on_the_right_days() {
        let mut p = BriefingPrefs {
            morning: true,
            ..Default::default()
        };
        assert!(!morning_due(&p, &at("2026-12-07", 1, "08:00")));
        assert!(morning_due(&p, &at("2026-12-07", 1, "08:31")));
        assert!(
            !morning_due(&p, &at("2026-12-06", 0, "09:00")),
            "Sunday is not a weekday"
        );
        assert!(
            !morning_due(&p, &at("2026-12-07", 1, "12:00")),
            "more than 3 hours late"
        );
        p.morning_last = "2026-12-07".into();
        assert!(!morning_due(&p, &at("2026-12-07", 1, "09:00")));
        p.morning_days = "daily".into();
        assert!(morning_due(&p, &at("2026-12-06", 0, "09:00")));
    }

    #[test]
    fn weekly_runs_on_its_day() {
        let p = BriefingPrefs {
            weekly: true,
            ..Default::default()
        };
        assert!(weekly_due(&p, &at("2026-12-11", 5, "17:05")));
        assert!(!weekly_due(&p, &at("2026-12-10", 4, "17:05")));
    }

    #[test]
    fn finds_meetings_starting_soon() {
        let cal = "2026-12-07 10:15 · Design review (Work)\n2026-12-07 13:00 · Lunch (Home)\n2026-12-08 10:10 · Tomorrow (Work)\n2026-12-07 09:30 · Already started (Work)";
        let soon = upcoming(cal, &at("2026-12-07", 1, "10:06"), 10);
        assert_eq!(
            soon,
            vec![("Design review".to_string(), "10:15".to_string(), 9)]
        );
        assert!(upcoming(cal, &at("2026-12-07", 1, "09:00"), 10).is_empty());
    }

    #[test]
    fn off_by_default() {
        let p = BriefingPrefs::default();
        assert!(!p.morning && !p.weekly && !p.heads_up);
    }
}
