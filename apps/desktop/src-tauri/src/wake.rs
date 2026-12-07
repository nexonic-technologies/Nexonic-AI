//! Wake word (M98): say "Hey Nexo" (or "Wake up Nexo", "OK Nexo", …) and Nexo
//! answers, even while Nexonic AI is minimised.
//!
//! Off by default. When the user turns it on, the bundled on-device listening
//! helper (`nexonic-listen`, Apple's Speech framework with on-device recognition
//! only) runs in a loop and its text is checked for the wake phrase. Nothing is
//! stored or sent anywhere: text that is not a wake phrase is dropped at once.
//! It needs Microphone allowed in the app's own permissions, stops on the
//! emergency stop, and pauses while a normal voice session uses the microphone.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::listen::{parse_event, ListenEvent};
use crate::AppState;

const KEY: &str = "wake.prefs";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WakePrefs {
    pub enabled: bool,
    pub locale: String,
}

impl Default for WakePrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            locale: "en_US".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeStatus {
    pub enabled: bool,
    pub locale: String,
    /// Listening for the wake phrase right now.
    pub active: bool,
    /// The wake word can run on this device.
    pub available: bool,
    /// Why it can't run (or isn't running), in words for the user.
    pub reason: Option<String>,
}

/// The phrase that followed the wake word, sent to the interface.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeHeard {
    /// What the user said after the wake phrase in the same breath (may be empty).
    pub rest: String,
}

#[derive(Default)]
struct Inner {
    /// The loop thread is running.
    running: bool,
    /// A normal voice session has the microphone.
    paused: bool,
    /// When a wake was heard: wait for the conversation before listening again.
    hold_until: Option<Instant>,
    child: Option<Child>,
    last_error: Option<String>,
}

#[derive(Default, Clone)]
pub struct WakeState {
    inner: Arc<Mutex<Inner>>,
}

