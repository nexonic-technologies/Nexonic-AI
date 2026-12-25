//! Ideas (M119): a few times a day Nexo looks around by itself, at the inbox, the calendar, files
//! and the web, for something it could do for the user, and offers it with a "Do it" button.
//!
//! Off until the user turns it on, because what it reads goes to the brain they chose. It only
//! looks: whatever would change or send something is not even proposed here, but part of the task
//! that starts when the user says yes.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::background::{Now, Routine, ROUTINES_KEY};
use crate::learn::{load_kv, store_kv, strip_tag, Learned, LEARNED_KEY};
use crate::proactive::{
    merge_advice, FocusTask, ProactiveAdvice, ADVICE_KEY, DISMISSED_KEY, FOCUS_KEY,
};
use crate::{now_secs, AppState};

const ON_KEY: &str = "ideas.on";
const LAST_KEY: &str = "ideas.last";
const EVERY_SECS: u64 = 3 * 3600;
/// Not at night: 8:00 to 21:00.
const DAY: std::ops::Range<i64> = 8 * 3600..21 * 3600;
const ROUNDS: usize = 4;
const MOST: usize = 2;

static BUSY: AtomicBool = AtomicBool::new(false);
struct Busy;
impl Busy {
    fn take() -> Option<Self> {
        BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Busy)
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn on(state: &AppState) -> bool {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(ON_KEY).ok().flatten())
        .as_deref()
        == Some("true")
}

/// The lines `IDEA | title | why | what to do` of a reply.
fn read(reply: &str, now: u64) -> Vec<ProactiveAdvice> {
    crate::agent::without_thoughts(reply)
        .lines()
        .filter_map(|l| {
            let l = l.trim_start_matches(['-', '*', '•', '>', ' ']);
            let mut p = strip_tag(l, "IDEA")?
                .trim_start_matches(['*', ' ', '|', ':'])
                .splitn(3, '|')
                .map(|x| x.split_whitespace().collect::<Vec<_>>().join(" "));
            let (title, body, task) = (p.next()?, p.next()?, p.next()?);
            let long = |s: &str, n: usize| s.chars().count() >= n;
            (long(&title, 3) && long(&body, 8) && long(&task, 8)).then_some((title, body, task))
        })
        .take(MOST)
        .enumerate()
        .map(|(n, (title, body, task))| ProactiveAdvice {
            id: format!("idea{now}{n}"),
            agent: "Nexo".into(),
            kind: "idea".into(),
            title: title.chars().take(70).collect(),
            body: body.chars().take(300).collect(),
            created_at: now,
            seen: false,
            task: Some(task.chars().take(600).collect()),
        })
        .collect()
}

fn list(title: &str, items: Vec<String>) -> String {
    if items.is_empty() {
        return String::new();
    }
    format!("{title}:\n- {}\n", items.join("\n- "))
}

/// What Nexo is told: what it knows about the user's day, and how to look around.
fn request(state: &AppState, goals: Vec<String>) -> Result<String, String> {
    let mem = state.memory.lock().map_err(|e| e.to_string())?;
    let focus: Vec<FocusTask> = load_kv(&mem, FOCUS_KEY);
    let routines: Vec<Routine> = load_kv(&mem, ROUTINES_KEY);
    let learned: Vec<Learned> = load_kv(&mem, LEARNED_KEY);
    let earlier: Vec<ProactiveAdvice> = load_kv(&mem, ADVICE_KEY);
    let mut skip: Vec<String> = earlier.into_iter().map(|a| a.title).collect();
    skip.extend(load_kv::<Vec<String>>(&mem, DISMISSED_KEY));
    let extra = skip.len().saturating_sub(20);
    skip.drain(..extra);
    Ok(format!(
        "The user is not at the computer. Look around for something useful you could do for them today.\n{}{}{}{}{}\n\
         First look things up with TOOL: lines, only where it helps: their unread email, their calendar, their files, the web. You get the results back. Only look; do not send, write or change anything now.\n\
         Then offer at most {MOST} things, each in one line, exactly like this:\n\
         IDEA | <short title> | <why now, with the names, dates and numbers you found> | <the task, as the user would say it to you>\n\
         Good ideas save them work or keep them from missing something: an email that needs an answer today, a clash in the calendar, papers for the next meeting. \
         General advice and wellness tips are not ideas. When there is nothing, write only: NONE",
        list(
            "Their open tasks",
            focus.into_iter().filter(|f| !f.done).map(|f| f.text).take(8).collect()
        ),
        list(
            "Their reminders and planned tasks",
            routines
                .into_iter()
                .filter(|r| r.enabled)
                .map(|r| format!("{} {}", r.time, r.text))
                .take(8)
                .collect()
        ),
        list("Goals you already work on", goals),
        list(
            "What you know about them",
            learned.into_iter().rev().map(|l| l.text).take(8).collect()
        ),
        list("Offered before, do not repeat", skip),
    ))
}

