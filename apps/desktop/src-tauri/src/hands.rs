//! Nexo's hands (M112): carries out checked steps quickly and shows what changed.
//!
//! - Several steps run in one go; each one is checked against the user's switches and rules
//!   right before it happens. Working on its own, Nexo stops in front of anything that sends,
//!   buys, deletes or signs in and leaves that step to the user.
//! - After the last step the app is looked at until it stops changing, so the next decision is
//!   made on what is really there, and "nothing changed" is noticed.
//! - The user stays in charge: moving the mouse pauses the work, Escape twice stops it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use nexonic_permissions::{Capability, ExecutionMode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::computer::{
    home_dir, open_now, parse_wait_ms, resolve_point, validate_workflow, WorkflowStep,
};
use crate::see::allowed;
use crate::sensors::ScreenUiSnapshot;
use crate::AppState;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStepResult {
    pub index: usize,
    pub kind: String,
    pub target: String,
    pub ok: bool,
    pub detail: String,
}

/// The app as it looks after the steps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct After {
    pub title: String,
    pub text: String,
    /// False when the steps made no visible difference.
    pub changed: bool,
    /// The app names few of its controls: a picture says more.
    pub sparse: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowReport {
    pub completed: usize,
    pub total: usize,
    pub stopped_on_error: bool,
    pub steps: Vec<WorkflowStepResult>,
    /// The step that waits for the user's OK (only when Nexo works on its own).
    pub needs_ok: Option<usize>,
    /// The user took the mouse: the remaining steps wait.
    pub paused: bool,
    pub after: Option<After>,
}

// ---------- who is in charge ----------

const IDLE: u8 = 0;
const WORKING: u8 = 1;
const PAUSED: u8 = 2;
const STOPPED: u8 = 3;

static MODE: AtomicU8 = AtomicU8::new(IDLE);
/// True while a step waits for the user's click: then the mouse belongs to them.
static ASKING: AtomicBool = AtomicBool::new(false);
/// Counts work sessions, so an old watcher ends when a new one starts.
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Whether Nexo is working in the user's apps right now.
pub fn at_work() -> bool {
    matches!(MODE.load(Ordering::Acquire), WORKING | PAUSED)
}

/// How far the pointer must travel to count as "the user takes over".
const TAKEOVER_PX: f64 = 60.0;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HandsEvent {
    /// "working" | "paused" | "stopping" | "stopped" | "idle"
    state: &'static str,
    reason: &'static str,
}

fn tell(app: &AppHandle, state: &'static str, reason: &'static str) {
    let _ = app.emit("hands", HandsEvent { state, reason });
}

/// Pointer movement since the last quiet moment; pure, so it is tested.
#[derive(Default)]
struct Takeover {
    from: Option<(f64, f64)>,
    still_since: Option<Duration>,
    last: Option<(f64, f64)>,
}

impl Takeover {
    /// True when the user clearly moved the mouse. `ignore` while Nexo itself moves it.
    fn moved(&mut self, now: Duration, at: (f64, f64), ignore: bool) -> bool {
        let away = |a: (f64, f64)| ((a.0 - at.0).powi(2) + (a.1 - at.1).powi(2)).sqrt();
        if ignore || self.from.is_none() {
            *self = Self {
                from: Some(at),
                still_since: Some(now),
                last: Some(at),
            };
            return false;
        }
        if self.last.map_or(0.0, away) < 1.0 {
            // A second without movement: small nudges do not add up over time.
            if self
                .still_since
                .is_some_and(|s| now.saturating_sub(s) > Duration::from_secs(1))
            {
                self.from = Some(at);
            }
        } else {
            self.still_since = Some(now);
        }
        self.last = Some(at);
        self.from.map_or(0.0, away) > TAKEOVER_PX
    }
}

fn watch_user(app: AppHandle, session: u64) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut t = Takeover::default();
        while SESSION.load(Ordering::Acquire) == session {
            std::thread::sleep(Duration::from_millis(50));
            let mode = MODE.load(Ordering::Acquire);
            if mode == IDLE || mode == STOPPED {
                break;
            }
            let Ok(p) = app.cursor_position() else {
                continue;
            };
            let ours =
                mode == PAUSED || ASKING.load(Ordering::Acquire) || crate::desk::moving_by_itself();
            if t.moved(start.elapsed(), (p.x, p.y), ours)
                && MODE
                    .compare_exchange(WORKING, PAUSED, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                tell(&app, "paused", "mouse");
            }
        }
    });
}