impl WakeState {
    fn kill_child(&self) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(mut c) = g.child.take() {
                if let Some(stdin) = c.stdin.as_mut() {
                    let _ = writeln!(stdin, "cancel");
                }
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

const WAKE_WORDS: [&str; 9] = [
    "nexo", "nexa", "nexus", "nexxo", "nikso", "nekso", "next oh", "nex oh", "necks oh",
];
const LEADS: [&str; 7] = ["hey", "hi", "hello", "ok", "okay", "yo", "wake up"];

/// Finds the wake phrase in recognised text and returns what followed it, or
/// `None`. Accepts "hey/hi/ok/okay/hello/yo Nexo", "wake up Nexo" and "Nexo wake
/// up", including the usual mis-hearings of "Nexo". A bare "Nexo" in the middle
/// of a sentence does not count.
pub fn detect(text: &str) -> Option<String> {
    let norm: String = text
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let norm = format!(
        " {} ",
        norm.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    let mut best: Option<usize> = None; // end index of the last wake phrase
    for w in WAKE_WORDS {
        for lead in LEADS {
            for phrase in [format!(" {lead} {w} "), format!(" {w} wake up ")] {
                let mut from = 0;
                while let Some(i) = norm[from..].find(&phrase) {
                    let end = from + i + phrase.len() - 1;
                    if best.map_or(true, |b| end > b) {
                        best = Some(end);
                    }
                    from += i + 1;
                }
            }
        }
    }
    let end = best?;
    Some(norm[end..].trim().to_string())
}

fn load(state: &AppState) -> WakePrefs {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn mic_ok(state: &AppState) -> Result<(), String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    match p.check(&Actor::User, Capability::Microphone, None) {
        Decision::Allowed => Ok(()),
        Decision::Denied(_) if p.is_stopped() => Err("Emergency stop is on.".into()),
        Decision::Denied(_) => {
            Err("Microphone is off. Turn it on in Awareness & System to use “Hey Nexo”.".into())
        }
    }
}

fn availability(app: &AppHandle) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err(
            "“Hey Nexo” runs on macOS for now (on-device speech). Windows and Android come next."
                .into(),
        );
    }
    crate::listen::helper(app)
        .map(|_| ())
        .ok_or_else(|| "Listening is not included in this build (development build).".into())
}

/// Starts the wake loop if the user turned it on (called at launch and on change).
pub fn ensure_running(app: &AppHandle) {
    let wake = app.state::<WakeState>().inner().clone();
    {
        let Ok(mut g) = wake.inner.lock() else { return };
        if g.running {
            return;
        }
        let prefs = load(&app.state::<AppState>());
        if !prefs.enabled || availability(app).is_err() {
            return;
        }
        g.running = true;
    }
    let app = app.clone();
    std::thread::spawn(move || run_loop(app, wake));
}

fn run_loop(app: AppHandle, wake: WakeState) {
    let mut failures = 0u32;
    loop {
        let prefs = load(&app.state::<AppState>());
        if !prefs.enabled {
            break;
        }
        let (paused, held) = match wake.inner.lock() {
            Ok(g) => (g.paused, g.hold_until.is_some_and(|t| Instant::now() < t)),
            Err(_) => break,
        };
        if paused || held || mic_ok(&app.state::<AppState>()).is_err() {
            std::thread::sleep(Duration::from_millis(700));
            continue;
        }
        let Some(helper) = crate::listen::helper(&app) else {
            break;
        };
        let spawned = Command::new(helper)
            .args(["listen", &prefs.locale])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            failures += 1;
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let Some(stdout) = child.stdout.take() else {
            continue;
        };
        if let Ok(mut g) = wake.inner.lock() {
            g.child = Some(child);
        }
        let (tx, rx) = mpsc::channel::<ListenEvent>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(ev) = parse_event(&line) {
                    if tx.send(ev).is_err() {
                        break;
                    }
                }
            }
        });

        let mut heard: Option<(String, Instant, Instant)> = None; // rest, first heard, last change
        let mut errored = false;
        loop {
            let timeout = if heard.is_some() {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(2)
            };
            match rx.recv_timeout(timeout) {
                Ok(ListenEvent::Partial { text }) | Ok(ListenEvent::Final { text }) => {
                    if let Some(rest) = detect(&text) {
                        let now = Instant::now();
                        match heard.as_mut() {
                            Some(h) if h.0 != rest => {
                                h.0 = rest;
                                h.2 = now;
                            }
                            Some(_) => {}
                            None => heard = Some((rest, now, now)),
                        }
                    }
                }
                Ok(ListenEvent::Error { message, .. }) => {
                    errored = true;
                    if let Ok(mut g) = wake.inner.lock() {
                        g.last_error = Some(message);
                    }
                    break;
                }
                Ok(ListenEvent::End) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            // Stop listening when told to (turned off, paused, emergency stop).
            let stop = !load(&app.state::<AppState>()).enabled
                || wake.inner.lock().map(|g| g.paused).unwrap_or(true)
                || mic_ok(&app.state::<AppState>()).is_err();
            if stop {
                break;
            }
            // After the wake phrase, give the user a moment to finish the sentence.
            if let Some((_, first, last)) = &heard {
                if last.elapsed() > Duration::from_millis(1300)
                    || first.elapsed() > Duration::from_secs(7)
                {
                    break;
                }
            }
        }
        wake.kill_child();

        if let Some((rest, _, _)) = heard {
            failures = 0;
            if let Ok(mut g) = wake.inner.lock() {
                g.hold_until = Some(Instant::now() + Duration::from_secs(25));
            }
            let target = crate::mascot::show_for_wake(&app);
            crate::cognition::pulse_later(&app, "Perception", "Heard “Hey Nexo”".into(), false);
            let _ = app.emit_to(target, "nexo-wake", WakeHeard { rest });
        } else if errored {
            failures += 1;
            std::thread::sleep(Duration::from_secs((2 * failures).min(30) as u64));
        } else {
            failures = 0;
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    wake.kill_child();
    if let Ok(mut g) = wake.inner.lock() {
        g.running = false;
    }
}

/// A normal voice session takes the microphone: stop listening for the wake word.
pub fn pause(app: &AppHandle) {
    if let Some(w) = app.try_state::<WakeState>() {
        if let Ok(mut g) = w.inner.lock() {
            g.paused = true;
        }
        w.kill_child();
    }
}

/// The voice session ended: listen for the wake word again.
pub fn resume(app: &AppHandle) {
    if let Some(w) = app.try_state::<WakeState>() {
        if let Ok(mut g) = w.inner.lock() {
            g.paused = false;
        }
    }
}

#[tauri::command]
pub fn wake_status(
    app: AppHandle,
    state: State<'_, AppState>,
    wake: State<'_, WakeState>,
) -> WakeStatus {
    let prefs = load(&state);
    let avail = availability(&app);
    let (active, last_error) = wake
        .inner
        .lock()
        .map(|g| {
            (
                g.running && !g.paused && g.child.is_some(),
                g.last_error.clone(),
            )
        })
        .unwrap_or((false, None));
    let reason = match (&avail, mic_ok(&state)) {
        (Err(e), _) => Some(e.clone()),
        (Ok(()), Err(e)) if prefs.enabled => Some(e),
        _ if prefs.enabled => last_error,
        _ => None,
    };
    WakeStatus {
        enabled: prefs.enabled,
        locale: prefs.locale,
        active,
        available: avail.is_ok(),
        reason,
    }
}

#[tauri::command]
pub fn wake_set(
    app: AppHandle,
    state: State<'_, AppState>,
    wake: State<'_, WakeState>,
    enabled: bool,
    locale: Option<String>,
) -> Result<WakeStatus, String> {
    let mut prefs = load(&state);
    prefs.enabled = enabled;
    if let Some(l) = locale {
        if !crate::listen::valid_locale(&l) {
            return Err(format!("Unknown language: {l}"));
        }
        prefs.locale = l;
    }
    {
        let json = serde_json::to_string(&prefs).map_err(|e| e.to_string())?;
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(KEY, &json).map_err(|e| e.to_string())?;
    }
    if enabled {
        if let Ok(mut g) = wake.inner.lock() {
            g.last_error = None;
            g.hold_until = None;
        }
        ensure_running(&app);
    } else {
        wake.kill_child();
    }
    Ok(wake_status(app, state, wake))
}

/// The conversation that a wake started is over: listen for "Hey Nexo" again now.
#[tauri::command]
pub fn wake_resume(wake: State<'_, WakeState>) {
    if let Ok(mut g) = wake.inner.lock() {
        g.hold_until = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_the_wake_phrases() {
        assert_eq!(detect("Hey Nexo"), Some(String::new()));
        assert_eq!(
            detect("hey nexo, what's on my screen?"),
            Some("what's on my screen".into())
        );
        assert_eq!(detect("OK Nexo open YouTube"), Some("open youtube".into()));
        assert_eq!(detect("Wake up Nexo"), Some(String::new()));
        assert_eq!(
            detect("Nexo wake up and check my mail"),
            Some("and check my mail".into())
        );
        assert_eq!(
            detect("hi nexus summarise this page"),
            Some("summarise this page".into())
        );
        assert_eq!(detect("okay next oh"), Some(String::new()));
    }

    #[test]
    fn ignores_ordinary_speech() {
        assert_eq!(detect("I was telling Nexo about it yesterday"), None);
        assert_eq!(detect("the next one is better"), None);
        assert_eq!(detect("hey there"), None);
        assert_eq!(detect(""), None);
    }

    #[test]
    fn uses_the_last_wake_phrase_in_a_long_transcript() {
        assert_eq!(
            detect("blah blah hey nexo stop no wait hey nexo read this email"),
            Some("read this email".into())
        );
    }

    #[test]
    fn off_by_default() {
        let p = WakePrefs::default();
        assert!(!p.enabled);
        assert_eq!(p.locale, "en_US");
    }
}