/// Looks around once; the new ideas are saved and told. Blocking.
pub fn look_around(app: &AppHandle) -> Result<usize, String> {
    let _busy = Busy::take().ok_or("Nexo is already looking around.")?;
    let state = app.state::<AppState>();
    if !crate::goals::switched_on(&state) {
        return Err("Turn on Background reasoning first.".into());
    }
    if let Ok(mut m) = state.memory.lock() {
        // Noted first, so that a failing brain is not asked again right away.
        let _ = m.put(LAST_KEY, &now_secs().to_string());
    }
    let goals = crate::goals::goals_state(app.clone())
        .goals
        .into_iter()
        .filter(|g| g.state != "done")
        .map(|g| g.title)
        .collect();
    let task = request(&state, goals)?;
    let work = crate::agent::Work {
        task: &task,
        // Nothing in it is an address the user gave: unknown ones stay closed.
        given: "",
        led: true,
        report: false,
    };
    let out = crate::agent::work(app, work, ROUNDS, &mut |_| {})?;
    let found = read(&out.reply, now_secs());
    let new: Vec<ProactiveAdvice> = {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut items: Vec<ProactiveAdvice> = load_kv(&mem, ADVICE_KEY);
        let dismissed: Vec<String> = load_kv(&mem, DISMISSED_KEY);
        let new = found
            .into_iter()
            .filter_map(|a| merge_advice(&mut items, a, &dismissed))
            .collect();
        store_kv(&mut mem, ADVICE_KEY, &items)?;
        crate::triggers::record_timeline_in_mem(
            &mut mem,
            "proactive",
            "Looked around for ideas",
            &if out.steps.is_empty() {
                "Nothing to look up".to_string()
            } else {
                out.steps.join(" · ")
            },
            "done",
            None,
        );
        new
    };
    for a in &new {
        let _ = app
            .notification()
            .builder()
            .title(format!("Idea: {}", a.title))
            .body(&a.body)
            .show();
        let _ = app.emit("proactive-advice", a);
        crate::telegram::idea(app, a);
    }
    let _ = app.emit("proactive-changed", ());
    Ok(new.len())
}

/// Called from the background check.
pub fn tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !on(&state)
        || !DAY.contains(&Now::local().secs)
        || !crate::goals::switched_on(&state)
        || !crate::brain::quiet_for(180)
        || crate::hands::at_work()
    {
        return;
    }
    let last = state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(LAST_KEY).ok().flatten())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if now_secs().saturating_sub(last) < EVERY_SECS || BUSY.load(Ordering::Acquire) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = look_around(&app) {
            if let Ok(mut mem) = app.state::<AppState>().memory.lock() {
                crate::triggers::record_timeline_in_mem(
                    &mut mem,
                    "proactive",
                    "Could not look around for ideas",
                    &e,
                    "blocked",
                    None,
                );
            }
        }
    });
}

/// The task of an idea the user said yes to; the idea leaves the list.
pub fn take(app: &AppHandle, id: &str) -> Option<String> {
    let state = app.state::<AppState>();
    let mut mem = state.memory.lock().ok()?;
    let mut items: Vec<ProactiveAdvice> = load_kv(&mem, ADVICE_KEY);
    let i = items.iter().position(|a| a.id == id && a.task.is_some())?;
    let a = items.remove(i);
    store_kv(&mut mem, ADVICE_KEY, &items).ok()?;
    // Not offered a second time.
    let mut gone: Vec<String> = load_kv(&mem, DISMISSED_KEY);
    gone.push(crate::learn::norm_words(&a.title));
    let extra = gone.len().saturating_sub(40);
    gone.drain(..extra);
    let _ = store_kv(&mut mem, DISMISSED_KEY, &gone);
    drop(mem);
    let _ = app.emit("proactive-changed", ());
    a.task
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeasState {
    on: bool,
    looking: bool,
}

#[tauri::command]
pub fn ideas_state(state: State<'_, AppState>) -> IdeasState {
    IdeasState {
        on: on(&state),
        looking: BUSY.load(Ordering::Acquire),
    }
}

#[tauri::command]
pub fn ideas_set(state: State<'_, AppState>, on: bool) -> Result<IdeasState, String> {
    switch(&state, on)?;
    Ok(ideas_state(state))
}

pub fn switch(state: &AppState, on: bool) -> Result<(), String> {
    state
        .memory
        .lock()
        .map_err(|e| e.to_string())?
        .put(ON_KEY, if on { "true" } else { "false" })
        .map_err(|e| e.to_string())
}

/// "Look now": how many new ideas there are.
#[tauri::command]
pub async fn ideas_look(app: AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || look_around(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn ideas_take(app: AppHandle, id: String) -> Result<String, String> {
    take(&app, &id).ok_or_else(|| "This idea is gone.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideas_are_read_and_everything_else_is_left_out() {
        let found = read(
            "<think>IDEA | a thought | should not count | do nothing at all</think>\nI looked.\n\
             **IDEA** | Answer Ali | He asked on Monday for the rent receipt | Write Ali an answer with the receipt | and attach it\n\
             IDEA | Hi | no | x\n\
             - IDEA | Move the dentist | It clashes with the call at 15:00 | Find another time for the dentist\n\
             IDEA | A third one | There may be at most two of them | Do a third thing",
            7,
        );
        let titles: Vec<&str> = found.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["Answer Ali", "Move the dentist"]);
        assert_eq!(
            found[0].task.as_deref(),
            Some("Write Ali an answer with the receipt | and attach it")
        );
        assert_ne!(found[0].id, found[1].id);
        assert!(read("NONE", 7).is_empty());
    }
}