/// Escape was pressed anywhere: twice within a second stops the work.
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn escape(app: &AppHandle) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if !matches!(MODE.load(Ordering::Acquire), WORKING | PAUSED) {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(1100)) {
        *last = None;
        MODE.store(STOPPED, Ordering::Release);
        crate::ambient::escape_key(app, false);
        tell(app, "stopped", "escape");
        crate::pointer::note(app, "Stopped.", 2);
    } else {
        *last = Some(Instant::now());
        tell(app, "stopping", "escape");
        crate::pointer::note(app, "Press Esc again to stop.", 2);
    }
}

/// Nexo starts to work in the user's apps (`true`) or is done (`false`).
#[tauri::command]
pub fn hands_session(app: AppHandle, state: State<'_, AppState>, on: bool) -> Result<(), String> {
    if on {
        allowed(
            &state,
            Capability::ComputerAutomation,
            "Computer automation",
        )?;
        ASKING.store(false, Ordering::Release);
        MODE.store(WORKING, Ordering::Release);
        let session = SESSION.fetch_add(1, Ordering::AcqRel) + 1;
        crate::ambient::escape_key(&app, true);
        watch_user(app.clone(), session);
        tell(&app, "working", "start");
    } else if MODE.swap(IDLE, Ordering::AcqRel) != IDLE {
        SESSION.fetch_add(1, Ordering::AcqRel);
        crate::ambient::escape_key(&app, false);
        crate::pointer::rest(&app);
        tell(&app, "idle", "done");
    }
    Ok(())
}

/// Goes on after the user had the mouse, or tells that a step waits for their click.
#[tauri::command]
pub fn hands_hold(app: AppHandle, asking: bool, resume: bool) {
    ASKING.store(asking, Ordering::Release);
    if resume
        && MODE
            .compare_exchange(PAUSED, WORKING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        tell(&app, "working", "resume");
    }
}

// ---------- steps ----------

/// "keys" is how a key press is stored; the rules know it as "press".
fn rule_kind(kind: &str) -> &str {
    match kind {
        "keys" => "press",
        "double" | "right" => "click",
        k => k,
    }
}

/// Return can send a message, run a command or submit a form. In front of a search or address
/// field, with nothing like that on screen, it only looks something up.
fn return_only_searches(ui: &ScreenUiSnapshot) -> bool {
    const TALK: &[&str] = &[
        "slack",
        "teams",
        "whatsapp",
        "messages",
        "telegram",
        "discord",
        "signal",
        "messenger",
        "mail",
        "outlook",
        "gmail",
        "terminal",
        "console",
        "powershell",
        "command prompt",
        "iterm",
        "warp",
    ];
    const DOES: &[&str] = &[
        "send",
        "post",
        "publish",
        "submit",
        "reply",
        "comment",
        "pay",
        "buy",
        "order",
        "checkout",
        "subscribe",
        "password",
        "delete",
    ];
    let app = format!("{} {}", ui.app, ui.title).to_lowercase();
    let text = ui.summary.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let looks_up = ["search", "address and search", "url", "find"]
        .iter()
        .any(|w| text.contains(w));
    looks_up
        && !ui.truncated
        && !TALK.iter().any(|t| app.contains(t))
        && !DOES.iter().any(|d| words.contains(d))
}

/// Whether Nexo may do this step on its own: `Ok(true)` yes, `Ok(false)` only with the user's OK.
fn may_do_alone(app: &AppHandle, step: &WorkflowStep) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let rules = {
        let mem = state.memory.lock().map_err(|e| e.to_string())?;
        crate::rules::load_rules(&mem)
    };
    let kind = rule_kind(&step.kind);
    let v = {
        let mut perms = state.permissions.lock().map_err(|e| e.to_string())?;
        crate::rules::evaluate_preflight(
            &mut perms,
            &rules,
            ExecutionMode::Interactive,
            kind,
            &step.target,
            "",
        )
    };
    if v.verdict == "deny" {
        return Err(v.reason);
    }
    // The user's own "ask me" rule for this step.
    if v.verdict == "ask" && v.rule_id.is_some() {
        return Ok(false);
    }
    if !v.high_impact {
        return Ok(true);
    }
    let plain_return = kind == "press"
        && matches!(
            step.target.trim().to_lowercase().as_str(),
            "return" | "enter"
        );
    Ok(plain_return && crate::desk::ui(app).is_ok_and(|ui| return_only_searches(&ui)))
}

fn signature(ui: &ScreenUiSnapshot) -> u64 {
    let mut h = DefaultHasher::new();
    (&ui.app, &ui.title, &ui.summary).hash(&mut h);
    h.finish()
}

/// Looks until two looks are the same (the app has finished reacting), 1.6 seconds at most.
fn settled(app: &AppHandle, before: Option<u64>) -> Option<After> {
    let until = Instant::now() + Duration::from_millis(1600);
    std::thread::sleep(Duration::from_millis(90));
    let mut ui = crate::desk::ui(app).ok()?;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(110));
        let Ok(next) = crate::desk::ui(app) else {
            break;
        };
        let same = signature(&next) == signature(&ui);
        ui = next;
        if same {
            break;
        }
    }
    Some(After {
        changed: before != Some(signature(&ui)),
        sparse: ui.summary.lines().count() < 6,
        title: if ui.title.is_empty() {
            ui.app
        } else {
            format!("{} — {}", ui.app, ui.title)
        },
        text: ui.summary,
    })
}

/// After opening something: wait until its window is in front, so nothing is typed into the old one.
fn wait_for_front(app: &AppHandle, before: Option<&ScreenUiSnapshot>) {
    let old = before.map(|b| (b.app.clone(), b.title.clone()));
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(150));
        if let Ok(ui) = crate::desk::ui(app) {
            if old.as_ref() != Some(&(ui.app, ui.title)) {
                std::thread::sleep(Duration::from_millis(150));
                return;
            }
        }
    }
}

/// One step on the computer, with Nexo's pointer showing where. Blocking.
fn do_step(app: &AppHandle, step: &WorkflowStep) -> Result<String, String> {
    match step.kind.as_str() {
        "wait" => {
            let ms = parse_wait_ms(&step.target).unwrap_or(300);
            std::thread::sleep(Duration::from_millis(ms));
            Ok(format!("Paused {ms}ms"))
        }
        "type" | "keys" | "click" | "double" | "right" | "scroll" => {
            let (kind, value) = resolve_point(&step.kind, &step.target)?;
            // Nexo's own Escape must reach the app, not the stop key.
            let escape = kind == "keys" && value.to_lowercase().contains("esc");
            if escape {
                crate::ambient::escape_key(app, false);
            }
            let done = crate::desk::act(app, &kind, &value);
            if escape && MODE.load(Ordering::Acquire) != IDLE {
                crate::ambient::escape_key(app, true);
            }
            let done = done?;
            if let Some(p) = done.point {
                crate::pointer::touched(app, p, &kind);
            }
            Ok(done.did)
        }
        kind => open_now(kind, &step.target),
    }
}

/// A short line for the Action stream and the core.
fn describe(kind: &str, value: &str) -> String {
    let v: String = value.chars().take(60).collect();
    match kind {
        "type" => format!("Typed “{v}”"),
        "keys" => format!("Pressed {v}"),
        "click" => format!("Clicked {v}"),
        "double" => format!("Double-clicked {v}"),
        "right" => format!("Right-clicked {v}"),
        "scroll" => format!("Scrolled {v}"),
        _ => format!("Opened {v}"),
    }
}

fn run_steps(app: &AppHandle, steps: &[WorkflowStep], alone: bool, look: bool) -> WorkflowReport {
    let state = app.state::<AppState>();
    let mut out = WorkflowReport {
        total: steps.len(),
        ..Default::default()
    };
    let needs_front = |i: usize| {
        steps.get(i).is_some_and(|s| {
            matches!(
                s.kind.as_str(),
                "type" | "keys" | "click" | "double" | "right" | "scroll"
            )
        })
    };
    let first = (look || steps.len() > 1)
        .then(|| crate::desk::ui(app).ok())
        .flatten();
    let before = first.as_ref().map(signature);
    for (i, step) in steps.iter().enumerate() {
        match MODE.load(Ordering::Acquire) {
            PAUSED if alone => {
                out.paused = true;
                break;
            }
            STOPPED if alone => {
                out.stopped_on_error = true;
                break;
            }
            _ => {}
        }
        let checked = allowed(
            &state,
            Capability::ComputerAutomation,
            "Computer automation",
        )
        .and_then(|_| crate::rules::refuse_if_never(&state, &step.kind, &step.target))
        .and_then(|_| {
            if alone {
                may_do_alone(app, step)
            } else {
                Ok(true)
            }
        });
        if checked == Ok(false) {
            out.needs_ok = Some(i);
            break;
        }
        let done = checked.and_then(|_| do_step(app, step));
        let ok = done.is_ok();
        if ok {
            out.completed += 1;
            crate::cognition::pulse_later(app, "Action", describe(&step.kind, &step.target), true);
            if needs_front(i + 1) {
                if matches!(
                    step.kind.as_str(),
                    "app" | "url" | "file" | "folder" | "settings"
                ) {
                    wait_for_front(app, first.as_ref());
                } else {
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
        out.steps.push(WorkflowStepResult {
            index: i,
            kind: step.kind.clone(),
            target: step.target.clone(),
            ok,
            detail: done.unwrap_or_else(|e| e),
        });
        if !ok {
            out.stopped_on_error = true;
            break;
        }
    }
    if look && allowed(&state, Capability::Screen, "Screen").is_ok() {
        let opened = steps
            .last()
            .is_some_and(|s| matches!(s.kind.as_str(), "app" | "url" | "settings"));
        if opened && out.completed == out.total {
            wait_for_front(app, first.as_ref());
        }
        out.after = settled(app, before);
    }
    out
}

/// Runs up to 8 checked steps, one after another. `alone`: Nexo works by itself and stops in
/// front of anything that needs the user. `look`: also returns the app as it looks afterwards.
#[tauri::command]
pub async fn computer_workflow(
    app: AppHandle,
    state: State<'_, AppState>,
    steps: Vec<WorkflowStep>,
    alone: Option<bool>,
    look: Option<bool>,
) -> Result<WorkflowReport, String> {
    allowed(
        &state,
        Capability::ComputerAutomation,
        "Computer automation",
    )?;
    tauri::async_runtime::spawn_blocking(move || {
        let apps = if steps.iter().any(|s| s.kind == "app") {
            crate::apps::installed()
        } else {
            Vec::new()
        };
        let steps = validate_workflow(&steps, &home_dir()?, &apps)?;
        Ok(run_steps(
            &app,
            &steps,
            alone.unwrap_or(false),
            look.unwrap_or(false),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_clear_mouse_movement_pauses_and_a_nudge_does_not() {
        let mut t = Takeover::default();
        assert!(!t.moved(at(0), (100.0, 100.0), false));
        assert!(!t.moved(at(50), (120.0, 100.0), false), "a nudge");
        // Quiet for more than a second: the nudge is forgotten.
        for ms in (100..1400).step_by(50) {
            assert!(!t.moved(at(ms), (120.0, 100.0), false));
        }
        assert!(!t.moved(at(1450), (170.0, 100.0), false));
        assert!(t.moved(at(1500), (260.0, 100.0), false), "the user took it");
    }

    #[test]
    fn nexos_own_clicks_are_not_the_user() {
        let mut t = Takeover::default();
        assert!(!t.moved(at(0), (0.0, 0.0), false));
        assert!(!t.moved(at(50), (900.0, 700.0), true));
        assert!(
            !t.moved(at(100), (900.0, 700.0), false),
            "starts from there"
        );
    }

    fn screen(app: &str, summary: &str) -> ScreenUiSnapshot {
        ScreenUiSnapshot {
            app: app.into(),
            title: String::new(),
            element_count: 0,
            elements: vec![],
            summary: summary.into(),
            truncated: false,
        }
    }

    #[test]
    fn return_runs_alone_only_in_front_of_a_search() {
        assert!(return_only_searches(&screen(
            "Safari",
            "TextField: Search or enter website name\nButton: Back"
        )));
        assert!(!return_only_searches(&screen(
            "Slack",
            "TextField: Search\nTextArea: Message"
        )));
        assert!(!return_only_searches(&screen(
            "Safari",
            "TextField: Search\nButton: Place order"
        )));
        assert!(!return_only_searches(&screen(
            "Notes",
            "TextArea: Shopping"
        )));
        let mut cut = screen("Safari", "Search");
        cut.truncated = true;
        assert!(!return_only_searches(&cut), "not everything was read");
    }

    #[test]
    fn rules_see_the_words_people_use() {
        assert_eq!(rule_kind("keys"), "press");
        assert_eq!(rule_kind("double"), "click");
        assert_eq!(rule_kind("type"), "type");
        assert_eq!(describe("app", "Notes"), "Opened Notes");
    }
}
